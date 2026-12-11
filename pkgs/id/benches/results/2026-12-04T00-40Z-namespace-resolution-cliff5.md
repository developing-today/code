# Namespace resolution by namespace size (#18847 cliff 5)

- attempted: 2026-12-04, one dispatch
- run (org-run, GitHub-hosted runner, 4 vCPU, 15 GiB):
  [47236658676](https://github.com/developing-today/code/actions/runs/47236658676)
  (branch head `42359acf1`, PR #19460)
- build: `cargo bench` profile (optimized)
- workload: `namespace_resolution`. N synthetic worlds, each listed by
  three subscribed registry layers. Every world signs seq 1, 2 and 3;
  the layer at `index % 3` holds seq 3 and the other two hold the
  lower ones, so each layer is the declared winner for a third of the
  namespace. Per lookup: `search` the three lists by the world's name,
  then `arbitrate` the three layers' offers for the matched world.
  Two modes: every layer up, and the first layer unreachable (its
  offer is `Offer::Failed`). `ID_BENCH_NS_ENTRIES=1000,10000,100000`,
  `ID_BENCH_NS_QUERIES=200`, names sampled evenly across the
  namespace.
- oracle: the resolved world is the searched one and its seq is the
  declared winner's under the resolver's rule (highest valid seq wins;
  2 when the seq-3 layer is the one that is down)

This is a CI-class host, not the reference laptop. The numbers give the
curve's shape on this host class; they are not latency commitments.

## The curve

Every case resolved all 200 lookups to the declared winner
(`oracle_ok=200`).

| Entries | Mode             | Lookup p50 / p90 / p99 (ms) | Search p50 / p99 (ms) | Arbitrate p50 / p99 (ms) |
| ------: | ---------------- | --------------------------- | --------------------- | ------------------------ |
|   1,000 | all up           | 0.239 / 0.249 / 0.261       | 0.127 / 0.142         | 0.111 / 0.124            |
|   1,000 | first layer down | 0.201 / 0.209 / 0.215       | 0.127 / 0.137         | 0.074 / 0.084            |
|  10,000 | all up           | 1.486 / 1.550 / 1.649       | 1.299 / 1.469         | 0.187 / 0.266            |
|  10,000 | first layer down | 1.425 / 1.472 / 1.498       | 1.301 / 1.345         | 0.128 / 0.185            |
| 100,000 | all up           | 14.231 / 14.864 / 15.426    | 13.330 / 14.524       | 0.877 / 1.606            |
| 100,000 | first layer down | 13.867 / 14.249 / 14.949    | 13.259 / 14.036       | 0.589 / 1.003            |

Fixture build (signing 3N announcements, including them and publishing
three lists, untimed): 180 ms at 10³, 1.8 s at 10⁴, 18.9 s at 10⁵.

## What it shows

Lookup cost is linear in namespace size and search dominates it.
`search` scans every entry of every subscribed list and lowercases each
name, at about 44 ns per listed entry (13.3 ms over 3 × 10⁵ entries,
1.3 ms over 3 × 10⁴). At 10⁵ worlds that is 15 ms p99 per lookup on
this host; at 10⁶ it would be about 150 ms, before any network.

`arbitrate` grows too, more slowly: 0.11 ms at 10³ to 0.88 ms at 10⁵.
Its own work is constant (three signature checks), but each layer's
offer comes from `registry_offer`, which finds the world with a linear
scan of that list's entries (`RegistryList::entry`).

A failed layer does not slow resolution: with the first layer down the
lookup is slightly faster, because one fewer offer is verified, and the
precedence oracle holds in both modes.

Both linear terms have direct fixes that this run does not make: an
index from world id to entry in a published list, and a name index (or
a prefix structure) for search. Neither changes the resolver's rule.

What this does not measure: opinion chains longer than one hop,
upstreams that disagree on content rather than seq, real network fetch
of the lists, and the leasing renewal traffic of IDEA-0476.
