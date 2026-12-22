# Verified servers

[`servers.json`](servers.json) lists well-known MCP servers whose entry in the [official MCP registry](https://registry.modelcontextprotocol.io) is published by the project itself. `agentpack search` shows them first, because anyone can publish to the registry.

The list holds only names and capabilities. Versions and commands always come from the registry, so they can't go stale here. A weekly CI job checks that every server can still be added and locked.

| Server | Capabilities |
|--------|--------------|
| `io.github.modelcontextprotocol/server-filesystem` | filesystem |
| `io.github.modelcontextprotocol/server-fetch` | web-fetch |
| `io.github.modelcontextprotocol/server-git` | git |
| `io.github.modelcontextprotocol/server-memory` | memory, knowledge-graph |
| `io.github.modelcontextprotocol/server-sequential-thinking` | reasoning |
| `io.github.modelcontextprotocol/server-time` | time, timezone |
| `ai.exa/exa` | web-search |
| `io.github.brave/brave-search-mcp-server` | web-search |
| `io.github.tavily-ai/tavily-mcp` | web-search |
| `io.github.firecrawl/firecrawl-mcp-server` | web-scraping |
| `io.github.microsoft/playwright-mcp` | browser |
| `com.supabase/mcp` | database, postgres |
| `io.github.mongodb-js/mongodb-mcp-server` | database, mongodb |
| `io.github.github/github-mcp-server` | github, code-hosting |
| `app.linear/linear` | issue-tracking |
| `com.notion/mcp` | notes, documents |
| `com.stripe/mcp` | payments |
| `io.github.getsentry/sentry-mcp` | error-tracking |
| `io.github.containers/kubernetes-mcp-server` | kubernetes |
| `io.github.upstash/context7` | documentation |

## Adding one

1. Check that the registry name belongs to the project: its own domain (`com.stripe`) or GitHub organization (`io.github.microsoft`).
2. Add the name and capabilities to `servers.json` and the table above.
3. Run `cargo test --test catalog -- --ignored`.
