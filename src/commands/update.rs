use anyhow::{bail, Context, Result};
use semver::{Version, VersionReq};
use std::collections::{BTreeMap, BTreeSet};

use crate::manifest::{package_path, LockFile, Manifest, ResolvedEntry};
use crate::mcp_registry;
use crate::npm::Pins;
use crate::resolver;

/// Move registry servers and npm packages to the newest allowed versions
pub fn run() -> Result<()> {
    let manifest = Manifest::load()?;
    let old = LockFile::load_previous()?;
    for (name, ranges) in constraints(&manifest)? {
        if let Err(e) = refresh(&name, &ranges) {
            eprintln!("⚠ Kept {} as it is: {:#}", name, e);
        }
    }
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

/// Every package in the graph, with all the ranges asked of it
fn constraints(root: &Manifest) -> Result<BTreeMap<String, Vec<String>>> {
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let wanted = |m: &Manifest| -> Vec<(String, String)> {
        let deps = m.dependencies.iter().map(|(k, v)| (k.clone(), v.clone()));
        let agents = m.agents.iter();
        deps.chain(agents.map(|(k, v)| (k.clone(), v.version().to_string())))
            .collect()
    };
    let mut queue = wanted(root);
    while let Some((name, range)) = queue.pop() {
        if !found.contains_key(&name) {
            if let Some(package) = Manifest::load_package(&name)? {
                queue.extend(wanted(&package));
            }
        }
        found.entry(name).or_default().push(range);
    }
    Ok(found)
}

/// Rewrite a manifest that came from the MCP registry for the newest allowed
/// version, keeping any arguments the user added at the end.
fn refresh(name: &str, ranges: &[String]) -> Result<()> {
    let Some(mut package) = Manifest::load_package(name)? else {
        return Ok(());
    };
    if package.source.as_deref() != Some(mcp_registry::SOURCE) {
        return Ok(());
    }
    let ranges = ranges
        .iter()
        .filter(|r| !matches!(r.as_str(), "*" | "latest"))
        .map(|r| VersionReq::parse(r).with_context(|| format!("invalid constraint '{}'", r)))
        .collect::<Result<Vec<_>>>()?;
    let listings = mcp_registry::versions(name)?;
    let Some(newest) = mcp_registry::choose(&listings, &ranges) else {
        bail!("no published version satisfies every constraint");
    };
    let current = Version::parse(&package.version)?;
    let is_allowed = ranges.iter().all(|r| r.matches(&current));
    if is_allowed && Version::parse(&newest.server.version)? <= current {
        return Ok(());
    }

    let original = listings
        .iter()
        .find(|l| l.server.version == package.version)
        .context("its current version is no longer in the registry")?;
    let original = mcp_registry::launch(&original.server)?.transport;
    let edited = || {
        format!(
            "{} was edited, and {} is available",
            package_path(name),
            mcp_registry::clean(&newest.server.version)
        )
    };
    let transport = package.transport.as_ref().with_context(edited)?;
    let extra = transport
        .args
        .strip_prefix(original.args.as_slice())
        .filter(|_| {
            transport.transport_type == original.transport_type
                && transport.command == original.command
                && transport.url == original.url
        })
        .with_context(edited)?;

    let mut launch = mcp_registry::launch(&newest.server)?;
    if !launch.missing_args.is_empty() && extra.is_empty() {
        bail!(
            "{} needs new arguments: {}",
            mcp_registry::clean(&newest.server.version),
            launch.missing_args.join("; ")
        );
    }
    launch.transport.args.extend(extra.iter().cloned());
    package.transport = Some(launch.transport);
    package.version = newest.server.version.clone();
    package.save_to_packages(name)?;
    Ok(())
}
