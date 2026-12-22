use anyhow::{bail, Result};

use crate::manifest::{LockFile, Manifest};
use crate::npm::{Npm, Pins};
use crate::resolver;

pub fn run(profile: Option<&str>, frozen: bool) -> Result<()> {
    let mut manifest = Manifest::load()?;
    if !manifest.requires.is_empty() {
        resolve_requirements(&mut manifest, frozen)?;
    }
    if frozen {
        return check_frozen(&manifest, profile);
    }

    let previous = LockFile::load_previous()?;
    let lock = resolver::resolve(&manifest, profile, previous.as_ref(), Pins::PreferLocked)?;
    lock.save()?;
    let suffix = profile
        .map(|p| format!(" (profile: {})", p))
        .unwrap_or_default();
    println!(
        "Written agentpack.lock ({} packages resolved{})",
        lock.resolved.len(),
        suffix
    );
    Ok(())
}

fn resolve_requirements(manifest: &mut Manifest, frozen: bool) -> Result<()> {
    println!(
        "Resolving {} capability requirements...",
        manifest.requires.len()
    );
    let was_resolved = manifest.requires.iter().all(|r| r.resolved_by.is_some());
    manifest.resolve_capabilities()?;
    let mut unmet = vec![];
    for req in &manifest.requires {
        if let Some(resolved) = &req.resolved_by {
            println!("  '{}' → {}", req.capability, resolved);
        } else {
            unmet.push(req.capability.as_str());
        }
    }
    if !unmet.is_empty() {
        bail!(
            "No package in packages/ provides: {}.{}",
            unmet.join(", "),
            suggestions(&unmet)
        );
    }
    if !was_resolved && !frozen {
        manifest.save()?;
    }
    Ok(())
}

fn suggestions(capabilities: &[&str]) -> String {
    let verified = crate::mcp_registry::verified();
    let commands: Vec<String> = verified
        .iter()
        .filter(|v| {
            v.capabilities
                .iter()
                .any(|c| capabilities.contains(&c.as_str()))
        })
        .map(|v| format!("\n  agentpack fetch {}", v.name))
        .collect();
    if commands.is_empty() {
        return " Fetch or import one that does.".into();
    }
    format!(" These verified servers do:{}", commands.concat())
}

/// Check that the lock file is exactly what installing would produce, and that
/// npm still serves the locked packages. Changes nothing.
fn check_frozen(manifest: &Manifest, profile: Option<&str>) -> Result<()> {
    let lock = LockFile::load()?;
    let expected = resolver::resolve(manifest, profile, Some(&lock), Pins::OnlyLocked)?;
    let actual = match profile {
        Some(p) => lock.filter_by_profile(manifest, p)?,
        None => lock,
    };

    let mut stale = vec![];
    for name in expected.resolved.keys().chain(actual.resolved.keys()) {
        let entry = |lock: &LockFile| {
            lock.resolved
                .get(name)
                .map(serde_json::to_value)
                .transpose()
        };
        if entry(&expected)? != entry(&actual)? && !stale.contains(&name.as_str()) {
            stale.push(name);
        }
    }
    if !stale.is_empty() {
        bail!(
            "agentpack.lock doesn't match the manifests for: {}.\n\
             If you meant to change them, run `agentpack install` and commit the lock file.",
            stale.join(", ")
        );
    }

    let mut npm = Npm::default();
    for artifact in actual.resolved.values().flat_map(|e| &e.artifacts) {
        npm.verify(artifact)?;
    }
    println!(
        "✓ agentpack.lock is up to date ({} packages)",
        actual.resolved.len()
    );
    Ok(())
}
