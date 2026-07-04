use anyhow::{bail, Result};
use serde_json::{json, Map, Value};
use std::path::Path;

use crate::manifest::{LockFile, Manifest};

pub fn run(target: &str, profile: Option<&str>, merge: bool) -> Result<()> {
    let lock = LockFile::load()?;

    let filtered = match profile {
        Some(p) => {
            let manifest = Manifest::load()?;
            if !manifest.profiles.contains_key(p) {
                bail!(
                    "Profile '{}' not found. Available: {}",
                    p,
                    manifest
                        .profiles
                        .keys()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
            lock.filter_by_profile(&manifest, p)
        }
        None => lock,
    };

    match target {
        "claude-desktop" => {
            export_file(&filtered, "mcpServers", "claude_desktop_config.json", merge)
        }
        "vscode" | "copilot" => {
            export_nested(&filtered, "mcp", "servers", ".vscode/mcp.json", merge)
        }
        "kiro" => export_file(&filtered, "mcpServers", ".kiro/settings/mcp.json", merge),
        "kiro-global" => export_file(
            &filtered,
            "mcpServers",
            &format!(
                "{}/.kiro/settings/mcp.json",
                std::env::var("HOME").unwrap_or_default()
            ),
            merge,
        ),
        "cursor" => export_file(&filtered, "mcpServers", ".cursor/mcp.json", merge),
        "gateway" => export_gateway(),
        _ => bail!(
            "Unknown target '{}'. Supported: claude-desktop, vscode, kiro, kiro-global, cursor, gateway",
            target
        ),
    }
}

fn export_file(lock: &LockFile, wrapper_key: &str, out_path: &str, merge: bool) -> Result<()> {
    let servers = build_servers(lock);

    let config = if merge && Path::new(out_path).exists() {
        let existing = std::fs::read_to_string(out_path)?;
        let mut existing_config: Value =
            serde_json::from_str(&existing).unwrap_or_else(|_| json!({ wrapper_key: {} }));

        // Merge: add our servers into the existing config
        if let Some(obj) = existing_config
            .get_mut(wrapper_key)
            .and_then(|v| v.as_object_mut())
        {
            for (k, v) in &servers {
                obj.insert(k.clone(), v.clone());
            }
        } else {
            existing_config[wrapper_key] = Value::Object(servers);
        }
        existing_config
    } else {
        json!({ wrapper_key: servers })
    };

    write_output(&config, out_path, merge)
}

fn export_nested(
    lock: &LockFile,
    outer: &str,
    inner: &str,
    out_path: &str,
    merge: bool,
) -> Result<()> {
    let servers = build_servers(lock);

    let config = if merge && Path::new(out_path).exists() {
        let existing = std::fs::read_to_string(out_path)?;
        let mut existing_config: Value =
            serde_json::from_str(&existing).unwrap_or_else(|_| json!({ outer: { inner: {} } }));

        if let Some(obj) = existing_config
            .get_mut(outer)
            .and_then(|v| v.get_mut(inner))
            .and_then(|v| v.as_object_mut())
        {
            for (k, v) in &servers {
                obj.insert(k.clone(), v.clone());
            }
        } else {
            existing_config[outer][inner] = Value::Object(servers);
        }
        existing_config
    } else {
        json!({ outer: { inner: servers } })
    };

    write_output(&config, out_path, merge)
}

fn export_gateway() -> Result<()> {
    let config = json!({
        "mcpServers": {
            "agentpack": {
                "command": "node",
                "args": ["node_modules/@agentpack/gateway/index.js", "--lock", "./agentpack.lock"],
                "type": "stdio"
            }
        }
    });
    write_output(&config, "agentpack-gateway.json", false)
}

fn build_servers(lock: &LockFile) -> Map<String, Value> {
    let mut servers = Map::new();
    for (name, entry) in &lock.resolved {
        let short_name = name.rsplit('/').next().unwrap_or(name);
        if let Some(t) = &entry.transport {
            let server = match t.transport_type.as_str() {
                "stdio" => json!({
                    "command": t.command.as_deref().unwrap_or("npx"),
                    "args": t.args,
                }),
                "streamable-http" | "sse" => json!({
                    "url": t.url.as_deref().unwrap_or(""),
                }),
                _ => json!({"command": "echo", "args": ["unsupported"]}),
            };
            servers.insert(short_name.to_string(), server);
        }
    }
    servers
}

fn write_output(config: &Value, path: &str, merge: bool) -> Result<()> {
    let output = serde_json::to_string_pretty(config)?;
    println!("{}", output);
    if let Some(dir) = Path::new(path).parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir)?;
        }
    }
    std::fs::write(path, &output)?;
    let mode = if merge { "Merged into" } else { "Written to" };
    println!("\n-> {} {}", mode, path);
    Ok(())
}
