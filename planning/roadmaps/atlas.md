# Roadmap: Atlas

Atlas is the fleet's index: every corpus (conversations, memory files, notes, repository docs, research) brought in through connectors into one place to search, with a query surface for agents and people and standing evaluation sets that say whether it is any good. The search itself is a Rust binary and a service built on it (`pkgs/atlas-search`).

Written on 2026-11-23 from the programme's epics and checked against them on 2026-12-24. A row's status is read from its issue's own labels on that day: an issue in review or in progress is `in-progress`, one filed with its steps and not started is `planned`, a design is `shaped`.

## Now

| Title                                                              | Status      | Intent                                                                                                                                                                           | Links                                 |
| ------------------------------------------------------------------ | ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------- |
| The Atlas programme: one search and memory index over every corpus | in-progress | Every corpus ingested through a connector into one staging index, one way of embedding with each corpus's model named, a surface to query it, and evaluation sets as the oracle. | #8983                                 |
| Backup mesh                                                        | in-progress | Every Turso database to R2 as fourteen days of deltas, copies on the laptop and in Drive, the D1 and laptop databases into Turso, and restores verified in rotation.             | #9093, #13456, #13457, #13458, #13463 |
| Shard consumer: serve mode and replicas that persist               | in-progress | The search role serves from shards, with embedded replicas kept between runs.                                                                                                    | #6666, #11213                         |
| A hot cache in D1                                                  | in-progress | Invalidation by tenant events is in. The measurement that says what it saves waits on the cache being switched on.                                                               | #13107                                |
| Metadata schema v1, and how it may change                          | in-progress | Additive only, with extras and strict enums.                                                                                                                                     | #9095                                 |

## Next

| Title                                      | Status      | Intent                                                                                                       | Links         |
| ------------------------------------------ | ----------- | ------------------------------------------------------------------------------------------------------------ | ------------- |
| Boundary remediation                       | planned     | Rows that carry secrets leave the production store. Waits on four safeguards: #5670, #12406, #14131, #14132. | #8479, #12406 |
| Memory slice 3: the query surface over MCP | planned     | Agents query the one index through the mcpx namespace.                                                       | #8625, #17146 |
| Provenance registry                        | in-progress | Where each chunk occurs, extracts addressed by their content, and vectors resolved across databases.         | #3125         |

## Later

| Title                                                          | Status      | Intent                                                                                                                                          | Links |
| -------------------------------------------------------------- | ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------- | ----- |
| The ingestion programme                                        | shaped      | Updates half-automated: what is ingested, how content is versioned, one model of provenance, deltas only, and feedback from what was retrieved. | #6018 |
| First-pass ingestion of every corpus                           | planned     | Every code repository and every document that can be found.                                                                                     | #6025 |
| Atlas for `id`: storage economics, benchmarks, recommendations | in-progress | `id` searches through Atlas, at a cost that has been measured.                                                                                  | #9109 |
