# Research Supplement: The Recovery Manager of the System R Database Manager (Gray et al., 1981)

- **Track / Cells**: Track A (`A547-A549`)
- **Batch**: `21513-b412` (`code-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [J. Gray, P. McJones, M. Blasgen, B. Lindsay, R. Lorie, T. Price, F. Putzolu, and I. Traiger, "The Recovery Manager of the System R Database Manager," ACM Computing Surveys, Vol. 13, No. 2, June 1981 (PDF)](https://www.mcjones.org/paul/recovery.pdf)
  - [IBM Research Publication Entry](https://research.ibm.com/publications/the-recovery-manager-of-the-system-r-database-manager)

## Overview

This classic ACM Computing Surveys paper documents how System R (IBM's relational database prototype, later shipped in SQL/DS) achieves transaction atomicity and durability across transaction, action, system, and media failures. System R separates an external Research Data System (RDS, handling SQL embedded in PL/I or COBOL) from an internal Research Storage System (RSS), which implements record-at-a-time storage, locking, and recovery.

## Core Recovery Mechanisms

- **Disk-Based Transaction Log (Undo / Redo)**: Transaction undo and redo are driven by records written to a disk-resident recovery log (rather than tape), allowing applications to record auxiliary data in the log for application-specific recovery.
- **Shadow-Page Checkpoints**: System R's checkpoint mechanism is based on differential files (shadow pages) paired with the transaction log so crash recovery restores committed transactions (`T1..T3`) durably while undoing in-progress transactions (`T4..T5`).
- **Savepoints (`SAVE` / `UNDO N`)**: Conversational transactions can declare intermediate savepoints by writing a savepoint record via `SAVE` and later rolling back partial work to savepoint `N` via `UNDO N` without aborting the entire transaction.
- **Quantitative Failure Model**: Drawing on operational measurements (roughly 97 percent of transactions succeed, while transaction undo occurs on the order of twice per minute at 1 tx/s and system restarts every few days), the authors design undo to execute roughly as fast as forward processing and rely on independent redundant copies to tolerate single (and often multiple) failures.

## Specification and Architecture Takeaways

1. **Undo Performance Is a First-Class Path**: Because routine aborts and savepoint rollbacks occur far more frequently than full crashes, undo paths must match forward-execution throughput.
2. **Independent Failure Modes**: Redundancy across shadow checkpoints, disk logs, and media archives only guarantees durability when each copy fails independently.
