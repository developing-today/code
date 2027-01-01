# Cloudflare Containers Sep 2026 `dm-thin` `skip_block_zeroing` Cross-Tenant Disk Exposure, Firecracker Isolation Boundaries, and Multi-Tenant LVM-Thin / LINSTOR Hardening (2026)

- **Slug**: `cloudflare-containers-sep-2026-dm-thin-skip-block-zeroing-cross-tenant-disk-exposure-firecracker-and-lvm-thin-linstor-hardening-2026`
- **Lane**: `databases-authz-infra` (Research Library Lane 4)
- **Status**: `r2` (Deep-Dive Research)
- **Last Researched**: `2026-12-31`
- **Next Refresh**: `2027-06-30`
- **Refs**: `#20785`
- **Related Articles**:
  - [Cloudflare Containers `ctx.container`, Durable Object Scheduling, Snapshots & Dec 2026 Legacy Sunset](./cloudflare-containers-ctx-container-durable-object-scheduling-snapshots-and-dec-2026-legacy-sunset-2026.md)
  - [Cloudflare Durable Objects Dec 2026 SQLite Cold Storage Export, 30-Day PITR & Container Root Capability Caveats](./cloudflare-durable-objects-dec-2026-sqlite-cold-storage-export-30d-pitr-and-container-root-capability-caveats-for-launchpad-and-fleet-2026.md)
  - [Cloudflare Sandbox SDK (2025–2026): Durable Objects, Firecracker MicroVM Containers & R2 Snapshots](./cloudflare-sandbox-sdk-2025-2026-durable-objects-firecracker-microvm-containers-r2-snapshots-671ms-cold-start-and-vs-dynamic-workers-for-launchpad-and-fleet-2026.md)
  - [LINSTOR 1.36.0 CBT Incremental DRBD Backups, Snapshot Cloning & H2 Durability](./linstor-1360-cbt-incremental-drbd-backups-snapshot-cloning-h2-durability-and-drbd-utils-9362-2026.md)
  - [OpenZFS 2.3–2.4.5 RAIDZ Expansion, Special vdev & LINSTOR/DRBD ZFS vs. LVM-Thin/QCOW2 on Talos](./openzfs-23-to-245-2025-2026-raidz-expansion-special-vdev-zvol-allocation-throttling-and-linstor-drbd-zfs-vs-lvm-thin-qcow2-on-talos-2026.md)
  - [Cozystack 1.7–1.8: `blockstor-go`, LINSTOR, Talm, Talos 1.14 & DRBD/ZFS Gotchas](./cozystack-17-to-18-blockstor-go-linstor-talm-talos-114-drbd-zfs-gotchas-and-cncf-incubation-2026.md)
  - [DRBD 9.35 Variable Bitmap Granularity, Resync Without Replication & CBT](./drbd-935-variable-bitmap-granularity-resync-without-replication-cbt-and-windrbd-1215-dec-2026-linbit-sds-for-talos-linstor-and-homelab-2026.md)

## 1. Executive Summary

On **September 4, 2026**, security researcher **Oren Yomtov** (Accomplish) responsibly disclosed a cross-tenant storage isolation vulnerability affecting **Cloudflare Containers**, **Cloudflare Sandboxes**, and **Cloudflare Browser Run** (all sharing the same Firecracker + Linux `dm-thin` root-disk pipeline), jointly published by Cloudflare and Accomplish on **September 24, 2026** ([Cloudflare Blog](https://blog.cloudflare.com/containers-cross-tenant-vulnerability/), [Accomplish Blog](https://accomplish.ai/blog/escaping-the-cloudflare-sandbox/)).

The root cause was a single host storage-pool flag: **`skip_block_zeroing`** enabled on shared multi-tenant Linux device-mapper thin-provisioning (`dm-thin`) pools configured with a **64 KiB** thin-block size. Because `dm-thin` allocates physical storage in 64 KiB chunks on first write, writing a single **4 KiB** block into an unmapped 64 KiB region of `/dev/vdc` forced allocation of a recycled 64 KiB physical block from a previously deleted container without zeroing it, leaving up to **60 KiB per 64 KiB chunk** readable via raw `/dev/vdc` reads.

Beyond Cloudflare's fleet remediation (completed across live pools by Sep 7 and cached OCI `dm-thin` snapshots by Sep 19, 2026), this incident exposes a **general multi-tenant block-storage hazard** directly relevant to `developing-today/code`:

1. **Launchpad & Fleet on Cloudflare Containers / Sandbox SDK**: Hypervisor boundaries (Firecracker microVMs) do not compensate for unzeroed shared block pools or root-accessible raw block devices (`/dev/vdc`); secrets must never land on ephemeral container disks when Outbound Workers or short-lived scoped tokens can mediate egress.
2. **Self-Hosted Multi-Tenant LVM-Thin / LINSTOR / Firecracker / Cozystack (Homelab & Fleet)**: Turning off `allocation/thin_pool_zero` (`lvchange -Z n` / `skip_block_zeroing`) to chase write IOPS reproduces the exact same `(chunksize - 4 KiB)` cross-tenant data leak, and flipping `-Z n` back to `-Z y` **does not** sanitize already-provisioned blocks or cached snapshot layers (`lvmthin(7)`).

## 2. Architecture & Root Cause: Firecracker + `dm-thin` `skip_block_zeroing`

### 2.1 Storage Stack Topology

Verified from [Cloudflare's technical post-mortem](https://blog.cloudflare.com/containers-cross-tenant-vulnerability/) and [Linux Kernel `dm-thin` documentation](https://docs.kernel.org/admin-guide/device-mapper/thin-provisioning.html):

- **Compute Isolation**: Each Cloudflare Container (and by extension Cloudflare Sandbox and Browser Run instance) executes inside a dedicated **Firecracker** microVM on multi-tenant bare-metal hosts; customers cannot select or pin the underlying host.
- **Writable Root Disk**: Firecracker exposes a per-container writable root block device to the guest VM as **`/dev/vdc`**, backed on the host by a Linux **`dm-thin`** (`dm-thin-pool`) thin-provisioned volume.
- **Shared Pool Geometry**: Affected host pools used a **64 KiB** thin-block size (`128` 512-byte sectors — the minimum allowed by `dm-thin`, which supports multiples of 64 KiB from 64 KiB to 1 GiB). When a container's thin volume was deleted, its physical 64 KiB blocks returned to the shared host pool serving multiple customer accounts.
- **The Misconfiguration**: The `dm-thin` pool constructor included the optional feature argument **`skip_block_zeroing`**, which instructs the kernel target to skip zeroing newly provisioned physical blocks before exposing them to a thin device.

### 2.2 Why Unmapped Reads Looked Safe — and How Partial Writes Leaked 60 KiB

A subtle property of `dm-thin` masked the bug from naive checks:

- **Unmapped reads return zeroes**: Reading an unmapped region of a fresh thin volume does **not** allocate a physical block; `dm-thin` synthesizes zeroes directly.
- **Sub-chunk writes trigger unzeroed allocation**: When a guest writes a **4 KiB** block into a 64 KiB-aligned unmapped region (e.g., free space inside the guest's `ext4` filesystem), `dm-thin` allocates a 64 KiB physical block from the shared pool. Only the 4 KiB write is overwritten; with `skip_block_zeroing` active, the remaining **60 KiB** of that 64 KiB physical block retain whatever bytes the previous tenant wrote before deletion.
- **Raw device readback**: Reading `/dev/vdc` directly after the 4 KiB probe returns the unmodified 60 KiB remainder from the prior tenant's deleted container.

### 2.3 Proof-of-Concept Steps & Empirical Validation (`ext4` `metadata_csum`)

Verified from [Cloudflare's post-mortem](https://blog.cloudflare.com/containers-cross-tenant-vulnerability/):

1. Provision a container on a Workers Paid account and open `/dev/vdc`.
2. Record a baseline read of `/dev/vdc`.
3. Locate 64 KiB-aligned regions corresponding to free space in the guest's `ext4` filesystem and write one aligned 4 KiB block into each region.
4. Re-read those 64 KiB regions from `/dev/vdc` and inspect only the 60 KiB portions not overwritten by the probe.

To prove foreign-tenant origin without exfiltrating customer secrets, Accomplish used **`ext4` directory block checksums (`metadata_csum`)**, which incorporate filesystem UUID and inode metadata:

- **Control check**: 162 of 162 blocks deliberately created and deleted in the researchers' own test filesystem were correctly attributed to that filesystem.
- **Production validation (6 placements)**: Across **5,614 testable directory blocks**, **0** belonged to the researchers' test filesystem, identifying **2,700 distinct foreign directory inodes**.
- **Fleet prevalence**: Residual foreign material appeared on **18 of 24 placements** and **20 of 22 underlying nodes across 4 continents**, including directory structures, database pages, and structurally complete SQLite databases (and, per Accomplish's summary, Chromium profiles, `.env`, and credential files).
- **Blast-radius bounds**: An attacker could not select a specific victim, host, or actively attached disk, nor modify live tenant data or availability. Cloudflare scanned retained historical disk-I/O telemetry for the characteristic write-vs-read amplification signature (4 KiB writes yielding >4 KiB reads of newly allocated blocks) and reported **no evidence of malicious exploitation** outside authorized researcher and Cloudflare validation.

## 3. Remediation Mechanics & The Cached Snapshot Trap

Cloudflare's incident timeline ([Cloudflare Blog](https://blog.cloudflare.com/containers-cross-tenant-vulnerability/)) highlights a two-phase fix that every `dm-thin` / LVM-thin operator must understand:

| Timestamp (UTC, Sep 2026) | Milestone                                                                         |
| ------------------------- | --------------------------------------------------------------------------------- |
| `2026-09-04 15:26`        | Oren Yomtov (Accomplish) reports the issue via HackerOne                          |
| `2026-09-04 18:45`        | Cloudflare opens security incident and confirms production pool config            |
| `2026-09-04 21:27`        | Runtime fix and block-reuse regression test merged                                |
| `2026-09-04 22:03`        | Pool configuration changes merged for new and live pools                          |
| `2026-09-04 23:15`        | Fleet rollout starts                                                              |
| `2026-09-07 06:13`        | Pool config rollout completes; clearing old pool data begins                      |
| `2026-09-14 10:50`        | Accomplish confirms PoC no longer reproduces                                      |
| `2026-09-14 12:52`        | Bug bounty awarded                                                                |
| `2026-09-19 15:03`        | Cleanup of all pre-mitigation cached OCI `dm-thin` snapshots completes fleet-wide |
| `2026-09-24`              | Joint public disclosure published                                                 |

### 3.1 Why Disabling `skip_block_zeroing` Alone Was Insufficient

As explicitly documented in [`lvmthin(7)`](https://man7.org/linux/man-pages/man7/lvmthin.7.html):

> If zeroing mode is changed from `n` to `y`, previously provisioned blocks are not zeroed.

In a container platform that maintains a per-host cache of prepared **`dm-thin` snapshots for OCI image layers**, removing `skip_block_zeroing` only sanitizes _newly_ allocated blocks. Any new container cloned from a pre-mitigation cached layer snapshot inherits **already-mapped** thin blocks — including unzeroed residual bytes lurking inside `ext4` free space of that cached snapshot. Cloudflare therefore had to:

1. Drain hosts during off-peak hours,
2. Retire and restart all running container VMs, and
3. Purge every host's cached OCI image `dm-thin` snapshots so layers were rebuilt exclusively from zeroed allocations.

## 4. Linux Kernel `dm-thin` & LVM2 (`lvmthin(7)`) Design Trade-Offs

Verified against [Linux Kernel `dm-thin` docs](https://docs.kernel.org/admin-guide/device-mapper/thin-provisioning.html) and [`lvmthin(7)` (LVM2 2.03.45, Dec 2026)](https://man7.org/linux/man-pages/man7/lvmthin.7.html):

| Mechanism / Option                                      | Default                             | Security / Isolation Behavior                                                                                                                                                    | Performance & Operational Trade-Off                                                                                                                                                                                                                |
| ------------------------------------------------------- | ----------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `dm-thin` zeroing (`allocation/thin_pool_zero`, `-Z y`) | Enabled (`z` in col 8 of `lv_attr`) | Kernel zeroes every newly provisioned thin chunk before exposing it to the thin LV                                                                                               | Write amplification on first allocation of each chunk; larger chunks (`>= 512 KiB`) amplify first-write latency                                                                                                                                    |
| `skip_block_zeroing` (`-Z n` / `thin_pool_zero = 0`)    | Disabled                            | **Unsafe for multi-tenant pools**: sub-chunk writes expose `(chunksize - write_size)` bytes of prior deleted volumes                                                             | Eliminates allocation-time zeroing I/O; kernel docs suggest larger chunks (`128 MiB`) only when zeroing is off and single-tenant trust holds                                                                                                       |
| `--discards passdown` / `nopassdown` / `ignore`         | `passdown`                          | `fstrim` only unmaps _entire_ unused chunks; partial-chunk free space and blocks pinned by snapshots remain mapped                                                               | Discards cannot substitute for `thin_pool_zero = 1` as a tenant-isolation boundary                                                                                                                                                                 |
| Per-volume ephemeral `dm-crypt` / LUKS                  | Opt-in (not default in `dm-thin`)   | Cryptographic erasure on key destruction: even unzeroed physical blocks yield ciphertext indistinguishable from noise                                                            | Adds CPU/AES-NI overhead and key lifecycle plumbing, but provides defense-in-depth independent of pool zeroing                                                                                                                                     |
| ZFS `zvol` (`volblocksize`)                             | Copy-on-write per `volblocksize`    | ZFS never returns unallocated physical blocks from freed space on partial writes; reads of unallocated blocks return zeroes and CoW writes allocate fresh sectors with zero-fill | Higher RAM/ARC footprint and write amplification vs. LVM-thin (see [OpenZFS vs. LVM-Thin on Talos](./openzfs-23-to-245-2025-2026-raidz-expansion-special-vdev-zvol-allocation-throttling-and-linstor-drbd-zfs-vs-lvm-thin-qcow2-on-talos-2026.md)) |

### 4.1 Fact vs. Vendor Claim vs. Open Gaps

- **Verified Facts**: The `dm-thin` `skip_block_zeroing` behavior, 64 KiB chunk size, 4 KiB -> 60 KiB leak mechanics, `ext4` `metadata_csum` validation counts (5,614 directory blocks / 2,700 foreign inodes across 6 placements; 18/24 placements and 20/22 nodes across 4 continents), `lvmthin(7)` non-retroactive zeroing semantics, and Sep 4–19 remediation timeline are all corroborated across primary disclosures and kernel/LVM2 documentation.
- **Vendor Claims (Unverifiable Externally)**: Cloudflare's statement that historical disk-I/O telemetry showed zero malicious exploitation prior to Accomplish's report relies on internal telemetry retention and signature completeness (e.g., an attacker issuing full 64 KiB reads or pacing probes differently could alter ratio heuristics, though Cloudflare notes their detection was calibrated against both the PoC and internal reproduction).
- **Open Architectural Gaps**: Cloudflare's post-mortem does not state whether per-VM ephemeral `dm-crypt` encryption or guest-side raw block-device capability restrictions (`CAP_SYS_RAWIO` / `/dev/vdc` access) were added alongside removing `skip_block_zeroing`. On Sep 30, 2026 — six days after disclosure — Cloudflare also announced rebuilt Containers with 6x faster starts and public-beta filesystem snapshots, making ongoing verification of snapshot-layer zeroing invariants important.

## 5. Cross-Platform, Wasm & Android Implications

- **Wasm / V8 Isolates vs. MicroVM Block Storage**: Pure Cloudflare Workers (V8 isolates) and Wasm sandboxes have no guest block device (`/dev/vdc`) or host `dm-thin` pool; their isolation boundary is memory/capability-based rather than block-storage-based. When **Launchpad** or **Fleet** drops down from Workers/Wasm into **Cloudflare Containers / Sandbox SDK** (or self-hosted Firecracker/Kata microVMs) to run native Linux toolchains, Android SDK/Gradle builds, or Chromium, the attack surface expands to include host storage-pool block reuse and guest block-device access.
- **Android / Mobile CI Runners**: Ephemeral Linux container runners executing Android builds often hold signing keystores, Gradle caches, or `google-services.json` on writable root volumes. Never stage long-lived signing keys on shared multi-tenant ephemeral block storage without memory-backed `tmpfs` or short-lived KMS/OIDC signing proxies.

## 6. Concrete Relevance & Actionable Hardening for `developing-today/code`

### 6.1 Launchpad & Fleet on Cloudflare Containers / Sandboxes

1. **Zero-Secret Ephemeral Root Disks**: Treat `/dev/vdc` in Cloudflare Containers and Sandboxes as untrusted ephemeral scratch. Inject upstream API credentials via **Cloudflare Outbound Workers** (zero-trust egress proxy) or short-lived, task-scoped tokens kept in `tmpfs` (`/dev/shm`), never persisted to `.env` or SQLite files on the container rootfs.
2. **Audit Non-Root & Capability Hygiene**: Pair this with our existing [Cloudflare Durable Objects & Container Root Capability Caveats](./cloudflare-durable-objects-dec-2026-sqlite-cold-storage-export-30d-pitr-and-container-root-capability-caveats-for-launchpad-and-fleet-2026.md) guidance — run untrusted agent/build code as an unprivileged UID inside the container so compromised code cannot open `/dev/vdc` directly even if a host storage regression occurs.

### 6.2 Homelab, Fleet & Cozystack (`LINSTOR` + `LVM_THIN` / `DRBD` / `Firecracker`)

If any Talos, Cozystack, XCP-ng XOSTOR, or bare-metal Firecracker host uses `LVM_THIN` / `dm-thin` pools for multi-tenant workloads or agent sandboxes:

1. **Enforce `thin_pool_zero = 1` (`-Z y`) Across Every Shared Pool**:
   ```bash
   lvs -o vg_name,lv_name,lv_attr,zero,discards,chunksize --select 'lv_layout=thin,pool'
   ```
   Verify `zero` reports `zero` (or `1`) and column 8 of `lv_attr` is `z`. Reject any tuning guide that recommends `lvchange -Z n` (`skip_block_zeroing`) on pools shared across trust boundaries.
2. **Purge Cached Snapshot Layers After Any Zeroing Policy Change**: If an existing thin pool is ever flipped from `-Z n` to `-Z y`, immediately rotate running VMs/containers and rebuild all cached base-image thin snapshots (LVM2 does not retroactively zero existing mappings).
3. **Prefer Cryptographic Isolation or ZFS `zvol` for Untrusted Multi-Tenant Sandboxes**: For untrusted tenant workloads on Threadripper homelab or Fleet bare metal, either wrap ephemeral thin LVs in per-instance `dm-crypt` with random ephemeral keys destroyed on teardown, or place multi-tenant VM disks on OpenZFS `zvol` pools (trading higher RAM/CoW overhead for immunity to `skip_block_zeroing`-style partial-chunk leaks).

## 7. Primary Sources & References

1. Cloudflare Blog (Rushil Mehra, Cody Roseborough, Avishek Sarkar, Hrushikesh Deshpande, Sep 24, 2026): [How Cloudflare addressed a cross-tenant data exposure vulnerability in Containers](https://blog.cloudflare.com/containers-cross-tenant-vulnerability/)
2. Accomplish Security Research Blog (Oren Yomtov, Sep 24, 2026): [Escaping the Cloudflare sandbox](https://accomplish.ai/blog/escaping-the-cloudflare-sandbox/)
3. Linux Kernel Documentation (v7.4.0): [Device Mapper Thin Provisioning (`dm-thin`, `skip_block_zeroing`)](https://docs.kernel.org/admin-guide/device-mapper/thin-provisioning.html)
4. Linux Manual Pages (LVM2 2.03.45, Dec 13, 2026): [`lvmthin(7)` — LVM thin provisioning (`thin_pool_zero`, `--discards`, non-retroactive zeroing)](https://man7.org/linux/man-pages/man7/lvmthin.7.html)
5. Cloudflare Blog Tag Archive (Sep 30, 2026 & May 13, 2026 context): [Posts tagged "Containers"](https://blog.cloudflare.com/tag/containers/)
