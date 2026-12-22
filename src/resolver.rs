use anyhow::{bail, Context, Result};
use semver::{Version, VersionReq};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;

use crate::manifest::{AgentDep, LockFile, Manifest, ResolvedEntry, Source, LOCK_VERSION};
use crate::npm::{Npm, Pins};

/// A package in the graph
struct Node {
    path: String,
    content: String,
    manifest: Manifest,
    is_agent: bool,
}

struct Request {
    name: String,
    range: String,
    is_agent: bool,
    source: Option<String>,
    /// The package asking, or None for the project itself
    parent: Option<String>,
}

/// Resolve the full dependency graph from the manifests in packages/.
/// npm packages are pinned according to `pins`, using `locked` where allowed.
pub fn resolve(
    manifest: &Manifest,
    profile: Option<&str>,
    locked: Option<&LockFile>,
    pins: Pins,
) -> Result<LockFile> {
    let nodes = build_graph(manifest, profile)?;

    let mut npm = Npm::default();
    let mut resolved = BTreeMap::new();
    for (name, node) in nodes {
        let m = node.manifest;
        let mut transport = m.transport;
        let previous = locked
            .and_then(|l| l.resolved.get(&name))
            .map(|e| e.artifacts.as_slice())
            .unwrap_or_default();
        let artifacts = match &mut transport {
            Some(t) => npm
                .pin(t, previous, pins)
                .with_context(|| format!("Can't lock '{}'", name))?,
            None => vec![],
        };
        let entry = ResolvedEntry {
            version: m.version.clone(),
            entry_type: if node.is_agent { "agent" } else { "mcp-server" }.into(),
            source: Source {
                source_type: "local".into(),
                package: Some(node.path),
                version: Some(m.version),
            },
            integrity: Some(compute_integrity(&node.content)),
            transport,
            artifacts,
            dependencies: m.dependencies,
            agents: m
                .agents
                .iter()
                .map(|(k, v)| (k.clone(), v.version().to_string()))
                .collect(),
            provides: m.provides,
        };
        resolved.insert(name, entry);
    }

    check_conflicts(&resolved)?;

    Ok(LockFile {
        lock_version: LOCK_VERSION,
        resolved,
    })
}

fn build_graph(root: &Manifest, profile: Option<&str>) -> Result<BTreeMap<String, Node>> {
    let mut queue: VecDeque<Request> = requests(
        &root.deps_for_profile(profile)?,
        &root.agents_for_profile(profile)?,
        None,
    )
    .into();
    let mut nodes: BTreeMap<String, Node> = BTreeMap::new();
    let mut missing: BTreeMap<String, String> = BTreeMap::new();
    let mut conflicts = vec![];

    while let Some(request) = queue.pop_front() {
        let name = &request.name;
        let needed_by = match &request.parent {
            Some(parent) => format!("{} needs", parent),
            None => "this project needs".into(),
        };
        if !nodes.contains_key(name) {
            let path = manifest_path(name);
            if !Path::new(&path).exists() {
                // Never guess what an unknown package is called on npm: whoever
                // owns the guessed name would get to run code on this machine.
                missing.entry(name.clone()).or_insert_with(|| {
                    format!(
                        "  {name} ({needed_by} it)\n    agentpack fetch {name} --source {}",
                        request
                            .source
                            .as_deref()
                            .unwrap_or("<github:owner/repo or https://...>")
                    )
                });
                continue;
            }
            let content = std::fs::read_to_string(&path)
                .with_context(|| format!("Failed to read {}", path))?;
            let manifest: Manifest = serde_json::from_str(&content)
                .with_context(|| format!("Invalid manifest {}", path))?;
            queue.extend(requests(
                &manifest.dependencies,
                &manifest.agents,
                Some(name),
            ));
            nodes.insert(
                name.clone(),
                Node {
                    path,
                    content,
                    manifest,
                    is_agent: false,
                },
            );
        }
        if let Some(node) = nodes.get_mut(name) {
            node.is_agent |= request.is_agent;
            let version = &node.manifest.version;
            if !satisfies(version, &request.range)
                .with_context(|| format!("{} {} '{}'", needed_by, name, request.range))?
            {
                conflicts.push(format!(
                    "  {} is {}, but {} {}",
                    name, version, needed_by, request.range
                ));
            }
        }
    }

    if !missing.is_empty() {
        bail!(
            "No manifest found in packages/ for:\n{}\n\n\
             Fetch each manifest as shown, or create one from a server you already use:\n  \
             agentpack import --name <name> --command <cmd> -- <args>",
            missing.into_values().collect::<Vec<_>>().join("\n")
        );
    }
    if !conflicts.is_empty() {
        bail!("Versions don't match:\n{}", conflicts.join("\n"));
    }
    let mut done = BTreeSet::new();
    for name in nodes.keys() {
        check_cycles(name, &nodes, &mut vec![], &mut done)?;
    }
    Ok(nodes)
}

fn requests(
    deps: &BTreeMap<String, String>,
    agents: &BTreeMap<String, AgentDep>,
    parent: Option<&String>,
) -> Vec<Request> {
    let deps = deps.iter().map(|(name, range)| Request {
        name: name.clone(),
        range: range.clone(),
        is_agent: false,
        source: None,
        parent: parent.cloned(),
    });
    let agents = agents.iter().map(|(name, dep)| Request {
        name: name.clone(),
        range: dep.version().to_string(),
        is_agent: true,
        source: dep.source().map(String::from),
        parent: parent.cloned(),
    });
    deps.chain(agents).collect()
}

fn satisfies(version: &str, range: &str) -> Result<bool> {
    let version =
        Version::parse(version).with_context(|| format!("'{}' isn't a semver version", version))?;
    if matches!(range, "*" | "latest") {
        return Ok(true);
    }
    let range = VersionReq::parse(range)
        .with_context(|| format!("'{}' isn't a valid version constraint", range))?;
    Ok(range.matches(&version))
}

fn check_cycles(
    name: &str,
    nodes: &BTreeMap<String, Node>,
    path: &mut Vec<String>,
    done: &mut BTreeSet<String>,
) -> Result<()> {
    if done.contains(name) {
        return Ok(());
    }
    if let Some(start) = path.iter().position(|p| p == name) {
        let cycle = path[start..].join(" → ");
        bail!("Circular dependency: {} → {}", cycle, name);
    }
    path.push(name.to_string());
    if let Some(node) = nodes.get(name) {
        for dep in node
            .manifest
            .dependencies
            .keys()
            .chain(node.manifest.agents.keys())
        {
            check_cycles(dep, nodes, path, done)?;
        }
    }
    path.pop();
    done.insert(name.to_string());
    Ok(())
}

fn manifest_path(name: &str) -> String {
    format!("packages/{}/agentpack.json", name.replace('/', "__"))
}

pub fn compute_integrity(content: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(content.as_bytes());
    format!("sha256-{}", hex::encode(hasher.finalize()))
}

fn check_conflicts(resolved: &BTreeMap<String, ResolvedEntry>) -> Result<()> {
    let mut tool_owners: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for name in resolved.keys() {
        let local_path = format!("packages/{}/agentpack.json", name.replace('/', "__"));
        if Path::new(&local_path).exists() {
            if let Ok(content) = std::fs::read_to_string(&local_path) {
                if let Ok(m) = serde_json::from_str::<Manifest>(&content) {
                    for tool in &m.tools {
                        tool_owners
                            .entry(tool.name.clone())
                            .or_default()
                            .push(name.clone());
                    }
                }
            }
        }
    }

    let conflicts: Vec<_> = tool_owners.iter().filter(|(_, o)| o.len() > 1).collect();
    if !conflicts.is_empty() {
        eprintln!("⚠ Tool name conflicts detected:");
        for (tool, owners) in &conflicts {
            eprintln!("  '{}' provided by: {}", tool, owners.join(", "));
        }
        eprintln!("  Consider using toolNamespace prefixing.");
    }
    Ok(())
}
