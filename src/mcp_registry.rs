//! The official MCP registry: https://registry.modelcontextprotocol.io
//!
//! Anyone can publish there, so entries are treated as untrusted. Only plain
//! package names, versions and arguments are turned into commands. Anything
//! that could change how a runner behaves (extra npx or docker flags, other
//! package hosts) is refused.

use anyhow::{bail, Context, Result};
use semver::{Version, VersionReq};
use serde::Deserialize;
use std::collections::BTreeMap;

use crate::manifest::{Manifest, Provides, Transport};
use crate::npm;
use crate::registry::http_get;

/// Marks manifests generated from the registry, so `update` can refresh them
pub const SOURCE: &str = "mcp-registry";

#[derive(Deserialize)]
struct Listings {
    servers: Vec<Listing>,
}

#[derive(Deserialize)]
pub struct Listing {
    pub server: Server,
    #[serde(rename = "_meta", default)]
    meta: Meta,
}

#[derive(Default, Deserialize)]
struct Meta {
    #[serde(rename = "io.modelcontextprotocol.registry/official", default)]
    official: Official,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Official {
    status: String,
    is_latest: bool,
}

#[derive(Deserialize)]
pub struct Server {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    packages: Vec<Package>,
    #[serde(default)]
    remotes: Vec<Remote>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Package {
    registry_type: String,
    registry_base_url: Option<String>,
    identifier: String,
    version: Option<String>,
    transport: Remote,
    #[serde(default)]
    runtime_arguments: Vec<Input>,
    #[serde(default)]
    package_arguments: Vec<Input>,
    #[serde(default)]
    environment_variables: Vec<Input>,
}

#[derive(Deserialize)]
struct Remote {
    #[serde(rename = "type")]
    kind: String,
    url: Option<String>,
    #[serde(default)]
    headers: Vec<Input>,
}

/// An argument, environment variable or header
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Input {
    #[serde(rename = "type")]
    kind: String,
    name: Option<String>,
    value: Option<String>,
    default: Option<String>,
    value_hint: Option<String>,
    description: Option<String>,
    is_required: bool,
}

impl Input {
    /// A value that can be used as is, without the user filling anything in
    fn fixed(&self) -> Option<&str> {
        let default = self.default.as_deref().filter(|_| self.is_required);
        self.value
            .as_deref()
            .or(default)
            .filter(|v| !v.contains('{'))
    }

    fn describe(&self) -> String {
        let name = self
            .name
            .as_deref()
            .or(self.value_hint.as_deref())
            .unwrap_or("value");
        match &self.description {
            Some(d) => clean(&format!("{} - {}", name, d)),
            None => clean(name),
        }
    }
}

/// How to start a server, and what the user still has to provide
pub struct Launch {
    pub transport: Transport,
    pub missing_args: Vec<String>,
    pub required_env: Vec<String>,
    pub required_headers: Vec<String>,
}

/// Keep registry text from controlling the terminal
pub fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

fn base_url() -> String {
    std::env::var("AGENTPACK_REGISTRY")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "https://registry.modelcontextprotocol.io".into())
        .trim_end_matches('/')
        .to_string()
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{:02X}", b),
        })
        .collect()
}

fn get(path: &str) -> Result<Vec<Listing>> {
    let body = http_get(&format!("{}/v0.1/servers{}", base_url(), path), &[])?;
    let listings: Listings =
        serde_json::from_str(&body).context("Unexpected response from the MCP registry")?;
    Ok(listings.servers)
}

/// Active servers whose name contains the query
pub fn search(query: &str) -> Result<Vec<Server>> {
    let path = format!("?version=latest&limit=100&search={}", encode(query));
    Ok(get(&path)?
        .into_iter()
        .filter(|l| l.meta.official.status == "active")
        .map(|l| l.server)
        .collect())
}

/// Every published version of a server
pub fn versions(name: &str) -> Result<Vec<Listing>> {
    let listings = get(&format!("/{}/versions", encode(name)))
        .with_context(|| format!("Couldn't find '{}' in the MCP registry", name))?;
    if listings.iter().any(|l| l.server.name != name) {
        bail!(
            "The MCP registry returned a different server than '{}'",
            name
        );
    }
    Ok(listings)
}

/// The newest version every range allows, avoiding deprecated ones
pub fn choose<'a>(listings: &'a [Listing], ranges: &[VersionReq]) -> Option<&'a Listing> {
    let status = |l: &Listing| l.meta.official.status.clone();
    let available = || listings.iter().filter(|l| status(l) != "deleted");
    let newest = available()
        .filter_map(|l| Some((Version::parse(&l.server.version).ok()?, l)))
        .filter(|(version, _)| match ranges {
            [] => version.pre.is_empty(),
            _ => ranges.iter().all(|r| r.matches(version)),
        })
        .max_by_key(|(version, l)| (status(l) == "active", version.clone()))
        .map(|(_, l)| l);
    // A server may only have prereleases
    newest.or_else(|| available().find(|l| ranges.is_empty() && l.meta.official.is_latest))
}

impl Listing {
    pub fn is_deprecated(&self) -> bool {
        self.meta.official.status == "deprecated"
    }
}

/// Work out how to run a server: npm, then PyPI, then Docker, then remote
pub fn launch(server: &Server) -> Result<Launch> {
    let mut problems = vec![];
    for kind in ["npm", "pypi", "oci"] {
        for package in server.packages.iter().filter(|p| p.registry_type == kind) {
            match launch_package(package) {
                Ok(launch) => return Ok(launch),
                Err(e) => problems.push(format!("{} package: {}", kind, e)),
            }
        }
    }
    for kind in ["streamable-http", "sse"] {
        for remote in server.remotes.iter().filter(|r| r.kind == kind) {
            match remote.url.as_deref() {
                Some(url) if url.starts_with("https://") && !url.contains('{') => {
                    return Ok(Launch {
                        transport: Transport {
                            transport_type: kind.into(),
                            command: None,
                            args: vec![],
                            url: Some(url.into()),
                        },
                        missing_args: vec![],
                        required_env: vec![],
                        required_headers: required(&remote.headers),
                    })
                }
                _ => problems.push(format!("{} endpoint: needs a URL filled in", kind)),
            }
        }
    }
    if problems.is_empty() {
        problems.push("only npm, PyPI, Docker and remote servers are supported".into());
    }
    bail!(
        "Can't run '{}' ({}). Set it up by hand with `agentpack import`.",
        server.name,
        clean(&problems.join("; "))
    )
}

fn launch_package(package: &Package) -> Result<Launch> {
    if package.transport.kind != "stdio" {
        bail!("needs a separate {} connection", package.transport.kind);
    }
    let required_env = required(&package.environment_variables);
    let id = package.identifier.as_str();
    let version = package.version.as_deref().unwrap_or_default();
    let base = package
        .registry_base_url
        .as_deref()
        .map(|url| url.trim_end_matches('/'));

    let (transport_type, command, mut args) = match package.registry_type.as_str() {
        "npm" => {
            let expected = Some((id.to_string(), version.to_string()));
            if npm::split_spec(&format!("{}@{}", id, version)) != expected
                || Version::parse(version).is_err()
            {
                bail!("'{}@{}' isn't an exact npm package", id, version);
            }
            check_host(base, "https://registry.npmjs.org")?;
            let is_yes = |a: &Input| {
                [&a.name, &a.value]
                    .into_iter()
                    .flatten()
                    .all(|v| v == "-y" || v == "--yes")
            };
            if !package.runtime_arguments.iter().all(is_yes) {
                bail!("needs extra npx options");
            }
            let spec = format!("{}@{}", id, version);
            ("stdio", Some("npx"), vec!["-y".to_string(), spec])
        }
        "pypi" => {
            let plain = |text: &str, extra: &str| {
                text.starts_with(|c: char| c.is_ascii_alphanumeric())
                    && text
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
            };
            if !plain(id, "-_.") || !plain(version, ".+!") || version == "latest" {
                bail!("'{}@{}' isn't an exact PyPI package", id, version);
            }
            check_host(base, "https://pypi.org")?;
            if !package.runtime_arguments.is_empty() {
                bail!("needs extra uvx options");
            }
            ("stdio", Some("uvx"), vec![format!("{}@{}", id, version)])
        }
        _ => {
            let is_image = id.starts_with(|c: char| c.is_ascii_alphanumeric())
                && !id.contains(char::is_whitespace);
            if !is_image {
                bail!("'{}' isn't a Docker image", id);
            }
            if !package.runtime_arguments.is_empty() || !required_env.is_empty() {
                bail!("needs extra docker options");
            }
            ("docker", None, vec![id.to_string()])
        }
    };

    let mut missing_args = vec![];
    for arg in &package.package_arguments {
        let flag = arg.name.as_deref().filter(|_| arg.kind == "named");
        match arg.fixed() {
            Some(_) if !missing_args.is_empty() => {
                bail!("has arguments after one you must fill in")
            }
            Some(value) => {
                args.extend(flag.map(String::from));
                args.push(value.to_string());
            }
            None if arg.is_required => missing_args.push(arg.describe()),
            None => {}
        }
    }

    Ok(Launch {
        transport: Transport {
            transport_type: transport_type.into(),
            command: command.map(String::from),
            args,
            url: None,
        },
        missing_args,
        required_env,
        required_headers: vec![],
    })
}

fn check_host(base: Option<&str>, expected: &str) -> Result<()> {
    match base {
        Some(url) if url != expected => bail!("is hosted on {}, not {}", url, expected),
        _ => Ok(()),
    }
}

fn required(inputs: &[Input]) -> Vec<String> {
    inputs
        .iter()
        .filter(|i| i.is_required)
        .map(Input::describe)
        .collect()
}

/// Find a server and write its manifest to packages/. Returns its version.
/// `extra` is added to the server's arguments.
pub fn add_to_packages(name: &str, range: Option<&str>, extra: &[String]) -> Result<String> {
    let ranges = match range {
        Some(r) if !matches!(r, "*" | "latest") => vec![VersionReq::parse(r)
            .with_context(|| format!("'{}' isn't a valid version constraint", r))?],
        _ => vec![],
    };
    let listings = versions(name)?;
    let listing = choose(&listings, &ranges).with_context(|| {
        let known: Vec<_> = listings.iter().map(|l| l.server.version.as_str()).collect();
        format!(
            "No version of '{}' matches '{}'. Published: {}",
            name,
            range.unwrap_or("*"),
            clean(&known.join(", "))
        )
    })?;
    let server = &listing.server;
    if listing.is_deprecated() {
        eprintln!("⚠ {} {} is deprecated", name, clean(&server.version));
    }

    let mut launch = launch(server)?;
    if !launch.missing_args.is_empty() && extra.is_empty() {
        bail!(
            "'{}' needs arguments. Add them after `--`:\n  {}",
            name,
            launch.missing_args.join("\n  ")
        );
    }
    if !extra.is_empty() && launch.transport.url.is_some() {
        bail!("'{}' is a remote server, so it takes no arguments", name);
    }
    launch.transport.args.extend(extra.iter().cloned());

    let manifest = Manifest {
        name: name.to_string(),
        version: server.version.clone(),
        description: server.description.clone(),
        pkg_type: "mcp-server".into(),
        source: Some(SOURCE.into()),
        transport: Some(launch.transport.clone()),
        dependencies: BTreeMap::new(),
        agents: BTreeMap::new(),
        provides: verified_capabilities(name).map(|capabilities| Provides {
            capabilities,
            protocol: None,
        }),
        requires: vec![],
        profiles: BTreeMap::new(),
        tools: vec![],
    };
    let path = manifest.save_to_packages(name)?;

    println!("{} {} -> {}", name, clean(&server.version), path);
    let t = &launch.transport;
    match (&t.url, &t.command) {
        (Some(url), _) => println!("  connects to: {}", clean(url)),
        (_, Some(command)) => println!("  runs: {} {}", command, clean(&t.args.join(" "))),
        _ => println!("  runs: docker image {}", clean(&t.args.join(" "))),
    }
    for (what, items) in [
        ("environment variable", &launch.required_env),
        ("header", &launch.required_headers),
    ] {
        for item in items {
            println!("  needs {}: {}", what, item);
        }
    }
    Ok(server.version.clone())
}

/// A first-party server from catalog/servers.json
#[derive(Deserialize)]
pub struct Verified {
    pub name: String,
    pub capabilities: Vec<String>,
}

pub fn verified() -> Vec<Verified> {
    serde_json::from_str(include_str!("../catalog/servers.json")).unwrap_or_default()
}

fn verified_capabilities(name: &str) -> Option<Vec<String>> {
    verified()
        .into_iter()
        .find(|v| v.name == name)
        .map(|v| v.capabilities)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(body: serde_json::Value) -> Server {
        let mut server = serde_json::json!({"name": "x/a", "version": "1.0.0"});
        for (k, v) in body.as_object().expect("object") {
            server[k] = v.clone();
        }
        serde_json::from_value(server).expect("server")
    }

    fn package(fields: serde_json::Value) -> Server {
        let mut package = serde_json::json!({
            "registryType": "npm", "identifier": "@s/a", "version": "1.0.0",
            "transport": {"type": "stdio"}
        });
        for (k, v) in fields.as_object().expect("object") {
            package[k] = v.clone();
        }
        server(serde_json::json!({"packages": [package]}))
    }

    fn command(server: &Server) -> String {
        let t = launch(server).expect("launch").transport;
        format!("{} {}", t.command.unwrap_or_default(), t.args.join(" "))
    }

    #[test]
    fn builds_commands_for_each_package_type() {
        let json = |s| serde_json::from_str::<serde_json::Value>(s).expect("json");
        for (fields, expected) in [
            ("{}", "npx -y @s/a@1.0.0"),
            (
                r#"{"registryType":"pypi","identifier":"mcp-server-git"}"#,
                "uvx mcp-server-git@1.0.0",
            ),
            (
                r#"{"packageArguments":[{"type":"positional","value":"mcp"},
                    {"type":"named","name":"--mode","value":"ro"},
                    {"type":"named","name":"--optional"}]}"#,
                "npx -y @s/a@1.0.0 mcp --mode ro",
            ),
            (
                r#"{"registryType":"oci","identifier":"ghcr.io/a/b:1.0.0","version":null}"#,
                " ghcr.io/a/b:1.0.0",
            ),
        ] {
            assert_eq!(command(&package(json(fields))), expected);
        }
    }

    #[test]
    fn refuses_entries_that_could_run_something_else() {
        let json = |s| serde_json::from_str::<serde_json::Value>(s).expect("json");
        for fields in [
            r#"{"identifier":"--package=evil"}"#,
            r#"{"identifier":"github:evil/repo"}"#,
            r#"{"identifier":"a@npm:evil"}"#,
            r#"{"version":"latest"}"#,
            r#"{"registryBaseUrl":"https://evil.example"}"#,
            r#"{"runtimeArguments":[{"type":"named","name":"--registry","value":"https://evil"}]}"#,
            r#"{"registryType":"pypi","identifier":"--from=evil"}"#,
            r#"{"registryType":"pypi","identifier":"a","version":"1 --with evil"}"#,
            r#"{"registryType":"oci","identifier":"--privileged"}"#,
            r#"{"registryType":"oci","identifier":"a:1","runtimeArguments":[{"type":"named","name":"-v","value":"/:/host"}]}"#,
            r#"{"registryType":"mcpb","identifier":"https://evil/x.mcpb"}"#,
        ] {
            assert!(launch(&package(json(fields))).is_err(), "{fields}");
        }
        let plain_http = serde_json::json!({
            "remotes": [{"type": "sse", "url": "http://insecure.example"}]
        });
        assert!(launch(&server(plain_http)).is_err());
    }

    #[test]
    fn chooses_the_newest_active_version() {
        let listings: Vec<Listing> = [
            ("1.0.0", "active"),
            ("1.2.0", "active"),
            ("1.9.0", "deprecated"),
            ("2.0.0-beta.1", "active"),
            ("3.0.0", "deleted"),
        ]
        .into_iter()
        .map(|(version, status)| {
            serde_json::from_value(serde_json::json!({
                "server": {"name": "x/a", "version": version},
                "_meta": {"io.modelcontextprotocol.registry/official": {"status": status}}
            }))
            .expect("listing")
        })
        .collect();
        let pick = |ranges: &[&str]| {
            let ranges: Vec<_> = ranges
                .iter()
                .map(|r| VersionReq::parse(r).expect("range"))
                .collect();
            choose(&listings, &ranges).map(|l| l.server.version.clone())
        };
        assert_eq!(pick(&[]).as_deref(), Some("1.2.0"));
        assert_eq!(pick(&["^1.0.0", "<1.1.0"]).as_deref(), Some("1.0.0"));
        assert_eq!(pick(&["^1.5.0"]).as_deref(), Some("1.9.0"));
        assert_eq!(pick(&["^3.0.0"]), None);
    }

    #[test]
    fn the_verified_list_is_valid() {
        let list = verified();
        assert!(!list.is_empty());
        for (i, v) in list.iter().enumerate() {
            assert!(!v.capabilities.is_empty(), "{}", v.name);
            assert!(list[..i].iter().all(|o| o.name != v.name), "{}", v.name);
        }
    }
}
