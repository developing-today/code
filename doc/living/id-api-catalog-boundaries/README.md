# Publisher API catalogue and world preflight are separate

Decision for [#27645](https://github.com/developing-today/code/issues/27645),
using the [RFC 9727 supplement](../../20261218071902_research_supplement-rfc9727-api-catalog-well-known-uri/README.md).
A publisher API catalogue answers “which APIs does this publisher expose?”
It is not a list of worlds and cannot answer whether a caller can join
one. The current ID Axum path `GET /.well-known/id/world/{world_id}/preflight`
(`well_known_world_preflight` in
`pkgs/id/crates/id-web/src/default_home_routes/caps_preflight/mod.rs`, backed
by `WorldService::preflight_manifest` with `state.run_apps` fallback and
ETag/304 handling, alongside the separate
`/.well-known/id-transport-advertisement` route and `/.well-known` mount
guard in `pkgs/id/crates/id-web/src/lib.rs`) resolves metadata for a **named
world**. The separate `pkgs/id/contract/world-openapi.v1.json` (OpenAPI 3.1.0,
version `1`) describes only the 12 `/api/world/*` and `/id/session/*` HTTP
routes registered by `world_routes` / `world_http_routes` in
`pkgs/id/crates/id-web/src/world_ws.rs`, including the session carrier (and
excludes `/.well-known/*`, `/api/caps/*`, `/ws/world`, and explore/invite
pages). Neither source alone authorizes public exposure of an origin, tenant,
world or management operation.

**Defer an API catalogue endpoint.** Revisit when a publisher has multiple
stable, deliberately discoverable API descriptions with an actual client
that needs to find them. Make the catalogue an explicit publisher-owned list
of those descriptions, not an enumeration of mounted routes, tenant
names or world handles. If publication is approved, check the existing
edge path reservation work in
[#25352](https://github.com/developing-today/code/issues/25352) first. Do
not derive a public catalogue automatically from a development router or a
private OpenAPI document.

**Keep preflight and admission separate.** A future test can model two
publishers with different disclosed APIs and the same friendly world name.
Expect the correct origin's API links only; emitting or following a
catalogue link must neither alter authentication nor create a world.
Unknown and undisclosed resources must not acquire a new discovery path.
This evaluates checked-in sources only; it does not assert a live DNS,
routing, or hosted policy result.

## Automation & Schedule Registry

Scheduled workflows covering this area are indexed in the [Fleet Schedule Registry](../../fleet-schedule-registry.md):

- [`id-check.yml`](../../../.github/workflows/id-check.yml) (`41 8 * * *`, daily at 08:41 UTC and `workflow_dispatch`): Runs scheduled and manually dispatched `id` package verification and repository checks.
- [`nix-ci.yml`](../../../.github/workflows/nix-ci.yml) (`17 8 * * *`, daily at 08:17 UTC and `workflow_dispatch`): Runs scheduled and manually dispatched Nix flake builds and cross-package checks.

## Contract and living-spec cross-references

Verified against `7eb9e07792a168a286fb089ab5902a59f331d48d`:

- **OpenAPI contract**: [`pkgs/id/contract/world-openapi.v1.json`](../../../pkgs/id/contract/world-openapi.v1.json) (OpenAPI `3.1.0`, version `1`) defines **12** path templates totaling **16** HTTP operations across `/api/world/*` and `/id/session/*`.
- **Active Axum route modules**: [`caps_preflight/mod.rs`](../../../pkgs/id/crates/id-web/src/default_home_routes/caps_preflight/mod.rs), [`id-web/src/lib.rs`](../../../pkgs/id/crates/id-web/src/lib.rs), and [`world_ws.rs`](../../../pkgs/id/crates/id-web/src/world_ws.rs).
- **Canonical living specifications**: [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md).
