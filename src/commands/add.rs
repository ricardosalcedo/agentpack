use crate::manifest::{package_path, AgentDep, Manifest};
use crate::mcp_registry;
use anyhow::{bail, Result};

pub fn run(package: &str, is_agent: bool, args: &[String]) -> Result<()> {
    let mut manifest = Manifest::load()?;

    let (name, range) = split_range(package);
    if let Some(range) = range {
        if range != "*" {
            semver::VersionReq::parse(range)
                .map_err(|e| anyhow::anyhow!("Invalid version '{}': {}", range, e))?;
        }
    }
    if is_agent && manifest.agents.contains_key(name) {
        bail!("'{}' is already an agent dependency.", name);
    }
    if !is_agent && manifest.dependencies.contains_key(name) {
        bail!("'{}' is already an MCP dependency.", name);
    }

    let version = match Manifest::load_package(name)? {
        Some(_) if !args.is_empty() => bail!(
            "'{}' already has a manifest. Edit its arguments in {}.",
            name,
            package_path(name)
        ),
        Some(local) => Some(local.version),
        // The registry lists servers, not agents
        None if is_agent => None,
        None => Some(mcp_registry::add_to_packages(name, range, args)?),
    };
    let range = match (range, version) {
        (Some(range), _) => range.to_string(),
        (None, Some(version)) if semver::Version::parse(&version).is_ok() => {
            format!("^{}", version)
        }
        _ => "*".to_string(),
    };

    if is_agent {
        manifest
            .agents
            .insert(name.to_string(), AgentDep::Version(range.clone()));
    } else {
        manifest
            .dependencies
            .insert(name.to_string(), range.clone());
    }
    manifest.save()?;
    let kind = if is_agent { "agent" } else { "mcp" };
    println!("Added {}: {} @ {}", kind, name, range);
    Ok(())
}

/// Split `name@range`
pub fn split_range(package: &str) -> (&str, Option<&str>) {
    match package.rsplit_once('@') {
        Some((name, range)) => (name, Some(range)),
        None => (package, None),
    }
}
