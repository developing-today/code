# OpenCode V2 adapter

This directory contains the packaged OpenCode V2 integration. Its entrypoint is
`v2/index.ts`; the repository profile at
`.opencode/v2-profile/plugins/mcpx-session-v2/` re-exports that entrypoint, so
there is one implementation source.

The V1 mcpx adapter (`mcpx-session.ts`, `mcpx-tui.tsx`, and `mcpx/`) and the
root `.opencode/plugin/` mirror were retired by PR #19876. The V2 profile is
the supported native integration. For its verified API, options and lifecycle,
see [`pkgs/mcpx/docs/opencode-plugin-v2.md`](../../docs/opencode-plugin-v2.md).

## Verification

From the repository root, the pinned V2 CLI load check is:

```sh
node --test .opencode/scripts/mcpx-v2-cli.test.mjs
```

From `pkgs/mcpx`, the V2 adapter and shared core tests are:

```sh
bun test plugin/opencode/v2/ plugin/core/
```
