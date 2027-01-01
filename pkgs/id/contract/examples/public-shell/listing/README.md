# Example shell listing

`listing.json` lists the example artifact from the parent directory's suite
under the
[`shell-listing.v1.schema.json`](../../../shell-listing.v1.schema.json) profile.
`report.json` is the strict-profile report that
`id world contract --check-suite ../suite.json --json` produced for that suite
at the revision recorded in the report's `contract` object. The listing cites the report by the BLAKE3 digest of
its exact bytes, so the report is kept byte for byte and the formatter skips
it.

To publish a listing, sign the document (`SHELL_LISTING_PROFILE` =
`"id-shell-listing"`, `SHELL_LISTING_PROFILE_VERSION` = `1`, citing
`CONFORMANCE_REPORT_EVIDENCE` = `"conformance-report"` via `contract_digest`
and `blake3_digest`) as the payload of a program bundle with the
`id-shell-listing-v1` category (`SHELL_LISTING_CATEGORY`,
`id_worlds::shell_listing::publish_listing`) and publish that bundle on any
program registry. The bundle's author key is the publisher. A reader verifies
the bundle with `id_worlds::shell_listing::read_listing`, fetches the cited
reports, and calls `id_worlds::shell_listing::inspect` with its own contract,
publisher trust list, optional trusted verifiers and independent
verifications, and what it saw on a registry and when.

Independent verifiers (#20320) can reproduce a cited report and publish a
companion `ShellVerification` bundle (`SHELL_VERIFICATION_CATEGORY` =
`"id-shell-verification-v1"`, `SHELL_VERIFICATION_PROFILE` =
`"id-shell-verification"`, `SHELL_VERIFICATION_PROFILE_VERSION` = `1`,
`REPRODUCED_OUTCOME` = `"reproduced"`) using
`id_worlds::shell_listing::publish_verification` and
`id_worlds::shell_listing::read_verification` (implemented in
`crates/id-worlds/src/shell_listing/verification.rs` and re-exported from
`id_worlds::shell_listing`).

The artifact digest and the source location are fixture values. This example
is not release evidence, and the report in it is the publisher's self-report.
The negative cases (corrupt or missing evidence, an incompatible contract pin,
a changed artifact with the old report, an unknown publisher, a stale or
delisted listing, and an unsupported required profile) are covered in
`crates/id-worlds/src/shell_listing/tests.rs`, and independent-verification
cases are covered in `crates/id-worlds/src/shell_listing/tests/verification.rs`.

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences (see the registry for live workflow totals rather than hardcoded counts).
- [ID CI Check Workflow](../../../../../../.github/workflows/id-check.yml) — nightly `pkgs/id` workspace checks (`41 8 * * *` / daily `08:41 UTC` + manual `workflow_dispatch`, `5`–`60` minute per-job timeouts).
- [Patch Series Exchange Contract](../../../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.

## Living Roc Host ABI Cross-Reference

Public-shell listings and host-compatibility profiles under `pkgs/id/` integrate with the living Roc host ABI contracts audited at `20771b70d47f`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view`).
