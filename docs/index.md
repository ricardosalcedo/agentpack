---
layout: default
title: AgentPack — Dependency Manager for MCP Servers & AI Agents
---

# AgentPack

The missing dependency layer for the MCP ecosystem. Resolve, lock, and orchestrate MCP servers and AI agents with one manifest.

## Install

```bash
# One-liner (macOS/Linux)
curl -fsSL https://raw.githubusercontent.com/ricardosalcedo/agentpack/master/install.sh | bash

# Homebrew
brew install ricardosalcedo/tap/agentpack

# From source
cargo install --git https://github.com/ricardosalcedo/agentpack
```

## Quick Start (60 seconds)

```bash
mkdir my-ai-project && cd my-ai-project
agentpack init
# Find a server in the official MCP registry
agentpack search memory

# Add servers. Arguments after -- go to the server
agentpack add io.github.modelcontextprotocol/server-filesystem -- /tmp
agentpack add io.github.modelcontextprotocol/server-memory

agentpack install
agentpack export --target claude-desktop
```

Done. Your MCP servers are recorded in a lock file and conflict-checked.

## Why AgentPack?

| Problem | AgentPack Solution |
|---------|-------------------|
| 502 configs using unpinned `npx` | Lock file with SHA-256 integrity hashes |
| No way to say "server A needs server B" | Dependency graph with transitive resolution |
| Two servers expose `read_file` | Tool conflict detection at install time |
| Copy-paste configs between tools | `agentpack export` to any client |
| Agent needs capabilities from other agents | Capability validation + semantic resolution |
| 12 servers started in random order | Topological startup with health monitoring |

## Documentation

- [Commands Reference](./commands)
- [Manifest Format](./manifest)
- [Verified Servers](https://github.com/ricardosalcedo/agentpack/blob/master/catalog/README.md)
