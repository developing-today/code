# Running-world function source submission (#5964)

Lane oc-code-01, task 27742. Atlas public-surface search `5964 server source compilation placement`, query_id `01a249c6-4d23-7853-a166-6b6cafa84b4a`, returned no shareable history; live code and issue history determine this slice.

## Contract

An authenticated admin submits source for an existing world-owned per-user binding through `WorldService`, using the server-configured compiler/platform. Compilation happens outside the actor. Effective world capabilities bound the request; the actor rechecks the current interface expectation before incremental publication. No submitted module bytes, compiler path, platform path, or replacement binding expectation is accepted. This is a host API, not a new public network protocol or player authorization system.

The actor places the candidate in the existing function runtime, persists its content-addressed module and private checkpoint, and acknowledges pending publication. Activation remains at the next normal function tick. Compile/interface/init/restore failures preserve the previous callable. A placement failure rolls back publication without replacing the live instances. Whole-world code is never compiled or installed by this operation.

## Verification

Verified when the production actor/service source submission test observes successive function outputs from server-compiled source, an unchanged whole-world install, and the previous output after compile/activation/placement refusal. A controlled compiler executable maps source fixtures to real Wasm modules; this proves orchestration and trust-boundary plumbing, not compatibility with a tracked Roc release. Existing compiler-specific tests remain responsible for Roc toolchain correctness.

## Limits

The first surface is admin-authenticated, not player-facing. Compiler concurrency uses the existing upload admission gate. Binding grants/interfaces are selected by the world author, not inferred from submitted code. No new HTTP/WebSocket command, per-player authorization, compile economics, or deployment is included. #5964 remains open.
