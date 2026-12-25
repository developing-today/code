# Meta CacheLib (OSDI 2020): General-Purpose Hybrid DRAM and Flash Caching Engine

- **Batch**: `21513-b293` (`Track A`, cells `A388`-`A390`)
- **References**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - https://www.usenix.org/conference/osdi20/presentation/berg (Berg et al., _The CacheLib Caching Engine: Design and Experiences at Scale_, 14th USENIX OSDI '20, pp. 753-768)
  - https://files.usenix.org/s3fs-public/cdn/osdi20-berg.pdf

## 1. Motivation: General-Purpose Caching Library vs. Bespoke Caches

Large web services deploy caching across dozens of layers -- CDN caches (serving ~70% of Facebook web requests with an order-of-magnitude latency reduction), social-graph caches, application-data caches, and database page buffers. Maintaining separate, hand-tuned caching engines for each service duplicates engineering effort and prevents improvements (such as hybrid flash support or admission tuning) from propagating across the fleet.

CacheLib addresses this trade-off by shipping as an embeddable, thread-safe **C++ caching library** that provides shared, production-hardened building blocks (indexes, slab allocators, eviction policies, DRAM-to-flash tiering, and stability/warm-restart mechanisms) while letting individual services plug in domain-specific key layouts, consistency hooks, and admission logic.

## 2. Workload Diversity and Working-Set Dynamics

Berg et al. characterize six production caching workloads and highlight three empirical properties that drive CacheLib's architecture:

1. **Skew Varies Widely**: Workloads such as SocialGraph and CDN exhibit lower Zipfian skew (harder to cache) than simple key-value workloads, while storage page caches are not strictly Zipfian.
2. **Rapid Popularity Churn**: Measuring the probability that the top-10% most-requested objects remain popular after $x$ hours reveals a steep drop even within a single hour, meaning static or slow-reacting cache sizing quickly loses hit ratio.
3. **Large Working Sets Need Hybrid Media**: Services with multi-terabyte working sets cannot economically fit exclusively in DRAM, motivating seamless spill-over from DRAM into local NVMe flash without requiring every application team to write its own flash wear-management layer.

## 3. Core Engine Architecture

- **DRAM Slab Allocator and Pools**: CacheLib partitions DRAM into isolated pools and fixed-size allocation classes (slabs) with background slab rebalancing, minimizing fragmentation and preventing one object size class or tenant from starving others.
- **Pluggable Eviction and Indexing**: Exposes a clean, thread-safe API over lock-sharded hash indexes and configurable eviction policies (such as LRU variants and segmented queues) so services can tune CPU vs. hit-ratio trade-offs without rewriting concurrency primitives.
- **Hybrid DRAM + Flash Tiering (Navy)**: Evicted DRAM items can be selectively admitted to local flash (subject to write-rate/admission policies to respect SSD endurance limits), separating small-object and large-object flash layouts to keep RAM index overhead and write amplification bounded.
- **Operational Stability**: Supports warm restarts (persisting cache state across process upgrades via shared memory / flash metadata) so deploying new service binaries does not trigger thundering-herd cold-cache storms against backend databases.

## 4. Architectural Takeaways

- Consolidating cache infrastructure into an embeddable library lets improvements in flash endurance, slab rebalancing, and warm restarts scale across heterogeneous services simultaneously.
- Because object popularity decays rapidly over hours and skew differs sharply across workloads, adaptive memory/slab allocation and workload-aware flash admission matter more than micro-optimizing a single static eviction heuristic.
  - https://www.usenix.org/conference/osdi20/presentation/berg (Berg et al., _The CacheLib Caching Engine: Design and Experiences at Scale_, 14th USENIX OSDI '20, pp. 753-768)
