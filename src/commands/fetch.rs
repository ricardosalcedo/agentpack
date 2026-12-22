use super::add::split_range;
use crate::{mcp_registry, registry};
use anyhow::{bail, Result};

/// Save a package's manifest in packages/, without adding it as a dependency.
pub fn run(package: &str, source: Option<&str>, args: &[String]) -> Result<()> {
    let (name, range) = split_range(package);
    let Some(source) = source else {
        mcp_registry::add_to_packages(name, range, args)?;
        return Ok(());
    };
    if range.is_some() || !args.is_empty() {
        bail!("A version or arguments can't be combined with --source.");
    }
    println!("Fetching manifest for '{}'...", name);
    let manifest = registry::fetch_and_cache(name, source)?;
    println!(
        "  ✓ {} @ {} ({} tools)",
        manifest.name,
        manifest.version,
        manifest.tools.len()
    );
    Ok(())
}
