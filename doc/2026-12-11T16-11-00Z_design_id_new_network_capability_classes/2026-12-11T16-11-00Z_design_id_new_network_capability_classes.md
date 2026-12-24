# Capability class assignments for `http.request` and `ws.connect`

- **Issue:** #22112 / IDEA-0061, capability class assignments for names registered after the shipped class table.
- **Related registrations:** `http.request` (#21545) and `ws.connect` (#21547), added to the provider catalog by PR #21662.
- **Status:** Decision recorded; both names reuse the shipped `net.out` class. The implementation already carries these assignments.

## Decision

Keep `http.request` and `ws.connect` in `net.out`. Do not add a class, subsumption edge, or table-version bump. Both providers allow a world to communicate with remote hosts through the operator's exact host-and-port allowlist. Their protocol features change what can be sent on that connection, not the user-meaningful permission consequence: outbound communication from the world.

| Capability     | Existing class | Boundary that preserves the assignment                                                                                                                                                                                  |
| -------------- | -------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `http.request` | `net.out`      | Uses the `http.fetch` host-and-port allowlist, refuses URL credentials, rechecks each redirect hop, and does not use a proxy. It adds methods, bounded headers and a bounded body within that same destination policy.  |
| `ws.connect`   | `net.out`      | Maps `ws`/`wss` to the same `http.fetch` allowlist (`http`/`https`), refuses credentials, and applies per-world socket, message-size and idle-time bounds. Frames remain outbound communication to an allowlisted host. |

`net.out` is already the class for `http.fetch` and `net.connect`. A user deciding whether a world may communicate with remote hosts needs that same disclosure for an HTTP request or WebSocket. The method, body and frame details belong in capability documentation and runtime limits; splitting the class by protocol would not add a distinct permission decision. Both providers stay outside the default ceiling.

## Alternatives considered

- **Add `http.write` or `websocket` classes:** rejected. These would split one outbound-network consequence by transport. The explicit host allowlist and the existing `net.out` disclosure already bound the decision; protocol-level detail does not justify a new permission warning.
- **Use a class narrower than `net.out` because the providers are allowlisted:** rejected. The allowlist limits where the world can connect, but both still send data beyond the world. The class describes outbound network access; it does not promise unrestricted destinations.
- **Leave either name at `CLASS_UNKNOWN`:** rejected. That would emit a generic warning despite the existing network-egress class covering the consequence. Fail-closed lookup remains for any future class id or provider name that has no explicit assignment.

## Compatibility and verification

No existing class meaning changes, so accepted `net.out` baselines do not gain a new category of consequence. `CAP_CLASS_TABLE_VERSION` remains 3. No reserved filesystem class or lattice edge changes.

The shipped tests already pin both assignments in `section_22_assignments_hold_for_every_member`, require the exact `net.out` membership in `reserved_fs_classes_have_no_members_yet`, and check that every registered class id resolves in the shipped table. These are the verification oracle for IDEA-0061's two names; the focused `id-caps` capability-class tests are run on the implementation branch.

**Verified when:** the focused tests show both names map to `CLASS_NET_OUT`, the exact `net.out` membership includes `http.fetch`, `net.connect`, `http.request` and `ws.connect`, and the full registered-class check passes. The corresponding manifest entries must remain excluded from default ceilings and use the documented allowlist checks.

## Sources

- [#22112](https://github.com/developing-today/code/issues/22112) — request to assign classes to newly registered provider names.
- [#21545](https://github.com/developing-today/code/issues/21545) — `http.request` provider contract; its feature record documents the `http.fetch` allowlist and per-hop redirect check.
- [#21547](https://github.com/developing-today/code/issues/21547) — `ws.connect` provider contract; its feature record documents the mapped allowlist and socket bounds.
- [PR #21662](https://github.com/developing-today/code/pull/21662) — registers both providers as `net.out`, off by default.
- `pkgs/id/crates/id-caps/src/cap_class.rs` — `CLASS_NET_OUT`, the explicit assignment oracle, and `CAP_CLASS_TABLE_VERSION`.
- `pkgs/id/crates/id-caps/src/world_caps/catalog.rs` — the two manifest entries and their default-ceiling settings.
- `doc/2026-11-08T10-12-00Z_design_id_capability_diff_semantics/2026-11-08T10-12-00Z_design_id_capability_diff_semantics.md` — the user-meaningful class and subsumption rules.
- `doc/2026-11-23T07-06-00Z_design_id_capability_class_assignments/2026-11-23T07-06-00Z_design_id_capability_class_assignments.md` — #13004 precedent and class table versioning rules.

---

## 2026-12-11T16-30-00Z Verification: existing assignment tests pass

Fleet run [48823052531](https://github.com/dezren39/fleet/actions/runs/48823052531) completed successfully for `agent-next-26-local/22112-cap-class`. The command `cd pkgs/id && cargo test -p id-caps cap_class::tests` passed all six `cap_class` unit tests, including the explicit assignments for `http.request` and `ws.connect`, the exact `net.out` membership, and fail-closed class resolution.

---

## 2026-12-11T16-40-00Z Verification: repeat after current-main merge

After merging the latest `main`, Fleet run [48825758019](https://github.com/dezren39/fleet/actions/runs/48825758019) completed successfully for the same command at the updated branch head. It again passed all six `cap_class` unit tests, including `section_22_assignments_hold_for_every_member` and `reserved_fs_classes_have_no_members_yet`.

---

## 2026-12-11T16-47-00Z Verification: repeat after the latest main merge

The branch then merged the next `main` update, which changed `id-caps/src/declaration.rs`. Fleet run [48827889379](https://github.com/dezren39/fleet/actions/runs/48827889379) completed successfully at that branch head. It passed the same six `cap_class` unit tests, including the two explicit network-provider assignments.
