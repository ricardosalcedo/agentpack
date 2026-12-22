//! Checks catalog/servers.json against the live registries. Run weekly in CI:
//! `cargo test --test catalog -- --ignored`

use serde_json::Value;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

fn agentpack(dir: &Path, args: &[&str]) -> Result<(), String> {
    let out = Command::new(env!("CARGO_BIN_EXE_agentpack"))
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|e| e.to_string())?;
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if out.status.success() && !stderr.contains("deprecated") {
        Ok(())
    } else {
        Err(stderr)
    }
}

fn check(name: &str) -> Result<(), String> {
    let tmp = TempDir::new().map_err(|e| e.to_string())?;
    agentpack(tmp.path(), &["init"])?;
    match agentpack(tmp.path(), &["add", name]) {
        Err(e) if e.contains("needs arguments") => {
            agentpack(tmp.path(), &["add", name, "--", "/tmp"])?
        }
        result => result?,
    }
    agentpack(tmp.path(), &["install"])?;
    agentpack(tmp.path(), &["install", "--frozen"])
}

#[test]
#[ignore = "uses the network"]
fn every_verified_server_can_be_added_and_locked() {
    let list: Vec<Value> =
        serde_json::from_str(include_str!("../catalog/servers.json")).expect("json");
    let names: Vec<&str> = list.iter().filter_map(|s| s["name"].as_str()).collect();
    let failures: Vec<String> = std::thread::scope(|scope| {
        let workers: Vec<_> = names
            .chunks(names.len().div_ceil(4))
            .map(|names| {
                scope.spawn(|| {
                    let failed = |n: &&str| check(n).err().map(|e| format!("{n}: {e}"));
                    names.iter().filter_map(failed).collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().expect("worker"))
            .collect()
    });
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
