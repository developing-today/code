# Roadmap: mcpx

`mcpx` is the Go MCP gateway and Code Mode runner in `pkgs/mcpx`. It pools MCP servers behind one daemon, runs TypeScript scripts against them, and hands a running daemon to its successor during upgrades.

This repo is the only source for `mcpx`. The macOS flake in `dezren39/nix` deleted its vendored copy on 2026-10-19 (dezren39/nix#468) and now builds mcpx from a pinned source-only input of this repo, and the OpenCode and OpenChamber forks consume the result. Sources: [`pkgs/mcpx/TODO.md`](../../pkgs/mcpx/TODO.md), [`pkgs/mcpx/docs/`](../../pkgs/mcpx/docs/), and the large mcpx backlog in `dezren39/nix`, which issue #309 re-homed here. Backlog numbers below are written as `nix#N`. How to read this file: [planning README](../README.md).

## Now

| Title                             | Status      | Intent                                                               | Links                  |
| --------------------------------- | ----------- | -------------------------------------------------------------------- | ---------------------- |
| Main is green                     | in-progress | The test, lint, Nix build and conformance checks pass on main again. | #29470, #29501, #28540 |
| One gateway, at parity everywhere | in-progress | The same servers and tools answer whichever client asks.             | #8993, #26822          |

## Next

| Title                                                     | Status      | Intent                                                                                                        | Links            |
| --------------------------------------------------------- | ----------- | ------------------------------------------------------------------------------------------------------------- | ---------------- |
| Script runtime follow-ups                                 | proposed    | Capability probe and clearer parse-failure diagnostics for `--runtime node`, and recipes with `@param` holes. | nix#108, nix#367 |
| The backlog build-out, in its recorded order              | in-progress | Every backlog theme has a place in one order, with the disagreements between themes settled.                  | #1900            |
| One tool surface for OpenCode, OpenChamber, `id` and mcpx | shaped      | An agent finds the same fleet tools wherever it runs.                                                         | #10389, #10393   |
| The AI layer and search                                   | in-progress | Where a model comes from, and everything in mcpx that would use one.                                          | #1891            |

## Later

| Title                               | Status      | Intent                                                                                                                                 | Links                     |
| ----------------------------------- | ----------- | -------------------------------------------------------------------------------------------------------------------------------------- | ------------------------- |
| A write policy                      | proposed    | Ask, allow or deny per call, with the exact call shown when asking. Argument rules and a stop after a write of unknown outcome follow. | nix#340, nix#355, nix#339 |
| A bearer token for `/v1` and `/mcp` | proposed    | Optional authentication on the HTTP surfaces.                                                                                          | nix#338                   |
| Principals and permissions          | idea        | A principal per surface and a permission per operation, declared permissively. The permissive default currently authorizes everyone.   | nix#298, nix#300          |
| An OAuth authorization server       | idea        | Research item.                                                                                                                         | nix#345, #1950            |
| Front codex-connectors-mcp          | idea        | OAuth-authenticated apps without mcpx doing OAuth.                                                                                     | nix#342, nix#346          |
| Packaging test and Nix modules      | proposed    | Install the built artifact and check the MCP handshake. Package, service and config modules for NixOS, nix-darwin and home-manager.    | nix#341, nix#343          |
| Choose between MCP spec revisions   | idea        | A precedence list, `--mcp-spec` and version predicates where revisions conflict.                                                       | nix#307                   |
| Tool views and composed tool sets   | idea        | Rename, pin and hide tools, cross-server namespaces, script-backed tools.                                                              | nix#114                   |
| Hooks                               | idea        | Lifecycle hooks on exec and config-declared hooks over the event bus.                                                                  | nix#81, nix#112, #1885    |
| Docs: the book and its site         | planned     | One manual, on its own site, that agents and people can both read.                                                                     | #1888, #1890              |
| A public endpoint with sign-in      | in-progress | mcpx is reachable from outside behind Google sign-in and a machine token.                                                              | #13657                    |

## Ideas

| Title                                  | Status | Intent                                                                       | Links         |
| -------------------------------------- | ------ | ---------------------------------------------------------------------------- | ------------- |
| WebAssembly as a sandboxed tool source | idea   | wazero, and the component model as the tool boundary.                        | nix#299       |
| Roc as a script language               | idea   | Whether mcpx should be a Roc platform.                                       | nix#296       |
| Reach a daemon by identity             | idea   | Find a daemon by its Iroh identity, and the Go-binding question that raises. | nix#297       |
| A sentence in, a reviewed script out   | idea   | Natural language to script.                                                  | nix#294       |
| Embedding mcpx                         | idea   | A public Go API, a C ABI and WASM.                                           | nix#84, #1877 |
| A web frontend served by the daemon    | idea   | No second build system.                                                      | nix#86        |
| Adapter import                         | idea   | A declaration generated from completions, man pages and `--help`.            | nix#295       |

## Done

Completed work is recorded in GitHub — see closed issues and merged PRs.
