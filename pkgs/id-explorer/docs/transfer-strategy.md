# Transfer decisions

The #32489 planner runs after authorization and cache negotiation. The
host supplies the verified miss set in stable order, an independent
#32476 policy version pin and current evidence authority. Planning never
grants access or issues a request. Delivery remains responsible for
checking classification, verifying every item and enforcing byte limits.

## Inputs and cost model

`decideTransfer({ policy, expectedVersion, authority, inputs })` accepts
up to 1,000 numeric miss sizes and the same number of expected per-item
compression ratios. Durations are milliseconds. Bandwidth is bytes per
millisecond. The host supplies the projected `assemblyMs` **at the
reported load**, including load-related slowdown, and the expected
`bundleRatio` for a custom assembly. The planner applies no additional
load multiplier.

A reusable candidate supplies the encoded container size, total encoded
waste bytes, zero-based `covered` miss indices and edge status. A hot
edge requires its measured bandwidth. The planner derives coverage from
the sum of covered miss **bytes** divided by total miss bytes. For a
zero-byte miss set the coverage fraction is zero. Waste is divided by
the full encoded container size. The residual set consists of the miss
positions outside the candidate. Only an authorized candidate belongs
in these inputs. For one chunked miss, the host may supply the exact
`diffBytes` and matching `objectBytes` from the #32491 tree comparison.

For a miss subset S, let P(S) be the sum of size times expected ratio
and n(S) the number of items. Times are computed before rounding. The
selected byte estimate rounds the aggregate up to a whole byte.

| Strategy         | Estimated bytes           | Estimated milliseconds                                                     |
| ---------------- | ------------------------- | -------------------------------------------------------------------------- |
| Individual for S | P(S)                      | ceil(n(S) / parallel) × latencyMs + P(S) / bandwidth + n(S) × overheadMs   |
| Reusable         | bundleBytes + P(residual) | latencyMs + bundleBytes / selectedBandwidth + individual time for residual |
| Custom           | total × bundleRatio       | latencyMs + total × bundleRatio / bandwidth + assemblyMs                   |
| Partial          | diffBytes                 | latencyMs + diffBytes / bandwidth                                          |

Only the container part of a hot reusable transfer uses edge bandwidth.
The residual items always use the ordinary link.

## Guard order

1. A fully held request costs zero and selects `none`.
2. A chunk difference strictly below the policy fraction wins first.
3. A candidate must have at least one covered item, meet the minimum
   byte coverage and stay at or below the waste limit. Reuse wins unless
   custom delivery would save both bytes and elapsed time and assembly
   is permitted. This compares the actual link estimates without inventing
   a bandwidth cutoff.
4. Small miss sets go individually. When an assembly floor is set, this
   guard also requires total bytes strictly below that floor.
5. The remaining sets use a custom bundle unless a measured load veto
   applies. Above that veto an eligible reusable bundle wins at
   step 3 and other sets go individually.

The initial policy accepts 0.80 coverage, 0.35 waste, a 0.70 difference
fraction and eight items. The flat representation cutoff, assembly floor
and veto remain unset unless a versioned policy supplies measured values.
Representation selection belongs to the host. An explicit chunk tree
already describes the selected representation.

## Replay

The immutable decision retains the policy version, effective settings,
numeric inputs, estimated times, reason, strategy and estimated bytes.
The #32474 log can retain the version with redacted numeric inputs,
strategy, estimate, observed bytes and completion flag. Keep the
corresponding policy record under its version. Covered positions let
replay reconstruct noncontiguous residual costs without logging names,
URLs or content addresses.

`replayTransfer({ policy, authority, decision })` verifies the historical
policy against the recorded version, derives the decision again and
checks its outcome. It accepts a full decision or the authorized numeric
log row. Observed bytes and completion describe the past transfer and
never enter its prediction. This replay reproduces a planning decision.
It neither retrieves bytes nor establishes the integrity of an external
log.
