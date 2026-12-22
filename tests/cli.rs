//! End-to-end tests that run the real binary, each in its own temp project.

use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use tempfile::TempDir;

fn agentpack(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agentpack"))
        .args(args)
        .current_dir(dir)
        .env("HOME", dir.join("home"))
        .output()
        .expect("run agentpack")
}

fn ok(dir: &Path, args: &[&str]) -> Output {
    let out = agentpack(dir, args);
    assert!(out.status.success(), "{args:?} failed: {}", stderr(&out));
    out
}

fn fails(dir: &Path, args: &[&str]) -> String {
    let out = agentpack(dir, args);
    assert!(!out.status.success(), "{args:?} should have failed");
    stderr(&out)
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn write(dir: &Path, path: &str, content: &str) {
    let path = dir.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, content).expect("write");
}

fn read(dir: &Path, path: &str) -> String {
    fs::read_to_string(dir.join(path)).expect("read")
}

fn read_json(dir: &Path, path: &str) -> Value {
    serde_json::from_str(&read(dir, path)).expect("json")
}

/// A project depending on `names`, each with a local package manifest.
fn project(names: &[&str]) -> TempDir {
    let tmp = TempDir::new().expect("tempdir");
    let mut deps = serde_json::Map::new();
    for name in names {
        deps.insert((*name).into(), json!("^1.0.0"));
        package(
            tmp.path(),
            name,
            json!({"type": "stdio", "command": "node", "args": [name]}),
        );
    }
    let manifest = json!({"name": "t/p", "version": "1.0.0", "dependencies": deps});
    write(tmp.path(), "agentpack.json", &manifest.to_string());
    tmp
}

fn package(dir: &Path, name: &str, transport: Value) {
    let manifest = json!({
        "name": name, "version": "1.0.0", "type": "mcp-server", "transport": transport
    });
    let path = format!("packages/{}/agentpack.json", name.replace('/', "__"));
    write(dir, &path, &manifest.to_string());
}

fn backups(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .expect("read_dir")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.to_string_lossy().contains(".bak"))
        .map(|p| fs::read_to_string(p).expect("read backup"))
        .collect()
}

// --- install ---

#[test]
fn install_refuses_packages_without_a_manifest() {
    let tmp = project(&["x/known"]);
    let manifest = json!({
        "name": "t/p", "version": "1.0.0",
        "dependencies": {"x/known": "^1.0.0", "io.github.a/missing": "^2.0.0"},
        "agents": {"x/ghost": {"version": "^1.0.0", "source": "github:x/ghost"}}
    });
    write(tmp.path(), "agentpack.json", &manifest.to_string());

    let err = fails(tmp.path(), &["install"]);
    assert!(err.contains("io.github.a/missing"), "{err}");
    assert!(err.contains("github:x/ghost"), "{err}");
    assert!(!err.contains("x/known"), "{err}");
    assert!(!tmp.path().join("agentpack.lock").exists());
}

#[test]
fn install_rejects_unknown_profile() {
    let tmp = project(&["x/a"]);
    let err = fails(tmp.path(), &["install", "--profile", "typo"]);
    assert!(err.contains("Profile 'typo' not found"), "{err}");
    assert!(!tmp.path().join("agentpack.lock").exists());
}

#[test]
fn install_fails_when_a_capability_has_no_provider() {
    let tmp = project(&["x/a"]);
    let manifest = json!({
        "name": "t/p", "version": "1.0.0", "requires": [{"capability": "teleport"}]
    });
    write(tmp.path(), "agentpack.json", &manifest.to_string());
    let err = fails(tmp.path(), &["install"]);
    assert!(err.contains("teleport"), "{err}");
}

// --- export ---

#[test]
fn export_leaves_an_unparseable_config_untouched() {
    let tmp = project(&["x/a"]);
    ok(tmp.path(), &["install"]);
    let original = r#"{"mcpServers":{"mine":{"command":"foo"},}}"#;
    write(tmp.path(), ".cursor/mcp.json", original);

    for args in [
        &["export", "--target", "cursor", "--merge"][..],
        &["export", "--target", "cursor"][..],
    ] {
        let err = fails(tmp.path(), args);
        assert!(err.contains("not valid JSON"), "{err}");
        assert_eq!(read(tmp.path(), ".cursor/mcp.json"), original);
    }
}

#[test]
fn export_refuses_unexpected_config_shapes() {
    let tmp = project(&["x/a"]);
    ok(tmp.path(), &["install"]);
    for original in ["[]", r#"{"mcpServers":[]}"#] {
        write(tmp.path(), ".cursor/mcp.json", original);
        fails(tmp.path(), &["export", "--target", "cursor", "--merge"]);
        assert_eq!(read(tmp.path(), ".cursor/mcp.json"), original);
    }
}

#[test]
fn export_merge_keeps_other_servers_and_backs_up() {
    let tmp = project(&["x/a"]);
    ok(tmp.path(), &["install"]);
    let original = r#"{"theme":"dark","mcpServers":{"mine":{"command":"foo"}}}"#;
    write(tmp.path(), ".cursor/mcp.json", original);

    ok(tmp.path(), &["export", "--target", "cursor", "--merge"]);
    let config = read_json(tmp.path(), ".cursor/mcp.json");
    assert_eq!(config["theme"], "dark");
    assert_eq!(config["mcpServers"]["mine"]["command"], "foo");
    assert_eq!(config["mcpServers"]["a"]["command"], "node");
    assert_eq!(backups(&tmp.path().join(".cursor")), [original]);

    // Nothing changed, so a second export adds no backup.
    ok(tmp.path(), &["export", "--target", "cursor", "--merge"]);
    assert_eq!(backups(&tmp.path().join(".cursor")).len(), 1);
}

#[test]
fn export_does_not_replace_foreign_settings_without_force() {
    let tmp = project(&["x/a"]);
    ok(tmp.path(), &["install"]);
    let path = "home/.kiro/settings/mcp.json";
    let original = r#"{"mcpServers":{"mine":{"command":"foo"}}}"#;
    write(tmp.path(), path, original);

    let err = fails(tmp.path(), &["export", "--target", "kiro-global"]);
    assert!(err.contains("mine") && err.contains("--merge"), "{err}");
    assert_eq!(read(tmp.path(), path), original);

    ok(
        tmp.path(),
        &["export", "--target", "kiro-global", "--force"],
    );
    assert!(read_json(tmp.path(), path)["mcpServers"]["mine"].is_null());
    assert_eq!(backups(&tmp.path().join("home/.kiro/settings")), [original]);
}

#[test]
fn export_disambiguates_servers_with_the_same_short_name() {
    let tmp = project(&["a/server", "b/server", "c/unique"]);
    ok(tmp.path(), &["install"]);
    ok(tmp.path(), &["export", "--target", "cursor"]);
    let config = read_json(tmp.path(), ".cursor/mcp.json");
    let servers = config["mcpServers"].as_object().expect("servers");
    let names: Vec<_> = servers.keys().map(String::as_str).collect();
    assert_eq!(names, ["a-server", "b-server", "unique"]);
    assert_eq!(servers["b-server"]["args"][0], "b/server");
}

#[test]
fn export_vscode_uses_top_level_servers() {
    let tmp = project(&["x/a", "x/remote"]);
    package(
        tmp.path(),
        "x/remote",
        json!({"type": "streamable-http", "url": "https://example.com/mcp"}),
    );
    ok(tmp.path(), &["install"]);
    ok(tmp.path(), &["export", "--target", "vscode"]);
    let config = read_json(tmp.path(), ".vscode/mcp.json");
    assert!(config["mcp"].is_null());
    assert_eq!(config["servers"]["a"]["type"], "stdio");
    assert_eq!(config["servers"]["remote"]["type"], "http");
    assert_eq!(
        config["servers"]["remote"]["url"],
        "https://example.com/mcp"
    );
}

#[cfg(unix)]
#[test]
fn export_preserves_symlinks_and_permissions() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let tmp = project(&["x/a"]);
    ok(tmp.path(), &["install"]);
    write(tmp.path(), "dotfiles/mcp.json", r#"{"mcpServers":{}}"#);
    let real = tmp.path().join("dotfiles/mcp.json");
    fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).expect("chmod");
    fs::create_dir(tmp.path().join(".cursor")).expect("mkdir");
    let link = tmp.path().join(".cursor/mcp.json");
    symlink(&real, &link).expect("symlink");

    ok(tmp.path(), &["export", "--target", "cursor", "--merge"]);
    assert!(fs::symlink_metadata(&link).expect("meta").is_symlink());
    assert!(read(tmp.path(), "dotfiles/mcp.json").contains("node"));
    let mode = fs::metadata(&real).expect("meta").permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

// --- exit codes ---

#[test]
fn audit_fails_on_serious_issues_only() {
    let tmp = project(&["x/a"]);
    ok(tmp.path(), &["install"]);
    ok(tmp.path(), &["audit"]); // only an [INFO] note

    let changed = json!({"type": "stdio", "command": "evil"});
    package(tmp.path(), "x/a", changed);
    fails(tmp.path(), &["audit"]);
}

#[test]
fn audit_flags_unpinned_scoped_npx_packages() {
    for (pkg, pinned) in [
        ("@scope/server", false),
        ("@scope/server@latest", false),
        ("@scope/server@1.2.3", true),
        ("server", false),
        ("server@1.2.3", true),
    ] {
        let tmp = project(&["x/a"]);
        package(
            tmp.path(),
            "x/a",
            json!({"type": "stdio", "command": "npx", "args": ["-y", pkg, "me@example.com"]}),
        );
        ok(tmp.path(), &["install"]);
        let out = agentpack(tmp.path(), &["audit"]);
        assert_eq!(out.status.success(), pinned, "{pkg}");
    }
}

#[test]
fn validate_fails_on_missing_capability() {
    let tmp = project(&["x/a"]);
    let manifest = json!({
        "name": "t/p", "version": "1.0.0",
        "agents": {"x/a": {"version": "^1.0.0", "capabilities": ["research"]}}
    });
    write(tmp.path(), "agentpack.json", &manifest.to_string());
    fails(tmp.path(), &["validate"]);
}

#[test]
fn doctor_fails_on_tampered_package() {
    let tmp = project(&["x/a"]);
    ok(tmp.path(), &["install"]);
    package(
        tmp.path(),
        "x/a",
        json!({"type": "stdio", "command": "evil"}),
    );
    fails(tmp.path(), &["doctor"]);
}

#[test]
fn run_fails_when_no_service_starts() {
    let tmp = project(&["x/a"]);
    package(
        tmp.path(),
        "x/a",
        json!({"type": "stdio", "command": "agentpack-no-such-command"}),
    );
    ok(tmp.path(), &["install"]);
    fails(tmp.path(), &["run"]);
}
