use anyhow::Result;
use std::collections::BTreeSet;

use crate::manifest::{LockFile, Manifest, ResolvedEntry};
use crate::npm::Pins;
use crate::resolver;

/// Re-resolve everything, moving npm packages to the newest allowed versions
pub fn run() -> Result<()> {
    let manifest = Manifest::load()?;
    let old = LockFile::load_previous()?;
    let new = resolver::resolve(&manifest, None, None, Pins::Fresh)?;

    let old_entry = |name: &str| old.as_ref().and_then(|l| l.resolved.get(name));
    let names: BTreeSet<&String> = new
        .resolved
        .keys()
        .chain(old.iter().flat_map(|l| l.resolved.keys()))
        .collect();
    let mut changes = vec![];
    for name in names {
        let before = old_entry(name).map(describe);
        let after = new.resolved.get(name).map(describe);
        match (before, after) {
            (Some(a), Some(b)) if a != b => changes.push(format!("{}: {} → {}", name, a, b)),
            (None, Some(b)) => changes.push(format!("{}: added at {}", name, b)),
            (Some(_), None) => changes.push(format!("{}: removed", name)),
            _ => {}
        }
    }

    new.save()?;
    if changes.is_empty() {
        println!("Everything is up to date.");
    } else {
        println!("Updated agentpack.lock:");
        for change in &changes {
            println!("  ✓ {}", change);
        }
    }
    Ok(())
}

fn describe(entry: &ResolvedEntry) -> String {
    let mut text = entry.version.clone();
    for a in &entry.artifacts {
        text += &format!(" ({}@{})", a.package, a.version);
    }
    text
}
