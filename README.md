# AgentPack

> The dependency manager for MCP servers and AI agents.

AgentPack resolves, installs, and orchestrates dependencies between MCP servers and AI agents — like npm, but for the agentic AI stack.

## The Problem

You're building an AI agent that needs 5 MCP servers and 2 sub-agents. Today you:
- Hand-wire each server in a JSON config file
- Manually track which versions work together
- Get no warning when two servers expose conflicting tool names
- Have no way to declare "my agent needs *these* other agents"
- Copy-paste configs between Claude Desktop, VS Code, and your custom client

AgentPack fixes all of this with one manifest, one lock file, and one command.

## How It Works

```
┌──────────────────────────────────────────────────────────────────────┐
│                          YOUR PROJECT                                 │
│                                                                      │
│   agentpack.json         agentpack install        agentpack.lock     │
│   ┌─────────────┐       ┌──────────────┐       ┌──────────────┐    │
│   │ dependencies│──────▶│   Resolver    │──────▶│ Pinned vers  │    │
│   │ agents      │       │ + Conflicts   │       │ + SHA-256    │    │
│   │ profiles    │       │ + Capabilities│       │ + Transport  │    │
│   │ requires    │       └──────────────┘       └──────┬───────┘    │
│   └─────────────┘                                      │            │
│                                                        │            │
└────────────────────────────────────────────────────────┼────────────┘
                                                         │
                        agentpack export --target <tool>  │
                  ┌──────────────┬──────────────┬────────┴────────┐
                  ▼              ▼              ▼                  ▼
          ┌─────────────┐┌─────────────┐┌─────────────┐ ┌──────────────┐
          │Claude Desktop││   VS Code   ││    Kiro     │ │    Cursor    │
          │             ││  / Copilot  ││             │ │              │
          │ claude_desk-││.vscode/     ││~/.kiro/sett-│ │.cursor/      │
          │ top_config. ││mcp.json     ││ings/mcp.json│ │mcp.json      │
          │ json        ││             ││             │ │              │
          └──────┬──────┘└──────┬──────┘└──────┬──────┘ └──────┬───────┘
                 │              │              │                │
                 └──────────────┴──────┬───────┴────────────────┘
                                       │
                                       ▼
                            ┌─────────────────────┐
                            │   MCP Servers       │
                            │                     │
                            │  ⚙ filesystem      │
                            │  ⚙ fetch           │
                            │  ⚙ postgres        │
                            │  🤖 research-agent  │
                            │  🤖 pricing-agent   │
                            └─────────────────────┘
```

**Or use the gateway** — connect one MCP server that routes to all others:

```
┌──────────────┐         ┌──────────────────────────────────────┐
│  AI Tool     │◀──MCP──▶│       AgentPack Gateway              │
│ (Kiro/Claude)│         │                                      │
│              │         │  geocoding.geocode        → [geo]    │
│  sees all    │         │  weather.get_forecast     → [weather]│
│  tools with  │         │  travel.recommend         → [travel] │
│  namespaces  │         │  agentpack.server_health  → [meta]   │
└──────────────┘         └──────────────────────────────────────┘
```

## Install

```bash
# macOS (Homebrew)
brew install ricardosalcedo/tap/agentpack

# From source
cargo install --git https://github.com/ricardosalcedo/agentpack

# Or download a binary from releases
curl -fsSL https://github.com/ricardosalcedo/agentpack/releases/latest/download/agentpack-darwin-arm64 -o /usr/local/bin/agentpack
chmod +x /usr/local/bin/agentpack
```

## Quick Start

```bash
# Initialize a project
agentpack init

# Get the manifests of the servers you need (here, from this repo's catalog)
CATALOG=https://raw.githubusercontent.com/ricardosalcedo/agentpack/master/catalog/packages
agentpack fetch io.github.modelcontextprotocol/filesystem --source $CATALOG/io.github.modelcontextprotocol__filesystem/agentpack.json
agentpack fetch io.github.modelcontextprotocol/memory --source $CATALOG/io.github.modelcontextprotocol__memory/agentpack.json

# Add them to your project
agentpack add io.github.modelcontextprotocol/filesystem@^0.2.0
agentpack add io.github.modelcontextprotocol/memory@^0.2.0

# Resolve everything, lock versions, check for conflicts
agentpack install

# See the full dependency graph
agentpack graph
```

Output:
```
Dependency graph:

  MCP Servers:
    ⚙ io.github.modelcontextprotocol/filesystem @ 0.2.0
      └─ [stdio] npx -y @modelcontextprotocol/server-filesystem@2.5.0 /tmp
    ⚙ io.github.modelcontextprotocol/memory @ 0.2.0
      └─ [stdio] npx -y @modelcontextprotocol/server-memory@2.2.4
```

## Commands

| Command | What it does |
|---------|-------------|
| `agentpack init` | Create `agentpack.json` manifest |
| `agentpack add <pkg>@<ver>` | Add an MCP server dependency |
| `agentpack add --agent <pkg>` | Add an agent dependency |
| `agentpack fetch <pkg> --source <url>` | Pull manifest from remote (github:, https://) |
| `agentpack install` | Resolve graph → detect conflicts → write lock file |
| `agentpack graph` | Visualize the dependency tree |
| `agentpack validate` | Check agent capability contracts |
| `agentpack audit` | Security scan (unpinned versions, integrity, conflicts) |
| `agentpack export --target <t>` | Generate config for `claude-desktop` or `vscode` |
| `agentpack run` | Start all servers/agents in topological order |

## Manifest Format (`agentpack.json`)

```json
{
  "name": "io.github.you/my-system",
  "version": "1.0.0",
  "type": "composite",
  "dependencies": {
    "io.github.modelcontextprotocol/filesystem": "^2.0.0",
    "io.github.stripe/payments": "~3.0.0"
  },
  "agents": {
    "io.github.you/research-agent": {
      "version": "^1.0.0",
      "capabilities": ["web-research"]
    }
  }
}
```

Agents declare what they provide:

```json
{
  "name": "io.github.you/research-agent",
  "type": "agent",
  "provides": {
    "capabilities": ["web-research", "data-extraction"],
    "protocol": "a2a"
  },
  "dependencies": {
    "io.github.modelcontextprotocol/fetch": "^2.0.0"
  }
}
```

## Key Features

- **Unified graph** — MCP servers + agents in one manifest, resolved together
- **Semver resolution** — `^1.2.0`, `~2.0.0`, `>=3.0.0, <4.0.0`
- **Lock file** — deterministic installs with SHA-256 integrity hashes
- **Tool conflict detection** — warns when two servers expose the same tool name
- **Capability validation** — ensures agents provide what consumers require
- **Tamper detection** — `agentpack audit` catches modified packages
- **Config export** — generates Claude Desktop and VS Code configs from the lock file
- **Topological startup** — `agentpack run` starts deps before dependents
- **Credential management** — scoped env var injection per server/agent

## How It's Different

| | MCP Registry | GitHub MCP Registry | Smithery | **AgentPack** |
|---|---|---|---|---|
| Discover servers | ✅ | ✅ | ✅ | ✅ |
| Inter-server dependencies | ❌ | ❌ | ❌ | ✅ |
| Agent dependencies | ❌ | ❌ | ❌ | ✅ |
| Version resolution + lock | ❌ | ❌ | ❌ | ✅ |
| Tool conflict detection | ❌ | ❌ | ❌ | ✅ |
| Capability validation | ❌ | ❌ | ❌ | ✅ |
| Runtime orchestration | ❌ | ❌ | Partial | ✅ |
| Export to existing clients | ❌ | ❌ | ❌ | ✅ |

## Project Status

**v0.3 — Prototype.** Every package needs a manifest in `packages/`, which `agentpack fetch` or `agentpack import` puts there. Known limits:

- `packages/` holds one version of each package. AgentPack checks it against every constraint but doesn't search for another version.
- Only `npx` servers are locked to a version and hash. Pin `uvx` and Docker versions yourself; `agentpack audit` reports unpinned `uvx` packages.
- `install --frozen` checks npm's published hashes. It doesn't check what `npx` has cached, or lock a server's own npm dependencies.

## Contributing

PRs welcome. The codebase is ~600 lines of Rust with no async runtime. To develop:

```bash
git clone https://github.com/ricardosalcedo/agentpack
cd agentpack
cargo test -- --test-threads=1
cargo run -- --help
```

## License

MIT
