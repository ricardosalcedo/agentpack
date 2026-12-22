use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

use crate::manifest::{LockFile, Manifest, ResolvedEntry, Source};

pub fn resolve(manifest: &Manifest, profile: Option<&str>) -> Result<LockFile> {
    let deps = manifest.deps_for_profile(profile)?;
    let agents = manifest.agents_for_profile(profile)?;

    // Never guess what an unknown package is called on npm: whoever owns the
    // guessed name would get to run code on the user's machine.
    let missing: Vec<String> = deps
        .keys()
        .map(|name| (name, None))
        .chain(agents.iter().map(|(name, dep)| (name, dep.source())))
        .filter(|(name, _)| !Path::new(&manifest_path(name)).exists())
        .map(|(name, source)| {
            format!(
                "  {name}\n    agentpack fetch {name} --source {}",
                source.unwrap_or("<github:owner/repo or https://...>")
            )
        })
        .collect();
    if !missing.is_empty() {
        bail!(
            "No manifest found in packages/ for:\n{}\n\n\
             Fetch each manifest as shown, or create one from a server you already use:\n  \
             agentpack import --name <name> --command <cmd> -- <args>",
            missing.join("\n")
        );
    }

    let mut resolved = BTreeMap::new();
    for name in deps.keys() {
        resolved.insert(name.clone(), resolve_local(name, "mcp-server")?);
    }
    for name in agents.keys() {
        resolved.insert(name.clone(), resolve_local(name, "agent")?);
    }

    check_conflicts(&resolved)?;

    Ok(LockFile {
        lock_version: 1,
        resolved,
    })
}

fn manifest_path(name: &str) -> String {
    format!("packages/{}/agentpack.json", name.replace('/', "__"))
}

fn resolve_local(name: &str, entry_type: &str) -> Result<ResolvedEntry> {
    let path = manifest_path(name);
    let content =
        std::fs::read_to_string(&path).with_context(|| format!("Failed to read {}", path))?;
    let m: Manifest =
        serde_json::from_str(&content).with_context(|| format!("Invalid manifest {}", path))?;
    let agents = if entry_type == "agent" {
        m.agents
            .iter()
            .map(|(k, v)| (k.clone(), v.version().to_string()))
            .collect()
    } else {
        BTreeMap::new()
    };
    Ok(ResolvedEntry {
        version: m.version.clone(),
        entry_type: entry_type.into(),
        source: Source {
            source_type: "local".into(),
            package: Some(path),
            version: Some(m.version),
        },
        integrity: Some(compute_integrity(&content)),
        transport: m.transport,
        dependencies: m.dependencies,
        agents,
        provides: m.provides,
    })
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
