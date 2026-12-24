# TypeScript 7 & 7.1 `contentMappers` Migration for id Web (Starter Draft)

- **Slug**: `typescript-7-and-71-contentmappers-migration-for-id-web-starter`
- **Category**: Web Frontend & Type-Checking Toolchains
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [TypeScript 7.0 Native Go Compiler (`tsgo` -> `tsc`) & 7.1 Beta Programmatic API (2026)](./typescript-7-native-go-compiler-and-71-beta-api-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Plan a low-risk TypeScript `7.0.x` adoption path for web frontends in `developing-today/code`:

1. Benchmark native Go `tsc 7.0.x` in Nix CI (comparing default 4 workers vs. `--singleThreaded` in small runners).
2. Track `TypeScript 7.1` GA and `typescript-eslint` stable support before retiring any `6.0.x` lint/AST pipeline.
