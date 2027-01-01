# Hidden view

Use `HiddenView.own_only` for games where players may only see their own hand,
or `HiddenView.others_only` for games where players may see all hands except
their own. Either function redacts all hands for out-of-range seats.
For spectators or archives, use `HiddenView.concealed` explicitly. For custom seat-level policies, `HiddenView.by_visibility(viewer, flags, hands)` accepts one boolean per seat in seat order and redacts all hands if the viewer is out of range or `flags` does not match the seat count.

Each row is `Visible(cards)` or `Redacted(count)`, in original seat order. Counts
are public by design; use a different projection if hand sizes are secret.
Bind the seat from trusted session state before projection, and serialize only the
projected view. This helper does not authenticate viewers or enable ABI v2.

From `pkgs/id`, run `roc test packages/id-hidden-view/tests/package.roc` with
the pinned compiler. The external fixture checks that changing hidden cards (but
not the public counts) leaves a viewer's projection unchanged.

For a public upcard in an otherwise hidden hand, use `by_card_visibility`.
The trusted policy supplies one flag for each card, in seat and slot order.
The output keeps every slot in place as `FaceUp(value)` or `FaceDown`.
An unknown viewer or any missing/extra seat or card flag masks every face,
including seats with a locally well-formed row. As with hand-level views,
the caller still binds the viewer and provides the policy. For spectator or
archive card-level views, use `HiddenView.all_face_down(hands)` to mask every
slot as `FaceDown`.

Inspection helpers operate directly on projected outputs without touching the
unredacted model: `HiddenView.hand_len`, `HiddenView.is_visible`, and
`HiddenView.visible_cards` inspect `Hand(a)` rows; `HiddenView.visible_slots`
and `HiddenView.count_face_up` inspect `List(Slot(a))` rows.

For callers toggling between own-hand and others-only visibility dynamically,
`HiddenView.project(viewer, hands, reveal_own)` is the underlying helper behind
`own_only` (`reveal_own = Bool.True`) and `others_only`
(`reveal_own = Bool.False`), redacting all hands when `viewer` is out of range.
The module exposes two polymorphic row/slot types:
`Hand(a) : [Visible(List(a)), Redacted(U64)]` and
`Slot(a) : [FaceUp(a), FaceDown]`.

## Commitments

`HiddenView.commit(salt, payload, hash)` publishes a `Commitment`
(`{ digest : List(U8), salt : List(U8) }`) for a secret payload (a deck
order, a placement) before play; `HiddenView.verify_commitment` checks
the reveal. The caller supplies the hash — id-hash `Sha256.digest_bytes`
fits the `List(U8) -> List(U8)` shape — so this package stays
zero-dependency. Salt and payload are length-prefixed (8-byte
little-endian each via `HiddenView.length_prefix` and
`HiddenView.frame_commitment`) before hashing, so shifting bytes across
the salt/payload boundary cannot forge a reveal. Keep the salt
unpredictable and secret until reveal; an empty salt commits to a
guessable payload.

New callers should prefer `HiddenView.commit_checked(salt, payload, hash)`,
which refuses salts shorter than 16 bytes (`Err(SaltTooShort)`), and
`HiddenView.reveal(commitment, payload, hash)`, which returns
`Ok(payload)` only when `verify_commitment` succeeds and
`Err(RevealMismatch)` otherwise. For whole-table rounds,
`HiddenView.commit_checked_all(entries, hash)` commits every seat
atomically (returning `Err(SaltTooShort)` if any seat's salt falls
below 16 bytes), and `HiddenView.reveal_all(commitments, payloads, hash)`
verifies every seat in order (returning `Err(RevealMismatch)` on a
count mismatch or any failing seat without partial reveals).

Historical Battleship snapshots use `legacy_battleship_commit` and
`legacy_battleship_verify` with their exact existing ASCII salt alphabet,
8–64 byte rule, pipe delimiter and SHA-256 hexadecimal digest. These
explicit compatibility functions do not replace the length-prefixed
format, never try another framing on a failed opening, and are not a
recommendation for new protocols.

## Testing

Run the external consumer test suite from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-hidden-view/package.roc
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-hidden-view/tests/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-hidden-view/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-hidden-view/tests/package.roc
```

- [package.roc](package.roc) exports `[HiddenView]` (`0` inline `expect` assertions in [HiddenView.roc](HiddenView.roc)).
- [tests/package.roc](tests/package.roc) imports this package via the `hidden` alias and runs [tests/Consumer.roc](tests/Consumer.roc) (`27` `expect` assertions).

## Host ABI & Platform Contract

- **Pure Roc library boundary:** [`package.roc`](package.roc) declares `package [HiddenView] {}` with zero external package dependencies, zero host imports, and zero runtime capabilities.
- **Distinct from host-bound app contracts:** Unlike Wasm guests targeting [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (Plaza ABI v1) or [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (Web Wasm ABI v1), or native stdio apps targeting [`pkgs/id/examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md), this package exports no host entry points (`layout`, `records`, `snapshot`, `restore`) and declares no capability `wants` (see [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).

## Scheduled CI coverage

Nightly CI checks [`HiddenView.roc`](HiddenView.roc) (`commit_checked_all :` witness,
#26103) in [`scripts-test.yml`](../../../../.github/workflows/scripts-test.yml)
(scheduled daily at `17 7 * * *` UTC plus `workflow_dispatch`, tracked in
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)).
Package-wide `pkgs/id` validation runs in:

- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) — `id`, daily at `08:41 UTC` (`41 8 * * *`), plus `workflow_dispatch` (`5`–`60` minute per-job timeouts).
- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) — `id roc game`, daily at `07:17 UTC` (`17 7 * * *`), plus `workflow_dispatch` (`5`–`180` minute per-job timeouts).
- [Patch-Series Exchange Protocol](../../../../doc/living/patch-series-exchange.md) — governs producer/consumer patch bundles for `pkgs/id/` changes.
