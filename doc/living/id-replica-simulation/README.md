# Use seeded scenarios before relying on replica timing

Decision for the Physalia portion of
[#27644](https://github.com/developing-today/code/issues/27644) and the
[Physalia supplement](../../20261217160713_research_supplement-aws-physalia-millions-of-tiny-databases-nsdi20/README.md).
Adopt repeatable scenarios as an engineering method, not the consensus
implementation or its reported timing target.

The existing `pkgs/id/examples/id-netsim` example (`lib.rs`, `clock.rs`, and
`journal.rs`) permits seeded jitter, directional loss, branch forking, and
deterministic replay via `Plan` (`new`, `fork`, `partition`,
`set_link_timing`, `observe_between` / `trace_between`), `PeerClocks`, and
`VirtualJournal`. Adjacent trace windows reconstruct the same observed
arrivals (`adjacent_trace_windows_reconstruct_seeded_replay`), forked plans
isolate branch edits (`fork_repeats_the_queued_prefix_and_next_jitter_draw`,
`fork_edits_stay_local_to_its_branch`), directional partitions heal on
schedule (`partition_is_directional_and_heals_at_its_end`), and the in-memory
journal tests committed prefix recovery
(`link_and_journal_replay_preserves_only_committed_prefix` and
`reopening_discards_the_partial_tail_without_advancing_the_record_index`).
Neither witness proves a real world replica has fenced an old writer or that
a read will observe a committed write. An arrival in the simulator is not an
application acknowledgement.

## One bounded next check

For the lease and handover work already tracked in
[#27653](https://github.com/developing-today/code/issues/27653), start with
an identical seeded history and fork two futures at the handover decision:

- In one future, the old writer's outstanding send arrives before handover.
  It can remain in the recovered prefix if it actually committed.
- In the other, delay that same send beyond the accepted handover and
  replay it once after a normal interruption. Record its typed outcome
  separately from delivery; it must not extend the new epoch as the old writer.

Record the seed, simulated clock sequence, directed link plan, writer epoch,
and observed committed prefix for each branch. Make the expected accept/refuse
results independent of the simulated transport log. Promote the scenario
only after exercising the real writer-fence and persistent replay boundaries
with the same frozen inputs. A later live network rehearsal can answer
separate transport questions. No latency target or availability guarantee
follows from the simulator.
