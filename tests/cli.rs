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
        .env("npm_config_registry", registry_url(dir))
        .env(
            "AGENTPACK_REGISTRY",
            format!("file://{}/mcp", dir.display()),
        )
        .output()
        .expect("run agentpack")
}

/// Tests never touch the network: npm lookups read files in `<project>/npm`.
fn registry_url(dir: &Path) -> String {
    format!("file://{}/npm", dir.display())
}

/// Publish versions of a package to the fake registry. The last is "latest".
fn publish(dir: &Path, name: &str, versions: &[&str]) {
    let releases: serde_json::Map<_, _> = versions
        .iter()
        .map(|v| {
            let integrity = format!("sha512-{name}-{v}");
            (v.to_string(), json!({"dist": {"integrity": integrity}}))
        })
        .collect();
    let packument = json!({
        "dist-tags": {"latest": versions.last()}, "versions": releases
    });
    write(dir, &format!("npm/{name}"), &packument.to_string());
}

/// A project with one server run by `npx -y <spec>`
fn npx_project(spec: &str) -> TempDir {
    let tmp = project(&["x/a"]);
    let transport = json!({"type": "stdio", "command": "npx", "args": ["-y", spec, "/data"]});
    package(tmp.path(), "x/a", transport);
    tmp
}

fn locked_spec(dir: &Path) -> String {
    let lock = read_json(dir, "agentpack.lock");
    lock["resolved"]["x/a"]["transport"]["args"][1]
        .as_str()
        .expect("spec")
        .to_string()
}

/// Write a package manifest with the given version and dependencies
fn package_with(dir: &Path, name: &str, version: &str, deps: Value) {
    let manifest = json!({
        "name": name, "version": version, "dependencies": deps,
        "transport": {"type": "stdio", "command": "node", "args": [name]}
    });
    let path = format!("packages/{}/agentpack.json", name.replace('/', "__"));
    write(dir, &path, &manifest.to_string());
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

#[test]
fn install_checks_version_ranges() {
    let tmp = project(&["x/a"]);
    package_with(tmp.path(), "x/a", "2.0.0", json!({}));
    let err = fails(tmp.path(), &["install"]);
    assert!(
        err.contains("x/a is 2.0.0, but this project needs ^1.0.0"),
        "{err}"
    );
}

#[test]
fn install_adds_transitive_dependencies() {
    let tmp = project(&["x/top"]);
    package_with(tmp.path(), "x/top", "1.0.0", json!({"x/mid": "^1.0.0"}));
    package_with(tmp.path(), "x/mid", "1.0.0", json!({"x/leaf": "^1.0.0"}));

    let err = fails(tmp.path(), &["install"]);
    assert!(err.contains("x/leaf (x/mid needs it)"), "{err}");

    package_with(tmp.path(), "x/leaf", "1.0.0", json!({}));
    ok(tmp.path(), &["install"]);
    let lock = read_json(tmp.path(), "agentpack.lock");
    let names: Vec<_> = lock["resolved"].as_object().expect("map").keys().collect();
    assert_eq!(names, ["x/leaf", "x/mid", "x/top"]);
}

#[test]
fn install_reports_conflicts_between_packages() {
    let tmp = project(&["x/a", "x/b"]);
    package_with(tmp.path(), "x/a", "1.0.0", json!({"x/leaf": "^1.0.0"}));
    package_with(tmp.path(), "x/b", "1.0.0", json!({"x/leaf": "^2.0.0"}));
    package_with(tmp.path(), "x/leaf", "1.5.0", json!({}));
    let err = fails(tmp.path(), &["install"]);
    assert!(
        err.contains("x/leaf is 1.5.0, but x/b needs ^2.0.0"),
        "{err}"
    );
    assert!(!err.contains("x/a needs"), "{err}");
}

#[test]
fn install_rejects_cycles() {
    let tmp = project(&["x/a"]);
    package_with(tmp.path(), "x/a", "1.0.0", json!({"x/b": "*"}));
    package_with(tmp.path(), "x/b", "1.0.0", json!({"x/a": "*"}));
    let err = fails(tmp.path(), &["install"]);
    assert!(err.contains("x/a → x/b → x/a"), "{err}");
}

#[test]
fn export_profile_includes_transitive_dependencies() {
    let tmp = project(&["x/top", "x/other"]);
    package_with(tmp.path(), "x/top", "1.0.0", json!({"x/leaf": "^1.0.0"}));
    package_with(tmp.path(), "x/leaf", "1.0.0", json!({}));
    let mut manifest = read_json(tmp.path(), "agentpack.json");
    manifest["profiles"] = json!({"small": {"dependencies": ["x/top"]}});
    write(tmp.path(), "agentpack.json", &manifest.to_string());
    ok(tmp.path(), &["install"]);
    ok(tmp.path(), &["install", "--frozen", "--profile", "small"]);
    ok(
        tmp.path(),
        &["export", "--target", "cursor", "--profile", "small"],
    );
    let config = read_json(tmp.path(), ".cursor/mcp.json");
    let names: Vec<_> = config["mcpServers"]
        .as_object()
        .expect("map")
        .keys()
        .collect();
    assert_eq!(names, ["leaf", "top"]);
}

// --- MCP registry ---

fn listing(name: &str, version: &str, package: Value) -> Value {
    json!({
        "server": {"name": name, "version": version, "description": "d", "packages": [package]},
        "_meta": {"io.modelcontextprotocol.registry/official": {"status": "active"}}
    })
}

/// List an npm server in the fake MCP registry, and on npm, at each version
fn list_server(dir: &Path, name: &str, versions: &[&str], arguments: Value) {
    let listings: Vec<_> = versions
        .iter()
        .map(|v| {
            let package = json!({
                "registryType": "npm", "identifier": "pkg", "version": v,
                "transport": {"type": "stdio"}, "packageArguments": arguments
            });
            listing(name, v, package)
        })
        .collect();
    let path = format!("mcp/v0.1/servers/{name}/versions");
    write(dir, &path, &json!({ "servers": listings }).to_string());
    publish(dir, "pkg", versions);
}

fn locked_args(dir: &Path) -> Value {
    read_json(dir, "agentpack.lock")["resolved"]["x/a"]["transport"]["args"].clone()
}

#[test]
fn add_from_the_registry_then_update() {
    let tmp = project(&[]);
    let dir = tmp.path();
    list_server(dir, "x/a", &["1.0.0"], json!([]));
    ok(dir, &["add", "x/a"]);
    let deps = &read_json(dir, "agentpack.json")["dependencies"];
    assert_eq!(deps["x/a"], "^1.0.0");
    ok(dir, &["install"]);
    ok(dir, &["audit"]);
    assert_eq!(locked_args(dir), json!(["-y", "pkg@1.0.0"]));

    list_server(dir, "x/a", &["1.0.0", "1.5.0", "2.0.0"], json!([]));
    ok(dir, &["install"]);
    assert_eq!(locked_args(dir), json!(["-y", "pkg@1.0.0"]));
    ok(dir, &["update"]);
    assert_eq!(locked_args(dir), json!(["-y", "pkg@1.5.0"]));
    ok(dir, &["install", "--frozen"]);
}

#[test]
fn add_asks_for_arguments_and_update_keeps_them() {
    let tmp = project(&[]);
    let dir = tmp.path();
    let args = json!([
        {"type": "positional", "value": "serve"},
        {"type": "positional", "valueHint": "directory", "isRequired": true}
    ]);
    list_server(dir, "x/a", &["1.0.0"], args.clone());
    let err = fails(dir, &["add", "x/a"]);
    assert!(err.contains("directory"), "{err}");
    assert!(!dir.join("packages").exists());

    ok(dir, &["add", "x/a", "--", "/data"]);
    list_server(dir, "x/a", &["1.0.0", "1.1.0"], args);
    ok(dir, &["update"]);
    assert_eq!(
        locked_args(dir),
        json!(["-y", "pkg@1.1.0", "serve", "/data"])
    );
}

#[test]
fn update_leaves_edited_manifests_alone() {
    let tmp = project(&[]);
    let dir = tmp.path();
    list_server(dir, "x/a", &["1.0.0"], json!([]));
    ok(dir, &["add", "x/a"]);
    let path = "packages/x__a/agentpack.json";
    let edited = read(dir, path).replace("\"-y\"", "\"--yes\"");
    write(dir, path, &edited);

    list_server(dir, "x/a", &["1.0.0", "1.1.0"], json!([]));
    let out = ok(dir, &["update"]);
    assert!(stderr(&out).contains("was edited"), "{}", stderr(&out));
    assert_eq!(read(dir, path), edited);
}

#[test]
fn add_respects_ranges_and_reports_unknown_servers() {
    let tmp = project(&[]);
    let dir = tmp.path();
    list_server(dir, "x/a", &["1.0.0", "2.0.0"], json!([]));
    let err = fails(dir, &["add", "x/a@^3.0.0"]);
    assert!(err.contains("Published: 1.0.0, 2.0.0"), "{err}");
    ok(dir, &["add", "x/a@^1.0.0"]);
    ok(dir, &["install"]);
    assert_eq!(locked_args(dir), json!(["-y", "pkg@1.0.0"]));

    let before = read(dir, "agentpack.json");
    let err = fails(dir, &["add", "x/nope"]);
    assert!(err.contains("Couldn't find 'x/nope'"), "{err}");
    assert_eq!(read(dir, "agentpack.json"), before);
}

#[test]
fn search_shows_verified_servers_first_and_cleans_registry_text() {
    let tmp = TempDir::new().expect("tempdir");
    let package = json!({
        "registryType": "npm", "identifier": "a", "version": "1.0.0",
        "transport": {"type": "stdio"}
    });
    let mut other = listing("x/payments", "1.0.0", package);
    other["server"]["description"] = json!("\u{1b}[2Jevil");
    let body = json!({ "servers": [other] });
    write(tmp.path(), "mcp/v0.1/servers", &body.to_string());

    let out = ok(tmp.path(), &["search", "payments"]);
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let position = |s: &str| text.find(s).unwrap_or_else(|| panic!("no {s} in {text}"));
    assert!(position("com.stripe/mcp") < position("x/payments"));
    assert!(!text.contains('\u{1b}'));
}

// --- npm pinning ---

#[test]
fn install_pins_npm_packages_and_keeps_them_until_update() {
    let tmp = npx_project("@s/server@^1.0.0");
    publish(tmp.path(), "@s/server", &["1.0.0", "1.1.0"]);
    ok(tmp.path(), &["install"]);
    assert_eq!(locked_spec(tmp.path()), "@s/server@1.1.0");
    ok(tmp.path(), &["audit"]);
    let first = read(tmp.path(), "agentpack.lock");
    assert!(first.contains("sha512-@s/server-1.1.0"), "{first}");

    publish(tmp.path(), "@s/server", &["1.0.0", "1.1.0", "1.2.0"]);
    ok(tmp.path(), &["install"]);
    assert_eq!(read(tmp.path(), "agentpack.lock"), first);

    // An up-to-date lock needs no registry at all
    fs::rename(tmp.path().join("npm"), tmp.path().join("offline")).expect("mv");
    ok(tmp.path(), &["install"]);
    fs::rename(tmp.path().join("offline"), tmp.path().join("npm")).expect("mv");

    let out = ok(tmp.path(), &["update"]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("@s/server@1.2.0"), "{text}");
    assert_eq!(locked_spec(tmp.path()), "@s/server@1.2.0");

    ok(tmp.path(), &["export", "--target", "cursor"]);
    let config = read_json(tmp.path(), ".cursor/mcp.json");
    let args = &config["mcpServers"]["a"]["args"];
    assert_eq!(args, &json!(["-y", "@s/server@1.2.0", "/data"]));
}

#[test]
fn install_fails_when_npm_has_no_match() {
    let tmp = npx_project("server@^9.0.0");
    let err = fails(tmp.path(), &["install"]);
    assert!(err.contains("Couldn't look up 'server' on npm"), "{err}");

    publish(tmp.path(), "server", &["1.0.0"]);
    let err = fails(tmp.path(), &["install"]);
    assert!(
        err.contains("No version of server matches '^9.0.0'"),
        "{err}"
    );
    assert!(!tmp.path().join("agentpack.lock").exists());
}

#[test]
fn frozen_install_accepts_only_a_current_lock() {
    let tmp = npx_project("server");
    publish(tmp.path(), "server", &["1.0.0"]);
    fails(tmp.path(), &["install", "--frozen"]);
    ok(tmp.path(), &["install"]);
    let lock = read(tmp.path(), "agentpack.lock");
    ok(tmp.path(), &["install", "--frozen"]);

    // Lock edited to run something else
    let evil = lock.replace("\"/data\"", "\"/etc\"");
    write(tmp.path(), "agentpack.lock", &evil);
    fails(tmp.path(), &["install", "--frozen"]);
    write(tmp.path(), "agentpack.lock", &lock);

    // npm serving different content for the locked version
    let served = read(tmp.path(), "npm/server");
    let swapped = served.replace("sha512-", "sha512-other");
    write(tmp.path(), "npm/server", &swapped);
    let err = fails(tmp.path(), &["install", "--frozen"]);
    assert!(err.contains("doesn't match agentpack.lock"), "{err}");
    write(tmp.path(), "npm/server", &served);

    // Package manifest changed without re-locking
    let path = "packages/x__a/agentpack.json";
    let manifest = read(tmp.path(), path).replace("/data", "/tmp");
    write(tmp.path(), path, &manifest);
    let err = fails(tmp.path(), &["install", "--frozen"]);
    assert!(err.contains("x/a"), "{err}");
    assert_eq!(read(tmp.path(), "agentpack.lock"), lock);
}

#[test]
fn old_lock_files_are_rewritten_by_install() {
    let tmp = project(&["x/a"]);
    let old = r#"{"lockVersion":1,"resolved":{}}"#;
    write(tmp.path(), "agentpack.lock", old);
    let err = fails(tmp.path(), &["graph"]);
    assert!(err.contains("agentpack install"), "{err}");
    ok(tmp.path(), &["install"]);
    assert_eq!(read_json(tmp.path(), "agentpack.lock")["lockVersion"], 2);

    write(
        tmp.path(),
        "agentpack.lock",
        r#"{"lockVersion":3,"resolved":{}}"#,
    );
    fails(tmp.path(), &["install"]);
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

#[test]
fn export_runs_docker_servers() {
    let tmp = project(&["x/a"]);
    package(
        tmp.path(),
        "x/a",
        json!({"type": "docker", "args": ["image:1", "--flag"]}),
    );
    ok(tmp.path(), &["install"]);
    ok(tmp.path(), &["export", "--target", "cursor"]);
    let config = read_json(tmp.path(), ".cursor/mcp.json");
    let expected = json!({
        "command": "docker", "args": ["run", "--rm", "-i", "image:1", "--flag"]
    });
    assert_eq!(config["mcpServers"]["a"], expected);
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
fn audit_flags_packages_that_cannot_be_locked() {
    for (command, args, pinned) in [
        ("npx", json!(["-y", "github:a/b"]), false),
        ("uvx", json!(["mcp-server-fetch"]), false),
        ("uvx", json!(["mcp-server-fetch@latest"]), false),
        ("uvx", json!(["mcp-server-fetch@1.2.3"]), true),
        ("uvx", json!(["--from", "pkg", "tool@1.0.0"]), false),
        ("uvx", json!(["--from", "pkg==1.0.0", "tool"]), true),
    ] {
        let tmp = project(&["x/a"]);
        package(
            tmp.path(),
            "x/a",
            json!({"type": "stdio", "command": command, "args": args}),
        );
        ok(tmp.path(), &["install"]);
        let out = agentpack(tmp.path(), &["audit"]);
        assert_eq!(out.status.success(), pinned, "{command} {args}");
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
