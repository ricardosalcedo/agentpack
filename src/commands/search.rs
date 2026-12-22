use anyhow::{Context, Result};
use std::path::Path;

use crate::manifest::Manifest;
use crate::mcp_registry::{self, clean};

const SHOWN: usize = 15;

/// Search packages/, the verified list, and the MCP registry
pub fn run(query: &str) -> Result<()> {
    let query = query.to_lowercase();
    let matches = |text: &str| text.to_lowercase().contains(&query);
    let mut found = false;

    let local: Vec<Manifest> = local_packages()?
        .into_iter()
        .filter(|m| {
            matches(&m.name)
                || matches(&m.description)
                || m.tools.iter().any(|t| matches(&t.name))
                || m.provides
                    .iter()
                    .flat_map(|p| &p.capabilities)
                    .any(|c| matches(c))
        })
        .collect();
    if !local.is_empty() {
        found = true;
        println!("In packages/:");
        for m in &local {
            println!("  {} @ {}", clean(&m.name), clean(&m.version));
        }
        println!();
    }

    let mut verified = mcp_registry::verified();
    verified.retain(|v| matches(&v.name) || v.capabilities.iter().any(|c| matches(c)));
    if !verified.is_empty() {
        found = true;
        println!("Verified (published by the project itself):");
        for v in &verified {
            println!("  {}  [{}]", v.name, v.capabilities.join(", "));
        }
        println!();
    }

    let mut servers = match mcp_registry::search(&query) {
        Ok(servers) => servers,
        Err(e) if found => {
            eprintln!("⚠ Couldn't search the MCP registry: {:#}", e);
            return Ok(());
        }
        Err(e) => return Err(e).context("Couldn't search the MCP registry"),
    };
    servers.retain(|s| verified.iter().all(|v| v.name != s.name));
    // The registry matches any part of a name, so put whole-word matches first
    servers.sort_by_key(|s| {
        let name = s.name.to_lowercase();
        let whole_word = name
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| word == query);
        (!whole_word, name)
    });
    if !servers.is_empty() {
        found = true;
        println!("MCP registry (anyone can publish here, so check before you add):");
        for s in servers.iter().take(SHOWN) {
            println!("  {} @ {}", clean(&s.name), clean(&s.version));
            if !s.description.is_empty() {
                println!("    {}", clean(&s.description));
            }
        }
        if servers.len() > SHOWN {
            println!("  ...and more. Use a longer name to narrow it down.");
        }
        println!();
    }

    if found {
        println!("Add one with: agentpack add <name>");
    } else {
        println!("No servers found matching '{}'.", query);
    }
    Ok(())
}

fn local_packages() -> Result<Vec<Manifest>> {
    let mut packages = vec![];
    if Path::new("packages").exists() {
        for entry in std::fs::read_dir("packages")? {
            let path = entry?.path().join("agentpack.json");
            let Ok(content) = std::fs::read_to_string(&path) else {
                continue;
            };
            if let Ok(m) = serde_json::from_str::<Manifest>(&content) {
                packages.push(m);
            }
        }
    }
    packages.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(packages)
}
