---
layout: default
title: Commands Reference
---

# Commands Reference

## `agentpack init`

Create a new `agentpack.json` manifest in the current directory.

```bash
agentpack init
```

## `agentpack add`

Add a dependency to your manifest.

```bash
# From the official MCP registry
agentpack add io.github.modelcontextprotocol/server-memory
agentpack add io.github.modelcontextprotocol/server-memory@^2.0.0

# Arguments after -- go to the server
agentpack add io.github.modelcontextprotocol/server-filesystem -- /path/to/dir

# Agent dependency (needs a manifest in packages/)
agentpack add --agent io.github.me/research-agent@^1.0.0
```

This writes `packages/<name>/agentpack.json` and shows the command it will run and the environment variables or headers the server needs. Read that before you install: anyone can publish to the registry. If `packages/` already has the server, that manifest is used.

To use another registry with the same API, set `AGENTPACK_REGISTRY`.

## `agentpack import`

Auto-introspect any running MCP server and generate its manifest.

```bash
agentpack import --name io.github.x/server --command npx -- -y @some/mcp-pkg
```

Connects to the server, calls `tools/list`, writes `packages/<name>/agentpack.json`.

## `agentpack install`

Resolve the dependency graph, detect conflicts, write the lock file.

```bash
agentpack install                    # all deps
agentpack install --profile minimal  # only profile subset
```

Every dependency, including dependencies of dependencies, needs a manifest in `packages/`. If one is missing, install fails and shows the `agentpack fetch` command to run. It also fails if a package's version doesn't satisfy everything that needs it.

Packages run by `npx` are locked to an exact version and hash from npm. Later installs keep those versions until you run `agentpack update`. To use a private registry, set `npm_config_registry`; `.npmrc` files aren't read.

In CI, check the lock file without changing it:

```bash
agentpack install --frozen
```

This fails if the lock file doesn't match the manifests, or if npm no longer serves the locked versions with the same hashes.

## `agentpack search`

Search your packages, the [verified list](https://github.com/ricardosalcedo/agentpack/blob/master/catalog/README.md) and the official MCP registry. The registry is searched by name only.

```bash
agentpack search database
agentpack search web-search
```

## `agentpack graph`

Visualize the full dependency tree.

```bash
agentpack graph
```

```
MCP Servers:
  ⚙ io.github.x/geocoding @ 1.0.0
    └─ [stdio] node servers/geocoding/index.js
  ⚙ io.github.x/weather @ 1.0.0
    └─ needs mcp: geocoding @ ^1.0.0

Agents:
  🤖 io.github.me/research-agent @ 1.0.0
    └─ provides: [web-research, data-extraction]
```

## `agentpack validate`

Check that agent capability requirements match what dependencies provide.

```bash
agentpack validate
```

## `agentpack audit`

Security and configuration checks.

```bash
agentpack audit
```

Checks: unpinned versions, integrity mismatches, tool conflicts, missing credentials. Exits with an error on critical or high issues, so it can gate CI.

## `agentpack export`

Generate native config for your AI tool.

```bash
agentpack export --target claude-desktop   # claude_desktop_config.json
agentpack export --target vscode           # .vscode/mcp.json
agentpack export --target kiro             # .kiro/settings/mcp.json
agentpack export --target cursor           # .cursor/mcp.json
agentpack export --target gateway          # agentpack-gateway.json
```

Supports `--profile` to export a subset.

If the config already has servers or settings AgentPack didn't write, the export stops. Choose one:

```bash
agentpack export --target cursor --merge   # keep them, add or update yours
agentpack export --target cursor --force   # replace the whole file
```

The previous version is saved next to the file as `.bak`. A file that isn't valid JSON is never changed unless you pass `--force`.

Servers are named after the last part of the package name. If two match, both use the full name (`a/server` becomes `a-server`).

## `agentpack run`

Start all servers/agents in topological order.

```bash
agentpack run
```

Supports stdio and Docker transports. Monitors health. Ctrl+C for graceful shutdown.

## `agentpack update`

Move servers from the MCP registry, and locked npm packages, to the newest versions your constraints allow, and list what changed. Arguments you added are kept. Manifests you edited in other ways are left alone, with a warning.

```bash
agentpack update
```

## `agentpack doctor`

Diagnose your environment.

```bash
agentpack doctor
```

Checks: node, npx, python3, docker, manifest, lock file, integrity.

## `agentpack fetch`

Save a package's manifest in `packages/` without adding it as a dependency.

```bash
agentpack fetch io.github.x/server                              # MCP registry
agentpack fetch io.github.x/server --source github:user/repo
agentpack fetch io.github.x/server --source https://example.com/agentpack.json
```
