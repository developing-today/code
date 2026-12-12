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

## Verified when

`roc test pkgs/id/apps/basalt-borough/game/main.roc` passes tests whose oracles assert: a worker cannot cross an absent stair; both stairs connect the three depths; two equal-priority orders complete in insertion order; basalt is conserved after each step; and a save/restore followed by the same manual step produces the same clock, ledger, stairs, and order queue. Fleet builds the world Wasm, browser Wasm, and stdio hosts from the same game package. The manifest-derived app roster and Games catalog include `basalt-borough`.

## Change log

- 2026-12-12T10-40-10Z: Initial slice design recorded before implementation.
