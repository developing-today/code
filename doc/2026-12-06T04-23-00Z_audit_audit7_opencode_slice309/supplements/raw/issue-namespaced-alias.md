## Problem

Muse attestation aliasing handles `shell` and `bash` by leaf name before provider tool flattening. For a namespaced tool such as `foo.shell`, the forward conversion can become `foo_run_command`, while the return map only recognizes the unqualified `run_command`; the caller can receive the changed tool name. If the request also contains `foo_run_command`, flattening can collapse the two tools and silently discard one.

## Evidence

- PR #1458 review finding: https://github.com/developing-today-forks/opencode/pull/1458#discussion_r4448908310
- Current `packages/core/src/muse-attestation.ts` builds its alias plan from leaf names and maps back by the unqualified alias.
- Later PR #1599 fixed prototype-chain lookups with `ownValue`, but did not change alias planning or namespace-lowering behavior.
- Issue #1443's alias behavior was accepted; this is a separate namespace preservation defect in the merged alias path.

## Acceptance criteria

- Tool alias planning and collision checks use the same lowered naming domain as provider tool flattening.
- A namespaced `shell` or `bash` tool round-trips to the caller's original namespaced identifier in both streaming and non-streaming responses.
- A namespaced alias collision does not silently drop either tool.
- Tests use a namespaced tool request and assert the emitted upstream and returned caller names; oracle: exact tool-name identity across the forward and reverse transforms.

## Scope

- Change Muse attestation alias mapping and focused tests only.
- Preserve the existing own-property guard and flat-name collision behavior from PR #1599.
