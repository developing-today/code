# Scuba: Diving into Data at Facebook (PVLDB 2013)

- **Track / Cells**: Track A (`A262`, `A263`, `A264`)
- **Batch**: `21513-b198` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Real-Time In-Memory Architecture

Scuba (Abraham et al., _PVLDB 2013_) is Facebook's distributed in-memory analytical database built for sub-second interactive ad-hoc queries over live operational telemetry (code regression analysis, bug monitoring, performance debugging, and trend spotting across 1,000+ tables):

- **Memory-bound ingestion and expiration**: Ingests millions of event rows per second completely into RAM across hundreds of commodity servers (144 GB RAM each in the paper's cluster) and continuously expires the oldest data at the same rate so memory stays bounded.
- **Leaf Nodes**: Each server is partitioned into logical storage units called **Leaf Nodes** scaled to CPU core count (8 leaves per server in the paper's evaluation). Every leaf holds a partition of most tables, and queries fan out across all leaves in parallel.

## 2. Multi-Level Aggregation Tree and Bounded-Latency Partial Results

To prevent a single root node from becoming a fan-in bottleneck across hundreds of machines, Scuba executes queries over a dynamic **aggregation tree** of depth `L = ceil(log_F(N))` with fanout `F`:

1. **Roles**: Every machine runs one Aggregator process that always serves as a **Leaf Aggregator** for its local leaves and can dynamically act as an **Intermediate Aggregator** or **Root Aggregator** for incoming queries.
2. **Scatter-gather execution**: Each Aggregator forwards the query to its children in parallel and merges child partial results as they arrive.
3. **Timeout-bounded availability**: When all children respond _or_ the query timeout expires, the Aggregator stops waiting and returns the consolidated partial result together with response-coverage statistics -- prioritizing interactive sub-second responsiveness over waiting indefinitely for stragglers or failed nodes.

## 3. Primary Sources

- Abraham et al., _Scuba: Diving into Data at Facebook_, PVLDB Vol. 6, No. 11 (2013), pp. 1057--1067: https://research.facebook.com/publications/scuba-diving-into-data-at-facebook/
- CMU 15-799 Paper PDF Mirror: https://15799.courses.cs.cmu.edu/fall2013/static/papers/p767-wiener.pdf
  Scuba (Abraham et al., _PVLDB 2013_) is Facebook's distributed in-memory analytical database built for sub-second interactive ad-hoc queries over live operational telemetry (code regression analysis, bug monitoring, performance debugging, and trend spotting across 1,000+ tables):

3. **Timeout-bounded availability**: When all children respond _or_ the query timeout expires, the Aggregator stops waiting and returns the consolidated partial result together with response-coverage statistics -- prioritizing interactive sub-second responsiveness over waiting indefinitely for stragglers or failed nodes.

- Abraham et al., _Scuba: Diving into Data at Facebook_, PVLDB Vol. 6, No. 11 (2013), pp. 1057--1067: https://research.facebook.com/publications/scuba-diving-into-data-at-facebook/
