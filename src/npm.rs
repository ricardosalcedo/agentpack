//! Pins the npm packages that `npx` transports run, using the npm registry.

use anyhow::{bail, Context, Result};
use semver::{Version, VersionReq};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};

use crate::manifest::{Artifact, Transport};
use crate::registry::http_get;

#[derive(Deserialize)]
struct Packument {
    #[serde(rename = "dist-tags", default)]
    dist_tags: BTreeMap<String, String>,
    #[serde(default)]
    versions: BTreeMap<String, Release>,
}

#[derive(Deserialize)]
struct Release {
    dist: Dist,
    #[serde(default)]
    deprecated: serde_json::Value,
}

impl Release {
    fn is_deprecated(&self) -> bool {
        !matches!(
            &self.deprecated,
            serde_json::Value::Null | serde_json::Value::Bool(false)
        ) && self.deprecated != ""
    }
}

#[derive(Deserialize)]
struct Dist {
    integrity: Option<String>,
    shasum: Option<String>,
}

impl Dist {
    fn hash(&self) -> Option<String> {
        self.integrity
            .clone()
            .or_else(|| self.shasum.as_ref().map(|s| format!("sha1-{}", s)))
    }
}

/// Where locked npm versions may come from
#[derive(Clone, Copy, PartialEq)]
pub enum Pins {
    /// Always ask the registry for the newest allowed version
    Fresh,
    /// Keep versions already in the lock file, ask the registry for the rest
    PreferLocked,
    /// Only use versions in the lock file
    OnlyLocked,
}

#[derive(Default)]
pub struct Npm {
    cache: HashMap<String, Packument>,
}

impl Npm {
    /// Rewrite the packages an `npx` transport runs to exact versions
    pub fn pin(
        &mut self,
        transport: &mut Transport,
        locked: &[Artifact],
        pins: Pins,
    ) -> Result<Vec<Artifact>> {
        let mut artifacts = vec![];
        if transport.command.as_deref() != Some("npx") {
            return Ok(artifacts);
        }
        for (index, prefix) in package_args(&transport.args) {
            let Some((package, requested)) = split_spec(&transport.args[index][prefix.len()..])
            else {
                continue; // git, URL or path: not from the registry
            };
            let kept = locked.iter().find(|a| {
                pins != Pins::Fresh
                    && a.registry == "npm"
                    && a.package == package
                    && a.requested == requested
                    && still_allowed(&requested, &a.version)
            });
            let artifact = match kept {
                Some(a) => a.clone(),
                None if pins == Pins::OnlyLocked => {
                    bail!("{} isn't in agentpack.lock at '{}'", package, requested)
                }
                None => self.lookup(&package, &requested)?,
            };
            transport.args[index] = format!("{}{}@{}", prefix, package, artifact.version);
            artifacts.push(artifact);
        }
        Ok(artifacts)
    }

    /// Check that the registry still serves the locked version with the same hash
    pub fn verify(&mut self, artifact: &Artifact) -> Result<()> {
        let Artifact {
            package, version, ..
        } = artifact;
        let hash = self
            .packument(package)?
            .versions
            .get(version)
            .with_context(|| format!("npm has no {}@{}", package, version))?
            .dist
            .hash();
        if hash.as_ref() != Some(&artifact.integrity) {
            bail!(
                "{}@{} doesn't match agentpack.lock: locked {}, npm has {}",
                package,
                version,
                artifact.integrity,
                hash.as_deref().unwrap_or("no hash")
            );
        }
        Ok(())
    }

    fn lookup(&mut self, package: &str, requested: &str) -> Result<Artifact> {
        let packument = self.packument(package)?;
        let version = choose(packument, requested)
            .with_context(|| format!("No version of {} matches '{}'", package, requested))?;
        let release = &packument.versions[&version];
        if release.is_deprecated() {
            eprintln!("⚠ {}@{} is deprecated on npm", package, version);
        }
        let integrity = release
            .dist
            .hash()
            .with_context(|| format!("npm lists no hash for {}@{}", package, version))?;
        Ok(Artifact {
            registry: "npm".into(),
            package: package.into(),
            requested: requested.into(),
            version,
            integrity,
        })
    }

    fn packument(&mut self, package: &str) -> Result<&Packument> {
        if !self.cache.contains_key(package) {
            let url = format!("{}/{}", registry_url(), package.replace('/', "%2f"));
            let body = http_get(&url, &["Accept: application/vnd.npm.install-v1+json"])
                .with_context(|| format!("Couldn't look up '{}' on npm", package))?;
            let packument = serde_json::from_str(&body)
                .with_context(|| format!("Unexpected npm response for '{}'", package))?;
            self.cache.insert(package.to_string(), packument);
        }
        Ok(&self.cache[package])
    }
}

/// The registry npm itself would use when it's set through the environment
fn registry_url() -> String {
    ["npm_config_registry", "NPM_CONFIG_REGISTRY"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty()))
        .unwrap_or_else(|| "https://registry.npmjs.org".into())
        .trim_end_matches('/')
        .to_string()
}

/// Find the arguments naming packages: `-p`/`--package` values, or else the
/// first positional. Returns each index and the prefix before the package.
pub fn package_args(args: &[String]) -> Vec<(usize, &'static str)> {
    let mut found = vec![];
    let mut positional = None;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "-p" || arg == "--package" {
            i += 1;
            if i < args.len() {
                found.push((i, ""));
            }
        } else if arg.starts_with("--package=") {
            found.push((i, "--package="));
        } else if !arg.starts_with('-') {
            positional = Some((i, ""));
            break; // everything after this belongs to the server
        }
        i += 1;
    }
    if found.is_empty() {
        found.extend(positional);
    }
    found
}

/// Split `@scope/name@range` into name and range ("latest" when absent).
/// Returns None for anything that isn't a registry package.
pub fn split_spec(spec: &str) -> Option<(String, String)> {
    let at = spec.rfind('@').filter(|i| *i > 0);
    let (name, range) = match at {
        Some(i) => (&spec[..i], spec[i + 1..].trim()),
        None => (spec, ""),
    };
    let valid = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.~".contains(c))
    };
    let is_package = match name.strip_prefix('@') {
        Some(scoped) => scoped
            .split_once('/')
            .is_some_and(|(scope, name)| valid(scope) && valid(name)),
        None => valid(name),
    };
    if !is_package || range.contains([':', '/']) {
        return None;
    }
    let range = if range.is_empty() { "latest" } else { range };
    Some((name.to_string(), range.to_string()))
}

/// Parse an npm range. Alternatives (`||`) and hyphen ranges aren't supported.
fn parse_range(range: &str) -> Option<VersionReq> {
    if Version::parse(range).is_ok() {
        return VersionReq::parse(&format!("={}", range)).ok();
    }
    // npm reads a bare "1.2" as 1.2.x, where Rust would allow any 1.x
    let bare = range.chars().all(|c| c.is_ascii_digit() || c == '.');
    if bare && range.matches('.').count() == 1 {
        return VersionReq::parse(&format!("~{}", range)).ok();
    }
    let parts: Vec<_> = range.split_whitespace().collect();
    VersionReq::parse(&parts.join(", ")).ok()
}

fn matches(range: &VersionReq, version: &str) -> bool {
    Version::parse(version).is_ok_and(|v| range.matches(&v))
}

fn still_allowed(requested: &str, version: &str) -> bool {
    // A tag such as "latest" stays where it was until `agentpack update`
    parse_range(requested).is_none_or(|range| matches(&range, version))
}

fn choose(packument: &Packument, requested: &str) -> Option<String> {
    if packument.versions.contains_key(requested) {
        return Some(requested.to_string());
    }
    if let Some(version) = packument.dist_tags.get(requested) {
        return packument
            .versions
            .contains_key(version)
            .then(|| version.clone());
    }
    let range = parse_range(requested)?;
    // Like npm, prefer "latest" if it's allowed, then the newest supported version
    if let Some(latest) = packument.dist_tags.get("latest") {
        if packument.versions.contains_key(latest) && matches(&range, latest) {
            return Some(latest.clone());
        }
    }
    packument
        .versions
        .iter()
        .filter(|(version, _)| matches(&range, version))
        .filter_map(|(v, release)| Some((!release.is_deprecated(), Version::parse(v).ok()?)))
        .max()
        .map(|(_, version)| version.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packument() -> Packument {
        serde_json::from_str(
            r#"{
            "dist-tags": {"latest": "2.1.0", "next": "3.0.0-beta.1"},
            "versions": {
                "1.2.0": {"dist": {"integrity": "sha512-a"}},
                "1.2.9": {"dist": {"integrity": "sha512-b"}},
                "1.9.0": {"dist": {"integrity": "sha512-c"}, "deprecated": "broken"},
                "2.1.0": {"dist": {"integrity": "sha512-d"}},
                "2.4.0": {"dist": {"integrity": "sha512-e"}},
                "3.0.0-beta.1": {"dist": {"integrity": "sha512-f"}}
            }
        }"#,
        )
        .expect("packument")
    }

    #[test]
    fn chooses_like_npm() {
        for (requested, expected) in [
            ("latest", Some("2.1.0")),
            ("next", Some("3.0.0-beta.1")),
            ("1.2.0", Some("1.2.0")),
            ("^2.0.0", Some("2.1.0")), // "latest" wins over the higher 2.4.0
            ("^1.0.0", Some("1.2.9")), // skips the deprecated 1.9.0
            ("1.2", Some("1.2.9")),
            (">=1.0.0 <1.2.5", Some("1.2.0")),
            ("~1.9.0", Some("1.9.0")), // deprecated, but the only match
            ("^4.0.0", None),
            ("nonsense", None),
        ] {
            assert_eq!(
                choose(&packument(), requested).as_deref(),
                expected,
                "{requested}"
            );
        }
    }

    #[test]
    fn splits_registry_specs() {
        let spec = |s| split_spec(s);
        let pair = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        assert_eq!(spec("server"), pair("server", "latest"));
        assert_eq!(spec("@s/server"), pair("@s/server", "latest"));
        assert_eq!(spec("@s/server@^1.0.0"), pair("@s/server", "^1.0.0"));
        for other in [
            "./local",
            "owner/repo",
            "github:o/r",
            "a@git+ssh://x/y",
            "@s",
            "",
        ] {
            assert_eq!(spec(other), None, "{other}");
        }
    }

    #[test]
    fn finds_package_arguments() {
        let find = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            package_args(&args)
        };
        assert_eq!(find(&["-y", "pkg", "-p", "8080"]), [(1, "")]);
        assert_eq!(
            find(&["-p", "a", "--package=b", "bin"]),
            [(1, ""), (2, "--package=")]
        );
        assert_eq!(find(&["-y"]), []);
    }
}
