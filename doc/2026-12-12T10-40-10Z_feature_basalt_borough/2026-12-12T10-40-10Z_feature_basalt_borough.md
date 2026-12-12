# Basalt Borough — first playable slice

Issue: [developing-today/code#23600](https://github.com/developing-today/code/issues/23600)

## Request and intent

The issue asks for eight original, independent Roc games. The first is Basalt Borough: designate rooms across three depths and connect stairs so a worker cannot enter an isolated room. The shared brief calls for a per-world resource ledger, manual clock/work-order steps, a bounded versioned save, deterministic continuation, an accessible web/line game, and a result record.

This PR takes only Basalt Borough; the remaining seven games stay unchecked on the parent issue.

## Initial design

- Represent six rooms (two per depth) with a role that players can designate. Horizontal neighbors on each depth share a corridor. The worker starts at the upper entrance.
- Build stair links between depths 0–1 and 1–2 through work orders. A worker may change depth only across a completed stair link; a blocked move leaves the worker in place.
- Each world has one basalt ledger with a fixed starting balance of two blocks. Each completed stair costs one block. The invariant is `available + spent = initial`; no command mints basalt.
- `Step` advances the world clock once and processes one ready work order, ordered by lower numeric priority and then earlier order ID. This makes ties deterministic and lets the save/resume oracle compare a continued world.
- Keep the game pure and host-neutral. The same `Game.program` serves `roc-world`, `roc-web-wasm`, and `roc-stdio`; one line command is one manual action/step. Saves use version 1 and cap the order queue so serialized state remains bounded.

## Implemented first slice

The first bounded slice implements room-to-room movement in the pure game reducer: the two rooms on one depth share a corridor, a vertical move is refused with `isolated-room` unless the corresponding stair is present, and only room slots in the three-depth map are accepted. The existing failing-first expect covers the missing-stair case; added expects cover corridor movement and a connected stair. This does **not** yet make Basalt Borough a complete or registered playable app.

## Slice 2 — manual stair work orders and basalt ledger

`OrderStair` creates a bounded-domain work order for `stair_01` or `stair_12`, assigning a monotonically increasing insertion ID and recording numeric priority/readiness. Invalid or duplicate stair orders are refused without changing the links or ledger. `ReadyOrder` marks a pending order ready. Each `Step` advances the manual clock once and completes at most one ready order, selected by lowest numeric priority and then lowest insertion ID. A completed stair costs one basalt block; unready and unaffordable orders do not change links or ledger. Roc expects cover first-insertion ties, priority ordering, one-order-per-step, resource conservation, rejected orders, and unready/unaffordable behavior.

Verification status: the red-first baseline is terminal. Fleet run `48995070071` tested the test-only ref `b9366b77c164` and reported 36 passed, 8 expected stair/work-order expect failures, and zero compiler errors. The final pinned Roc test passed all 46 expects on implementation commit `53324c049de3a1715fc2f0705bbed991f1052c8c` in [Fleet run `49006498055`](https://github.com/developing-today-forks/fleet/actions/runs/49006498055). The remote log records the target HEAD and `All (46) tests passed in 140.5 ms`.

## Remaining before Basalt Borough is complete

Implement bounded versioned snapshot/restore and complete result records, then add app metadata plus world/browser/stdio hosts and playability smoke, and register the game in the catalog. The eight-game parent checklist remains open.

## Full game verification target

`roc test pkgs/id/apps/basalt-borough/game/main.roc` must cover: a worker cannot cross an absent stair; both stairs connect the three depths; two equal-priority orders complete in insertion order; basalt is conserved after each step; and a save/restore followed by the same manual step produces the same clock, ledger, stairs, and order queue. Fleet must build the world Wasm, browser Wasm, and stdio hosts from the same game package. The manifest-derived app roster and Games catalog must include `basalt-borough`.

## Change log

- 2026-12-12T10-40-10Z: Initial slice design recorded before implementation.
- 2026-12-12T18-01Z: Recorded terminal Fleet verification for slice 2 on `53324c049de3a1715fc2f0705bbed991f1052c8c`.
