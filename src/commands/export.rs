use anyhow::{bail, Context, Result};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::manifest::{LockFile, Manifest};

pub fn run(target: &str, profile: Option<&str>, merge: bool, force: bool) -> Result<()> {
    let lock = LockFile::load()?;
    let lock = match profile {
        Some(p) => lock.filter_by_profile(&Manifest::load()?, p)?,
        None => lock,
    };

    let (key, path) = match target {
        "claude-desktop" => ("mcpServers", "claude_desktop_config.json".into()),
        "vscode" | "copilot" => ("servers", ".vscode/mcp.json".into()),
        "kiro" => ("mcpServers", ".kiro/settings/mcp.json".into()),
        "kiro-global" => {
            let home = std::env::var("HOME").context("HOME is not set")?;
            ("mcpServers", format!("{}/.kiro/settings/mcp.json", home))
        }
        "cursor" => ("mcpServers", ".cursor/mcp.json".into()),
        "gateway" => return export_gateway(),
        _ => bail!(
            "Unknown target '{}'. Supported: claude-desktop, vscode, kiro, kiro-global, cursor, gateway",
            target
        ),
    };

    let servers = build_servers(&lock, key == "servers")?;
    let existing = if force { None } else { read_config(&path)? };
    let config = match existing {
        Some(existing) if merge => merge_servers(existing, key, servers, &path)?,
        Some(existing) => {
            let foreign = foreign_entries(&existing, key, &servers);
            if !foreign.is_empty() {
                bail!(
                    "{} has settings this export would drop: {}.\n\
                     Use --merge to keep them, or --force to replace the file.",
                    path,
                    foreign.join(", ")
                );
            }
            json!({ key: servers })
        }
        None => json!({ key: servers }),
    };
    write_output(&config, &path, merge)
}

/// Read an existing config. A file we can't parse is an error, never "empty".
fn read_config(path: &str) -> Result<Option<Map<String, Value>>> {
    if !Path::new(path).exists() {
        return Ok(None);
    }
    let content =
        std::fs::read_to_string(path).with_context(|| format!("Failed to read {}", path))?;
    if content.trim().is_empty() {
        return Ok(None);
    }
    let value: Value = serde_json::from_str(&content).with_context(|| {
        format!(
            "{} is not valid JSON (comments and trailing commas aren't supported). \
             It was left unchanged; fix it, or use --force to replace it",
            path
        )
    })?;
    match value {
        Value::Object(map) => Ok(Some(map)),
        _ => bail!("{} is not a JSON object. It was left unchanged.", path),
    }
}

fn merge_servers(
    mut config: Map<String, Value>,
    key: &str,
    servers: Map<String, Value>,
    path: &str,
) -> Result<Value> {
    let current = config.entry(key).or_insert_with(|| json!({}));
    let Some(current) = current.as_object_mut() else {
        bail!(
            "'{}' in {} is not an object. It was left unchanged.",
            key,
            path
        );
    };
    for (name, server) in servers {
        if current.get(&name).is_some_and(|old| old != &server) {
            eprintln!("⚠ Replacing the existing '{}' server in {}", name, path);
        }
        current.insert(name, server);
    }
    Ok(Value::Object(config))
}

/// Settings and servers in an existing config that this export doesn't include
fn foreign_entries(
    config: &Map<String, Value>,
    key: &str,
    servers: &Map<String, Value>,
) -> Vec<String> {
    let mut foreign: Vec<String> = config.keys().filter(|k| *k != key).cloned().collect();
    match config.get(key) {
        Some(Value::Object(current)) => foreign.extend(
            current
                .keys()
                .filter(|name| !servers.contains_key(*name))
                .map(|name| format!("{}.{}", key, name)),
        ),
        Some(_) => foreign.push(key.to_string()),
        None => {}
    }
    foreign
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

/// VS Code requires a `type` on each server; the other clients infer it.
fn build_servers(lock: &LockFile, typed: bool) -> Result<Map<String, Value>> {
    let names = server_names(lock)?;
    let mut servers = Map::new();
    for (name, entry) in &lock.resolved {
        let Some(t) = &entry.transport else { continue };
        let (kind, mut server) = match t.transport_type.as_str() {
            "stdio" => (
                "stdio",
                json!({
                    "command": t.command.as_deref().unwrap_or("npx"),
                    "args": t.args,
                }),
            ),
            remote @ ("streamable-http" | "sse") => (
                if remote == "sse" { "sse" } else { "http" },
                json!({ "url": t.url.as_deref().unwrap_or("") }),
            ),
            "docker" => {
                if t.args.is_empty() {
                    bail!("'{}' uses docker but has no image in args", name);
                }
                let args: Vec<&str> = ["run", "--rm", "-i"]
                    .into_iter()
                    .chain(t.args.iter().map(String::as_str))
                    .collect();
                ("stdio", json!({ "command": "docker", "args": args }))
            }
            other => bail!("Can't export '{}': unknown transport '{}'", name, other),
        };
        if typed {
            server["type"] = kind.into();
        }
        servers.insert(names[name].clone(), server);
    }
    Ok(servers)
}

/// Use the last part of each package name, or the whole name where that clashes
/// or says nothing (many registry names end in "/mcp")
fn server_names(lock: &LockFile) -> Result<BTreeMap<String, String>> {
    let short = |name: &str| name.rsplit('/').next().unwrap_or(name).to_string();
    let mut uses: BTreeMap<String, usize> = BTreeMap::new();
    for name in lock.resolved.keys() {
        *uses.entry(short(name)).or_default() += 1;
    }

    let mut owners: BTreeMap<String, &String> = BTreeMap::new();
    for name in lock.resolved.keys() {
        let key = match short(name) {
            s if uses[&s] == 1 && s != "mcp" => s,
            _ => name.replace(['/', '.'], "-"),
        };
        if let Some(other) = owners.insert(key.clone(), name) {
            bail!("'{}' and '{}' would both export as '{}'.", other, name, key);
        }
    }
    Ok(owners.into_iter().map(|(k, n)| (n.clone(), k)).collect())
}

fn write_output(config: &Value, path: &str, merge: bool) -> Result<()> {
    let output = serde_json::to_string_pretty(config)?;
    println!("{}", output);
    let backup = replace_file(Path::new(path), &output)?;
    let mode = if merge { "Merged into" } else { "Written to" };
    println!("\n-> {} {}", mode, path);
    if let Some(backup) = backup {
        println!("   Previous version saved to {}", backup.display());
    }
    Ok(())
}

/// Replace a file in one step, keeping a backup of any different old content.
/// Symlinks and permissions are preserved.
fn replace_file(path: &Path, content: &str) -> Result<Option<PathBuf>> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let exists = path.exists();
    let target = if exists {
        path.canonicalize()?
    } else {
        path.to_path_buf()
    };
    let mut backup = None;
    if exists {
        if std::fs::read(&target)? == content.as_bytes() {
            return Ok(None);
        }
        let free = (0..)
            .map(|n| match n {
                0 => with_suffix(&target, ".bak"),
                n => with_suffix(&target, &format!(".bak.{}", n)),
            })
            .find(|p| !p.exists())
            .context("No free backup name")?;
        std::fs::copy(&target, &free).context("Failed to back up the existing config")?;
        backup = Some(free);
    }

    let tmp = with_suffix(&target, &format!(".tmp-{}", std::process::id()));
    let written = (|| -> Result<()> {
        let mut file = std::fs::File::create(&tmp)?;
        if exists {
            // Before writing, so secrets are never readable more widely
            file.set_permissions(std::fs::metadata(&target)?.permissions())?;
        }
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&tmp, &target)?;
        Ok(())
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written.with_context(|| format!("Failed to write {}", path.display()))?;
    Ok(backup)
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}
