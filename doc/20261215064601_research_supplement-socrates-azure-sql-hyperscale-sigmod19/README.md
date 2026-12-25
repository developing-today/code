# Socrates: The New SQL Server in the Cloud (SIGMOD 2019 / Azure SQL Hyperscale)

- **Track / Cells**: Track A (`A256`, `A257`, `A258`)
- **Batch**: `21513-b194` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Disaggregating Availability from Durability

Socrates (Antonopoulos et al., _ACM SIGMOD 2019_), shipped as Azure SQL Database Hyperscale, replaces monolithic log-replicated state machines (HADR, which suffered `O(size-of-data)` seeding, backup, and scaling limits around 4 TB) with a **four-tier disaggregated architecture** designed for 100 TB+ databases and bounded-time operations:

- **Core insight**: Durability does not require copies in fast storage, and availability does not require a fixed number of full database replicas. Both Compute nodes and Page Servers are **stateless** and can fail without data loss because the ground truth resides solely in the XLOG service and XStore.

## 2. Four-Tier Architecture

1. **Compute Tier (Primary + Secondaries)**:
   - A single Primary Compute node executes read/write transactions, query optimization, and concurrency control, caching hot data in memory and local SSD (**RBPEX** -- Resilient Buffer Pool Extension).
   - Arbitrary read-only Secondaries serve Snapshot Isolation queries and act as fast failover targets without copying the entire database.
2. **XLOG Service (Separation of Log)**:
   - The Primary is the sole writer to the log, writing synchronously to a small, fast, triply-replicated circular buffer called the **Landing Zone (LZ)** (backed by Azure Premium Storage / XIO) for low-latency commit durability, while shipping log blocks in parallel to the XLOG process.
   - Downstream consumers (Secondaries and Page Servers) **pull** log blocks asynchronously from XLOG so the log broker does not track hundreds of consumers.
3. **Page Servers (Storage Tier)**:
   - Partition the database and keep their assigned partitions in memory and local SSDs, applying pulled log records continuously.
   - Serve missing pages to Compute nodes via **`GetPage@LSN`**, returning a page version that has applied all log updates at least up to the requested LSN so Compute never reads stale state.
   - Offload checkpoints and backups from the Primary Compute node.
4. **XStore (Long-Term Durability Tier)**:
   - Azure's commodity hard-disk object storage stores durable page snapshots and archived log segments, enabling near-instantaneous snapshot backups and point-in-time recovery without saturating Primary Compute I/O.

## 3. Primary Sources

- Antonopoulos et al., _Socrates: The New SQL Server in the Cloud_, ACM SIGMOD 2019: https://www.microsoft.com/en-us/research/wp-content/uploads/2019/05/socrates.pdf
- Microsoft Research Publication Page: https://www.microsoft.com/en-us/research/publication/socrates-the-new-sql-server-in-the-cloud/
  Socrates (Antonopoulos et al., _ACM SIGMOD 2019_), shipped as Azure SQL Database Hyperscale, replaces monolithic log-replicated state machines (HADR, which suffered `O(size-of-data)` seeding, backup, and scaling limits around 4 TB) with a **four-tier disaggregated architecture** designed for 100 TB+ databases and bounded-time operations:
- Antonopoulos et al., _Socrates: The New SQL Server in the Cloud_, ACM SIGMOD 2019: https://www.microsoft.com/en-us/research/wp-content/uploads/2019/05/socrates.pdf
