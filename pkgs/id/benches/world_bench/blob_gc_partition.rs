//! The `blob_gc_partition` workload: cliff 4 of the six-cliff programme
//! (#18847, IDEA-0516; plan in `book/research/research-scale-hosting.md`,
//! "Cliff 4"). The property under test is garbage-collection safety
//! under partition, not throughput: an unreferenced blob on one host may
//! be the only copy of a blob another host references through a
//! reference that has not replicated yet.
//!
//! Three hosts: A, B (offline for the middle half of the run) and S,
//! the hosted backstop. Each host runs the real collector unmodified:
//! its own `id_store::reference_generation::GenerationAuthority` (fence
//! and key non-reuse attested, so the collector deletes) and its own
//! `id_store::gc::CollectionManifest` over an `id_store::gc::MemoryObjectStore`.
//! Every `gc_every` ticks a host proposes every blob it holds; the
//! authority keeps the referenced ones, fences the rest, and the
//! collector deletes a fenced key once the grace has run out.
//!
//! Fixture (deterministic, splitmix64): N blobs of 512 KiB to 1.5 MiB
//! (sizes only; the store holds byte counts, so the default 10,240 blobs
//! stand for about 10 GiB without allocating it). Four kinds:
//!
//! - stable: on every host, referenced throughout;
//! - garbage (10%): on every host, its only reference removed at tick
//!   10, so every host should reclaim it (the liveness check);
//! - hand-off (5%): uploaded on A and mirrored to S, referenced
//!   everywhere, never fetched by B (lazy). Early in the partition B
//!   adds a new reference and A removes the old one, so A and S see the
//!   blob unreferenced while B's reference waits behind the partition;
//! - partition uploads (10%): uploaded on B while offline, referenced on
//!   B only until it reconnects.
//!
//! References replicate as add/remove operations, one tick after they
//! happen between connected hosts and at reconnect across the partition.
//! A host whose authority already fenced a blob refuses the late
//! reference (it is no longer referenceable); the reconnect repair then
//! resurrects the blob from any surviving copy (`begin_resurrection`,
//! upload, `commit_resurrection`) and re-commits the reference. Repair
//! is anti-entropy after reconnect: each round every host fetches what
//! its graph view references and it lacks, from any host that still
//! holds a retrievable copy, up to `ID_BENCH_GC_LINK_MIB` per host per
//! round. Transfers are whole blobs and the limit is soft: a round always
//! moves at least one blob, so a blob larger than the limit still
//! progresses and that round exceeds it. Byte transfer is modelled, so convergence is reported in
//! rounds and bytes moved, not wall time; the collector's own CPU cost
//! (plan and step) is real and timed.
//!
//! Oracle, per grace setting: every host's graph view is equal after
//! reconnect; `lost` counts referenced blobs with no copy left on any
//! host; inventories are equal when every host holds a live copy of
//! every referenced blob that survived. Stable blobs must never be lost
//! and every garbage blob must be reclaimed on every host (both are
//! errors). Hand-off losses are the measurement: one `profile
//! blob_gc_partition` line per grace, as a percentage of the partition
//! length, records them.
//!
//! Sizes: `ID_BENCH_GC_BLOBS` (default 10240), `ID_BENCH_GC_PARTITION_TICKS`
//! (default 500; the run is twice that, plus the tail the grace needs),
//! `ID_BENCH_GC_EVERY` (default 50), `ID_BENCH_GC_GRACE_PCTS` (comma list,
//! default `25,50,100,200`) and `ID_BENCH_GC_LINK_MIB` (default 1024).
//! `--quick` runs 512 blobs, a 200-tick partition and grace 50 and 100.

use std::collections::{BTreeMap, BTreeSet};

use super::*;

use id_store::gc::{Budget, Candidate, CollectionBasis, CollectionManifest, MemoryObjectStore};
use id_store::reference_generation::{
    CanonicalId, ContentId, GenerationAuthority, GenerationError, PhysicalKey, ReferenceId,
};

/// Host A, the uploader of hand-off blobs.
const HOST_A: usize = 0;
/// Host B, offline for the middle half of the run.
const HOST_B: usize = 1;
/// Host S, the hosted backstop.
const HOST_S: usize = 2;
/// Every host.
const HOSTS: [usize; 3] = [HOST_A, HOST_B, HOST_S];

/// A collector step with no budget limit: the workload measures safety,
/// so a step never stops early.
const UNBOUNDED: Budget = Budget {
    objects: usize::MAX,
    bytes: u64::MAX,
};

const MIB: u64 = 1024 * 1024;

/// What a blob is in the fixture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Stable,
    Garbage,
    Handoff,
    PartitionUpload,
}

/// One replicated reference operation.
#[derive(Clone, Copy, Debug)]
enum RefOp {
    Add(CanonicalId, ReferenceId),
    Remove(CanonicalId, ReferenceId),
}

/// An operation in flight from one host to another.
struct Message {
    deliver_at: u64,
    from: usize,
    to: usize,
    op: RefOp,
}

/// splitmix64, so the fixture is stable across runs without a hash crate.
const fn gc_mix(mut state: u64) -> u64 {
    state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A deterministic 32-byte ID for `index` in `domain`.
fn gc_id(domain: u64, index: u64) -> [u8; 32] {
    let mut state = domain.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ index;
    let mut id = [0u8; 32];
    for chunk in id.chunks_mut(8) {
        state = gc_mix(state);
        chunk.copy_from_slice(&state.to_le_bytes());
    }
    id
}

/// One host: its authority, store, graph view and collector state.
#[derive(Default)]
struct Host {
    authority: GenerationAuthority,
    store: MemoryObjectStore,
    /// The references this host's graph view holds, per content.
    view: BTreeMap<ContentId, BTreeSet<ReferenceId>>,
    /// The key this host stored a content's bytes under.
    held: BTreeMap<ContentId, PhysicalKey>,
    manifests: Vec<CollectionManifest>,
    late_refused: u64,
    resurrected: u64,
}

impl Host {
    fn new() -> Self {
        let mut host = Self::default();
        host.authority.attest_fence_proven();
        host.authority.attest_non_reuse_proven();
        host
    }

    fn ensure_registered(&mut self, canonical: CanonicalId) -> Result<()> {
        if self.authority.canonical(&canonical.content_id).is_none() {
            self.authority
                .register(canonical)
                .map_err(|error| anyhow::anyhow!("blob_gc_partition: register: {error:?}"))?;
        }
        Ok(())
    }

    /// The key holding this host's copy, if its bytes are still here.
    fn copy(&self, content: &ContentId) -> Option<PhysicalKey> {
        self.held
            .get(content)
            .copied()
            .filter(|key| self.store.contains(key) && self.authority.key_retrievable(key))
    }

    /// Whether this host serves the content: a live current generation
    /// and its bytes under the current key.
    fn serves(&self, canonical: &CanonicalId) -> bool {
        self.authority.is_retrievable(canonical)
            && self
                .authority
                .current_key(canonical)
                .is_ok_and(|key| self.copy(&canonical.content_id) == Some(key))
    }

    fn upload(&mut self, canonical: CanonicalId, bytes: u64) -> Result<()> {
        self.ensure_registered(canonical)?;
        let key = self
            .authority
            .current_key(&canonical)
            .map_err(|error| anyhow::anyhow!("blob_gc_partition: current key: {error:?}"))?;
        self.store.put(key, bytes);
        self.held.insert(canonical.content_id, key);
        Ok(())
    }

    fn apply(&mut self, op: RefOp) -> Result<()> {
        match op {
            RefOp::Add(canonical, reference) => {
                self.view
                    .entry(canonical.content_id)
                    .or_default()
                    .insert(reference);
                self.ensure_registered(canonical)?;
                match self.authority.commit_reference(&canonical, reference) {
                    Ok(()) => {}
                    Err(GenerationError::Tombstoned { .. }) => self.late_refused += 1,
                    Err(error) => anyhow::bail!("blob_gc_partition: commit reference: {error:?}"),
                }
            }
            RefOp::Remove(canonical, reference) => {
                if let Some(refs) = self.view.get_mut(&canonical.content_id) {
                    refs.remove(&reference);
                }
                if self.authority.canonical(&canonical.content_id).is_some() {
                    self.authority
                        .remove_reference(&canonical, &reference)
                        .map_err(|error| {
                            anyhow::anyhow!("blob_gc_partition: remove reference: {error:?}")
                        })?;
                }
            }
        }
        Ok(())
    }

    /// One collector pass: plan every held blob, then step every open
    /// collection. Returns the time spent planning and stepping.
    fn gc_pass(
        &mut self,
        canonical: &BTreeMap<ContentId, CanonicalId>,
        sizes: &BTreeMap<ContentId, u64>,
        grace: u64,
        now: u64,
    ) -> (Duration, Duration) {
        let start = Instant::now();
        let candidates: Vec<Candidate> = self
            .held
            .keys()
            .filter(|content| self.copy(content).is_some())
            .map(|content| Candidate {
                content: canonical[content],
                bytes: sizes[content],
                basis: CollectionBasis::Unreferenced,
            })
            .collect();
        self.manifests.push(CollectionManifest::plan(
            &self.authority,
            &candidates,
            grace,
        ));
        let planned = start.elapsed();
        let step_start = Instant::now();
        for manifest in &mut self.manifests {
            manifest.step(&mut self.authority, &mut self.store, now, UNBOUNDED);
        }
        self.manifests.retain(|manifest| !manifest.is_complete());
        (planned, step_start.elapsed())
    }
}

/// Whether hosts `x` and `y` can talk at `tick`.
const fn connected(x: usize, y: usize, tick: u64, partition: (u64, u64)) -> bool {
    let offline = tick >= partition.0 && tick < partition.1;
    !(offline && (x == HOST_B || y == HOST_B))
}

/// What one grace setting produced.
struct Outcome {
    lost: u64,
    lost_stable: u64,
    handoff_rescued: u64,
    late_refused: u64,
    resurrected: u64,
    garbage_left: u64,
    views_equal: bool,
    inventory_equal: bool,
    convergence_rounds: u64,
    repair_bytes: u64,
    plan_times: Vec<Duration>,
    step_total: Duration,
    ticks: u64,
}

/// The fixture: each blob's canonical ID, size and kind.
struct Fixture {
    canonical: BTreeMap<ContentId, CanonicalId>,
    sizes: BTreeMap<ContentId, u64>,
    kinds: Vec<(CanonicalId, Kind)>,
    kind_of: BTreeMap<ContentId, Kind>,
}

fn gc_fixture(blobs: u64) -> Fixture {
    let mut canonical = BTreeMap::new();
    let mut sizes = BTreeMap::new();
    let mut kinds = Vec::with_capacity(blobs as usize);
    let mut kind_of = BTreeMap::new();
    for index in 0..blobs {
        let id = CanonicalId {
            content_id: gc_id(1, index),
            payload_id: gc_id(2, index),
        };
        let size = 512 * 1024 + gc_mix(index ^ 0xB10B) % MIB;
        // Every twentieth blob is a hand-off, every tenth (offset 1)
        // garbage, every tenth (offset 2) a partition upload.
        let kind = match index % 20 {
            0 => Kind::Handoff,
            1 | 11 => Kind::Garbage,
            2 | 12 => Kind::PartitionUpload,
            _ => Kind::Stable,
        };
        canonical.insert(id.content_id, id);
        sizes.insert(id.content_id, size);
        kind_of.insert(id.content_id, kind);
        kinds.push((id, kind));
    }
    Fixture {
        canonical,
        sizes,
        kinds,
        kind_of,
    }
}

#[allow(clippy::too_many_lines)]
fn gc_run(
    fixture: &Fixture,
    partition_ticks: u64,
    gc_every: u64,
    grace: u64,
    link_bytes: u64,
) -> Result<Outcome> {
    let mut hosts: Vec<Host> = HOSTS.iter().map(|_| Host::new()).collect();
    let partition = (partition_ticks / 2, partition_ticks / 2 + partition_ticks);
    let mut queue: Vec<Message> = Vec::new();
    let mut scheduled: BTreeMap<u64, Vec<(usize, RefOp, Option<u64>)>> = BTreeMap::new();

    // Initial state, converged by construction (no messages).
    let mut handoffs = Vec::new();
    for (position, (canonical, kind)) in fixture.kinds.iter().enumerate() {
        let size = fixture.sizes[&canonical.content_id];
        let reference = gc_id(3, position as u64);
        let position = position as u64;
        match kind {
            Kind::Stable | Kind::Garbage => {
                for host in &mut hosts {
                    host.upload(*canonical, size)?;
                    host.apply(RefOp::Add(*canonical, reference))?;
                }
                if *kind == Kind::Garbage {
                    scheduled.entry(10).or_default().push((
                        HOST_A,
                        RefOp::Remove(*canonical, reference),
                        None,
                    ));
                }
            }
            Kind::Handoff => {
                hosts[HOST_A].upload(*canonical, size)?;
                hosts[HOST_S].upload(*canonical, size)?;
                for host in &mut hosts {
                    host.apply(RefOp::Add(*canonical, reference))?;
                }
                // 10 to 99 ticks into the partition, wrapped so a short
                // partition still hides every hand-off reference.
                let at = partition.0 + (10 + position % 90) % partition_ticks.max(1);
                let fresh = gc_id(4, position);
                scheduled.entry(at).or_default().push((
                    HOST_B,
                    RefOp::Add(*canonical, fresh),
                    None,
                ));
                scheduled.entry(at).or_default().push((
                    HOST_A,
                    RefOp::Remove(*canonical, reference),
                    None,
                ));
                handoffs.push(canonical.content_id);
            }
            Kind::PartitionUpload => {
                let at = partition.0 + 1 + position % (partition_ticks / 2).max(1);
                scheduled.entry(at).or_default().push((
                    HOST_B,
                    RefOp::Add(*canonical, reference),
                    Some(size),
                ));
            }
        }
    }

    let end = partition.1 + grace + 3 * gc_every + 2;
    let mut plan_times = Vec::new();
    let mut step_total = Duration::ZERO;
    let mut convergence_rounds = 0;
    let mut converged_at = None;
    let mut repair_bytes = 0u64;

    for tick in 0..=end {
        // Local operations happen at their origin and queue for peers.
        if let Some(ops) = scheduled.remove(&tick) {
            for (origin, op, upload) in ops {
                if let (Some(size), RefOp::Add(canonical, _)) = (upload, op) {
                    hosts[origin].upload(canonical, size)?;
                }
                hosts[origin].apply(op)?;
                for to in HOSTS {
                    if to != origin {
                        queue.push(Message {
                            deliver_at: tick + 1,
                            from: origin,
                            to,
                            op,
                        });
                    }
                }
            }
        }
        // Deliver what is due and reachable; the rest waits for the
        // partition to heal.
        let mut waiting = Vec::with_capacity(queue.len());
        for message in std::mem::take(&mut queue) {
            if message.deliver_at <= tick && connected(message.from, message.to, tick, partition) {
                hosts[message.to].apply(message.op)?;
            } else {
                waiting.push(message);
            }
        }
        queue = waiting;

        // Reconnect repair: anti-entropy rounds until converged.
        if tick >= partition.1 && converged_at.is_none() {
            let (moved, blocked, _) = gc_repair(&mut hosts, fixture, link_bytes)?;
            repair_bytes += moved;
            convergence_rounds += 1;
            if blocked == 0 && queue.is_empty() {
                converged_at = Some(tick);
            }
        }

        for (index, host) in hosts.iter_mut().enumerate() {
            if tick > 0 && (tick + index as u64 * 7).is_multiple_of(gc_every) {
                let (planned, stepped) =
                    host.gc_pass(&fixture.canonical, &fixture.sizes, grace, tick);
                plan_times.push(planned);
                step_total += stepped;
            }
        }
    }

    // A final repair round settles anything the last collector step
    // changed; it must not need to move bytes once converged.
    let (_, blocked, _) = gc_repair(&mut hosts, fixture, link_bytes)?;

    let views_equal = hosts.windows(2).all(|pair| pair[0].view == pair[1].view);
    let referenced: BTreeSet<ContentId> = hosts[HOST_A]
        .view
        .iter()
        .filter(|(_, refs)| !refs.is_empty())
        .map(|(content, _)| *content)
        .collect();
    let mut lost = 0u64;
    let mut lost_stable = 0u64;
    let mut inventory_equal = blocked == 0 && converged_at.is_some();
    for content in &referenced {
        let canonical = fixture.canonical[content];
        let anywhere = hosts.iter().any(|host| host.copy(content).is_some());
        if !anywhere {
            lost += 1;
            if fixture.kind_of.get(content) != Some(&Kind::Handoff) {
                lost_stable += 1;
            }
        } else if !hosts.iter().all(|host| host.serves(&canonical)) {
            inventory_equal = false;
        }
    }
    let handoff_rescued = handoffs
        .iter()
        .filter(|content| {
            hosts
                .iter()
                .all(|host| host.serves(&fixture.canonical[*content]))
        })
        .count() as u64;
    let garbage_left = fixture
        .kinds
        .iter()
        .filter(|(_, kind)| *kind == Kind::Garbage)
        .map(|(canonical, _)| {
            hosts
                .iter()
                .filter(|host| host.copy(&canonical.content_id).is_some())
                .count() as u64
        })
        .sum();
    Ok(Outcome {
        lost,
        lost_stable,
        handoff_rescued,
        late_refused: hosts.iter().map(|host| host.late_refused).sum(),
        resurrected: hosts.iter().map(|host| host.resurrected).sum(),
        garbage_left,
        views_equal,
        inventory_equal,
        convergence_rounds,
        repair_bytes,
        plan_times,
        step_total,
        ticks: end + 1,
    })
}

/// One anti-entropy round: each host fetches every blob its graph view
/// references that it does not serve, from any host holding a
/// retrievable copy, resurrecting where its own authority fenced the
/// blob. Returns the bytes moved, the fetches the link budget deferred
/// to a later round, and the referenced blobs with no copy anywhere.
fn gc_repair(hosts: &mut [Host], fixture: &Fixture, link_bytes: u64) -> Result<(u64, u64, u64)> {
    let mut moved = 0u64;
    let mut blocked = 0u64;
    let mut unrecoverable = 0u64;
    for index in 0..hosts.len() {
        let wanted: Vec<(ContentId, Vec<ReferenceId>)> = hosts[index]
            .view
            .iter()
            .filter(|(_, refs)| !refs.is_empty())
            .map(|(content, refs)| (*content, refs.iter().copied().collect()))
            .collect();
        let mut budget_used = 0u64;
        for (content, refs) in wanted {
            let canonical = fixture.canonical[&content];
            if hosts[index].serves(&canonical) {
                continue;
            }
            let size = fixture.sizes[&content];
            let local = hosts[index].copy(&content).is_some();
            let remote = hosts
                .iter()
                .enumerate()
                .any(|(peer, host)| peer != index && host.copy(&content).is_some());
            if !local && !remote {
                unrecoverable += 1;
                continue;
            }
            if !local {
                if budget_used > 0 && budget_used + size > link_bytes {
                    blocked += 1;
                    continue;
                }
                budget_used += size;
                moved += size;
            }
            let host = &mut hosts[index];
            if host.authority.is_retrievable(&canonical) {
                host.upload(canonical, size)?;
            } else {
                let key = host
                    .authority
                    .begin_resurrection(&canonical)
                    .map_err(|error| {
                        anyhow::anyhow!("blob_gc_partition: begin resurrection: {error:?}")
                    })?;
                host.store.put(key, size);
                host.authority
                    .commit_resurrection(&canonical)
                    .map_err(|error| {
                        anyhow::anyhow!("blob_gc_partition: commit resurrection: {error:?}")
                    })?;
                host.held.insert(content, key);
                host.resurrected += 1;
                for reference in refs {
                    host.authority
                        .commit_reference(&canonical, reference)
                        .map_err(|error| {
                            anyhow::anyhow!("blob_gc_partition: re-commit reference: {error:?}")
                        })?;
                }
            }
        }
    }
    Ok((moved, blocked, unrecoverable))
}

fn gc_list(name: &str, default: &str) -> Vec<u64> {
    std::env::var(name)
        .unwrap_or_else(|_| default.to_owned())
        .split(',')
        .filter_map(|part| part.trim().parse().ok())
        .collect()
}

/// Run the workload at each grace setting and print one profile line
/// per setting.
pub(super) fn bench_blob_gc_partition(quick: bool) -> Result<()> {
    let require_all = match std::env::var("ID_BENCH_GC_REQUIRE_ALL").as_deref() {
        Ok("1") => true,
        Ok("0") | Err(std::env::VarError::NotPresent) => false,
        _ => anyhow::bail!("ID_BENCH_GC_REQUIRE_ALL must be 0 or 1"),
    };
    let (blobs, partition_ticks, gc_every, graces, link_mib) = if quick {
        let graces = if require_all {
            vec![100]
        } else {
            vec![50, 100]
        };
        (512, 200, 20, graces, 64)
    } else {
        (
            mw_env("ID_BENCH_GC_BLOBS", 10_240).max(20) as u64,
            mw_env("ID_BENCH_GC_PARTITION_TICKS", 500).max(20) as u64,
            mw_env("ID_BENCH_GC_EVERY", 50).max(1) as u64,
            gc_list(
                "ID_BENCH_GC_GRACE_PCTS",
                if require_all { "100" } else { "25,50,100,200" },
            ),
            mw_env("ID_BENCH_GC_LINK_MIB", 1024).max(1) as u64,
        )
    };
    ensure!(
        !graces.is_empty(),
        "blob_gc_partition: ID_BENCH_GC_GRACE_PCTS names no grace"
    );
    let fixture = gc_fixture(blobs);
    let total_bytes: u64 = fixture.sizes.values().sum();
    let handoffs = fixture
        .kinds
        .iter()
        .filter(|(_, kind)| *kind == Kind::Handoff)
        .count();
    ensure!(
        !require_all || handoffs > 0,
        "blob_gc_partition: strict mode requires hand-off content"
    );
    for grace_pct in graces {
        let grace = partition_ticks * grace_pct / 100;
        let start = Instant::now();
        let outcome = gc_run(&fixture, partition_ticks, gc_every, grace, link_mib * MIB)?;
        let sim_ms = start.elapsed().as_millis();
        println!(
            "profile blob_gc_partition blobs={} total_gib={:.2} handoffs={} partition_ticks={} gc_every={} grace_pct={} grace_ticks={} ticks={} lost={} handoff_rescued={} late_refused={} resurrected={} garbage_left={} views_equal={} inventory_equal={} convergence_rounds={} repair_gib={:.2} plan_passes={} plan_p50_ms={:.3} plan_p99_ms={:.3} step_total_ms={:.1} sim_ms={} safe={}",
            blobs,
            total_bytes as f64 / (1024.0 * MIB as f64),
            handoffs,
            partition_ticks,
            gc_every,
            grace_pct,
            grace,
            outcome.ticks,
            outcome.lost,
            outcome.handoff_rescued,
            outcome.late_refused,
            outcome.resurrected,
            outcome.garbage_left,
            outcome.views_equal,
            outcome.inventory_equal,
            outcome.convergence_rounds,
            outcome.repair_bytes as f64 / (1024.0 * MIB as f64),
            outcome.plan_times.len(),
            percentile(&outcome.plan_times, 0.50),
            percentile(&outcome.plan_times, 0.99),
            outcome.step_total.as_secs_f64() * 1_000.0,
            sim_ms,
            if outcome.lost == 0 { "yes" } else { "no" },
        );
        ensure!(
            !require_all || outcome.lost == 0,
            "blob_gc_partition: strict mode lost {} referenced blobs at grace {grace_pct}%",
            outcome.lost
        );
        ensure!(
            outcome.views_equal,
            "blob_gc_partition: graph views differ after reconnect at grace {grace_pct}%"
        );
        ensure!(
            outcome.inventory_equal,
            "blob_gc_partition: surviving blobs are not held by every host after reconnect at grace {grace_pct}% (raise ID_BENCH_GC_LINK_MIB if repair ran out of rounds)"
        );
        ensure!(
            outcome.lost_stable == 0,
            "blob_gc_partition: {} blobs that were never hand-offs lost their last copy at grace {grace_pct}%",
            outcome.lost_stable
        );
        ensure!(
            outcome.garbage_left == 0,
            "blob_gc_partition: {} garbage copies were never reclaimed at grace {grace_pct}%",
            outcome.garbage_left
        );
    }
    Ok(())
}
