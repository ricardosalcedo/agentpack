# Changelog

## 0.4.0

This release makes installs trustworthy: AgentPack no longer guesses package names, and it locks real versions. It has breaking changes, so read the upgrade steps first.

### Upgrading from 0.3

0.3 made up an npm package name for any dependency without a manifest. Don't run configs it generated without checking their package names. To move a project over:

1. Find each server's name with `agentpack search`. Names follow the [official MCP registry](https://registry.modelcontextprotocol.io), so `io.github.modelcontextprotocol/filesystem` is now `io.github.modelcontextprotocol/server-filesystem`.
2. Remove the old names from `agentpack.json`, then run `agentpack add <name>` for each server.
3. Run `agentpack install`, and commit `packages/` and `agentpack.lock`.
4. Export again. For VS Code, 0.3 wrote a format that VS Code doesn't read. Use `agentpack export --target vscode --force` to replace that file, or `--merge` if it has other settings you need. The old file is kept as `.bak`.

### Breaking changes

- `install` fails when a package has no manifest, a version constraint isn't met, a required capability is missing, or the profile doesn't exist.
- `audit`, `validate`, `doctor` and `run` exit with an error on real problems, so CI jobs that passed before may fail.
- `export` won't replace servers or settings it didn't write unless you pass `--merge` or `--force`.
- `agentpack.lock` has a new format. Run `agentpack install` once to upgrade it.
- `add` needs the server to be in `packages/` or the MCP registry, and defaults to `^<version>` instead of `*`.
- The bundled catalog manifests in `catalog/packages` are gone. Many pointed to packages that don't exist or are deprecated.

### Added

- `add`, `fetch` and `search` use the official MCP registry, with a short list of verified servers shown first.
- `install` resolves dependencies of dependencies and reports missing packages, conflicts and cycles.
- Servers run with `npx` are locked to an exact version and npm's published hash.
- `install --frozen` fails if the lock file is out of date or npm's hashes have changed.
- `update` moves packages to the newest versions you allow.
- `export --merge`, and a `kiro-global` export target.
- Releases include `SHA256SUMS`, and `install.sh` checks downloads against it.

### Fixed

- `export` no longer overwrites a config that isn't valid JSON, and saves a backup before changing a file.
- Servers whose names end the same way no longer replace each other in exports.
- Docker servers export a working command.
- `audit` no longer treats the `@` in `@scope/name` as a pinned version.
- `fetch --source github:owner/repo` works when the default branch isn't `main`.

### Known issues

- `run` can hang on servers that write a lot of output. Exported configs aren't affected.
- Tool conflicts aren't detected for servers added from the registry, which doesn't list tools.
- Python and Docker servers aren't locked by hash.
