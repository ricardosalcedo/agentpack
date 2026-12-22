use anyhow::{bail, Result};
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use crate::manifest::LockFile;
use crate::resolver;

pub fn run() -> Result<()> {
    println!("AgentPack Doctor\n");

    let mut pass = 0u32;
    let mut fail = 0u32;

    // A missing tool is only a failure if a locked server needs it
    let needed = needed_commands();
    for tool in ["node", "npx", "python3", "docker"] {
        match Command::new(tool).arg("--version").output() {
            Ok(output) if output.status.success() => {
                let ver = String::from_utf8_lossy(&output.stdout).trim().to_string();
                println!("  ✓ {}: {}", tool, ver);
                pass += 1;
            }
            _ if needed.contains(tool) => {
                println!("  ✗ {}: not found, but a locked server needs it", tool);
                fail += 1;
            }
            _ => println!("  - {}: not found (not needed by this project)", tool),
        }
    }

    // Check agentpack.json exists
    if Path::new("agentpack.json").exists() {
        println!("  ✓ agentpack.json: found");
        pass += 1;
    } else {
        println!("  ✗ agentpack.json: not found");
        fail += 1;
    }

    // Check agentpack.lock exists
    if Path::new("agentpack.lock").exists() {
        println!("  ✓ agentpack.lock: found");
        pass += 1;
    } else {
        println!("  ✗ agentpack.lock: not found");
        fail += 1;
    }

    // Check integrity
    let integrity_ok = check_integrity();
    if integrity_ok {
        println!("  ✓ integrity: all checksums match");
        pass += 1;
    } else {
        println!("  ✗ integrity: mismatches detected");
        fail += 1;
    }

    println!("\nSummary: {} passed, {} failed", pass, fail);
    if fail > 0 {
        bail!("Doctor found problems.");
    }
    Ok(())
}

fn needed_commands() -> BTreeSet<String> {
    let Ok(lock) = LockFile::load() else {
        return BTreeSet::new();
    };
    lock.resolved
        .into_values()
        .filter_map(|e| e.transport)
        .filter_map(|t| match t.transport_type.as_str() {
            "docker" => Some("docker".to_string()),
            _ => t.command,
        })
        .collect()
}

fn check_integrity() -> bool {
    let lock = match LockFile::load() {
        Ok(l) => l,
        Err(_) => return true, // No lock file, nothing to check
    };

    let mut all_ok = true;
    for (name, entry) in &lock.resolved {
        if let Some(ref expected_integrity) = entry.integrity {
            let local_path = format!("packages/{}/agentpack.json", name.replace('/', "__"));
            if Path::new(&local_path).exists() {
                if let Ok(content) = std::fs::read_to_string(&local_path) {
                    let actual = resolver::compute_integrity(&content);
                    if &actual != expected_integrity {
                        eprintln!(
                            "    ⚠ {}: integrity mismatch (expected {}, got {})",
                            name, expected_integrity, actual
                        );
                        all_ok = false;
                    }
                }
            }
        }
    }
    all_ok
}
