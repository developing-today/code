# Journal replay, long history (#18847 cliff 3)

- attempted: 2026-12-03 (fleet dispatch runs 47089281638 and 47092214996)
- target: c5bbb95bf11a9c597716c874dc2d856d805023a1 (PR #19101 head)
- run: https://github.com/developing-today-forks/fleet/actions/runs/47092214996
  (curve) and
  https://github.com/developing-today-forks/fleet/actions/runs/47089281638
  (default-budget refusal at the same code shape, head 0ab0c2a84)
- runner: fleet dispatch CI-class runner (GitHub-hosted class),
  debug build — NOT the reference laptop; absolute numbers are
  comparable only within this machine class and build profile
- toolchain: repository flake dev shell (pkgs/id), cargo bench
  harness `world_bench`
- workload: `journal_replay_long` — a journal of N guest input
  events (one member, payloads cycling the eight standard
  strings) built through the live journal append path, restored
  with `WorldCore::restore*`, and the restored replay folded
  through a counting program; oracle = seen count plus the FNV
  digest of the replay stream, compared against the live fixture

## The cliff, located

Under the **default** runtime limits the long-history replay
cliff is a hard wall, not a slowdown: `WorldCore::restore`
charges every journal entry against the world's logical memory
budget (#557), and at the default 64 MiB
`RuntimeLimits.total_memory_bytes` ceiling a history of this
shape is refused just under 10⁶ entries. Verbatim from run
47089281638 at 1,000,000 entries:

```
Error: restore: world is at its memory budget: 67108775 charged + 199 requested exceeds the 67108864-byte logical budget
```

(≈67 B charged per entry, so the default ceiling admits
≈1.0 × 10⁶ entries of this shape.) The tail sweep at 10⁵ and
10⁶ entries completed before the refusal; only the full
restore is gated.

## The curve past the wall

Measured with an explicitly sized server ceiling
(`restore_with_runtime`, 256 B/entry headroom, recorded as
`memory_budget_bytes` on every line), debug build:

|   entries | restore µs/entry | replay µs/entry | hash_equal |
| --------: | ---------------: | --------------: | ---------- |
|     2,000 |             9.55 |            2.16 | true       |
|   100,000 |             8.82 |            2.14 | true       |
| 1,000,000 |             8.73 |            2.05 | true       |

Tail-length sweep (restore of a journal prefix of the stated
tail, same runs):

|   history |    tail | restore µs/entry |
| --------: | ------: | ---------------: |
|     2,000 |      20 |            24.60 |
|     2,000 |     200 |            10.25 |
|   100,000 |   1,000 |             9.53 |
|   100,000 |  10,000 |             8.91 |
| 1,000,000 |  10,000 |             8.79 |
| 1,000,000 | 100,000 |             8.65 |

## Qualification

- Restore and replay per-entry cost is **flat** across two
  decades of history length (10⁵ → 10⁶) and across tail lengths:
  no superlinear term was observed in restore or replay at these
  sizes. The long-history cliff is the memory-budget admission
  wall above, not an algorithmic blow-up.
- The small-tail rows carry fixed setup cost (24.6 µs/entry at
  tail 20), which amortizes by tail ≈ 200.
- One run per size, debug profile, CI-class runner: treat the
  per-entry figures as shape evidence (flat vs superlinear),
  not as latency commitments. Release-profile and
  reference-machine curves remain separate work.
