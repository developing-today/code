//! The `namespace_resolution` workload: cliff 5 of the six-cliff
//! programme (#18847, IDEA-0516; plan in
//! `book/research/research-scale-hosting.md`, "Cliff 5").
//!
//! "Enter the chess world" turns a human name into a world through
//! the discovery resolver (`id_sync::discovery_resolver`): `search`
//! the subscribed registry lists by name, then `arbitrate` the
//! layers' offers for the matched world — the freshest valid
//! announcement wins, and a layer that cannot be asked is recorded,
//! never fatal. This workload measures that lookup as the namespace
//! grows.
//!
//! Fixture: three subscribed registry layers, each listing every one
//! of N synthetic worlds (names `world-0000000` …, unique, fixed
//! width so a name matches only itself). Each world signs seq 1, 2
//! and 3; the registry at `index % 3` holds seq 3 and the other two
//! hold the lower ones, so every layer is the declared winner for a
//! third of the namespace. The fixture is built ahead of the timed
//! phase.
//!
//! Timed phase: for each sampled name, `search` then `arbitrate`,
//! in two modes — every layer up, and the first layer unreachable
//! (its offer replaced by `Offer::Failed`). Oracle: the resolved
//! world is the sampled one, and its seq is the declared winner's
//! under the stated precedence (3, or 2 when the seq-3 layer is the
//! one that is down). One `profile namespace_resolution` line per
//! size and mode records the end-to-end, search and arbitrate
//! percentiles and the oracle count.
//!
//! Browse and attributed search: after the lookups, each size also
//! times a browse (`search` with an empty query, which returns every
//! live world once) and an attributed search
//! (`registry_query::attributed_search` for one sampled name, which
//! states every layer's standing on the row). Oracles: the browse
//! returns exactly N distinct worlds in name order, and every
//! attributed row is the sampled world at seq 3 with all three layers
//! listing it. One `profile namespace_browse` line per size records
//! both. The served view (`registry_view::query`, behind the registry
//! endpoint) is timed the same way, as a browse and as a one-name
//! search, on a `profile namespace_view` line; its oracle is every
//! world once at seq 3 with no lookalikes (every name is unique).
//!
//! Sizes: `ID_BENCH_NS_ENTRIES` (comma-separated namespace sizes,
//! default `1000,10000,100000`), `ID_BENCH_NS_QUERIES` (lookups per
//! size and mode, default 200), `ID_BENCH_NS_BROWSES` (browses per
//! size, default 5) and `ID_BENCH_NS_ATTRIBUTED` (attributed searches
//! per size, default 20). `--quick` runs 300 entries, 30 lookups, 2
//! browses and 5 attributed searches.

use super::*;

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{Layer, Offer, arbitrate, registry_offer, search};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_query::{Standing, attributed_search};
use id_sync::registry_view::{self, RegistryFilter};

/// The fixture's logical clock, in Unix seconds.
const NS_NOW: u64 = 1_763_500_000;
/// The number of subscribed registry layers.
const NS_LAYERS: usize = 3;

/// A deterministic 32-byte seed for synthetic key `index` in `domain`
/// (splitmix64, so keys are stable across runs without a hash crate).
fn ns_key(domain: u64, index: u64) -> SigningKey {
    let mut state = domain
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(index);
    let mut seed = [0u8; 32];
    for chunk in seed.chunks_mut(8) {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        chunk.copy_from_slice(&z.to_le_bytes());
    }
    SigningKey::from_bytes(&seed)
}

fn ns_name(index: u64) -> String {
    format!("world-{index:07}")
}

fn ns_announcement(key: &SigningKey, index: u64, seq: u64) -> Result<SignedAnnouncement> {
    SignedAnnouncement::sign(
        key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: ns_name(index),
            description: "a synthetic world".to_owned(),
            subject: Subject::Endpoint {
                node_id: [8; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Listed,
            issued_at: NS_NOW - 60,
            expires_at: NS_NOW + 3_600,
            seq,
            facts_hash: None,
        },
    )
}

/// The layer that holds world `index`'s seq-3 announcement.
fn ns_winner_layer(index: u64) -> usize {
    (index % NS_LAYERS as u64) as usize
}

/// Three published registry lists over `entries` worlds, and the
/// world ids by index.
fn ns_fixture(entries: u64) -> Result<(Vec<SignedRegistryList>, Vec<[u8; 32]>)> {
    let mut registries: Vec<Registry> = (0..NS_LAYERS)
        .map(|layer| Registry::new(ns_key(2, layer as u64), "bench namespace layer"))
        .collect::<Result<_>>()?;
    let mut world_ids = Vec::with_capacity(entries as usize);
    for index in 0..entries {
        let key = ns_key(1, index);
        world_ids.push(key.verifying_key().to_bytes());
        let winner = ns_winner_layer(index);
        let mut lower = 1;
        for (layer, registry) in registries.iter_mut().enumerate() {
            let seq = if layer == winner {
                3
            } else {
                let seq = lower;
                lower += 1;
                seq
            };
            registry.include(ns_announcement(&key, index, seq)?, NS_NOW - 30)?;
        }
    }
    let lists = registries
        .iter_mut()
        .map(|registry| registry.publish(NS_NOW - 10))
        .collect::<Result<_>>()?;
    Ok((lists, world_ids))
}

/// The seq the precedence rule must choose for world `index`: the
/// highest seq among the layers that can be asked.
fn ns_expected_seq(index: u64, first_down: bool) -> u64 {
    if first_down && ns_winner_layer(index) == 0 {
        2
    } else {
        3
    }
}

fn ns_sizes(quick: bool) -> Vec<u64> {
    if quick {
        return vec![300];
    }
    let raw =
        std::env::var("ID_BENCH_NS_ENTRIES").unwrap_or_else(|_| "1000,10000,100000".to_owned());
    raw.split(',')
        .filter_map(|size| size.trim().parse::<u64>().ok())
        .filter(|size| *size >= NS_LAYERS as u64)
        .collect()
}

pub fn bench_namespace_resolution(quick: bool) -> Result<()> {
    let queries = if quick {
        30
    } else {
        mw_env("ID_BENCH_NS_QUERIES", 200).max(1)
    } as u64;
    let sizes = ns_sizes(quick);
    ensure!(
        !sizes.is_empty(),
        "namespace_resolution: ID_BENCH_NS_ENTRIES names no size of at least {NS_LAYERS}"
    );
    for entries in sizes {
        let fixture_start = Instant::now();
        let (lists, world_ids) = ns_fixture(entries)?;
        let fixture_ms = fixture_start.elapsed().as_millis();
        for first_down in [false, true] {
            let mut total = Vec::with_capacity(queries as usize);
            let mut search_times = Vec::with_capacity(queries as usize);
            let mut arbitrate_times = Vec::with_capacity(queries as usize);
            let mut oracle_ok = 0u64;
            for query in 0..queries {
                let index = (query * entries / queries).min(entries - 1);
                let name = ns_name(index);
                let start = Instant::now();
                let found = search(&lists, &name, NS_NOW);
                let searched = start.elapsed();
                ensure!(
                    found.len() == 1,
                    "namespace_resolution: '{name}' matched {} worlds at {entries} entries",
                    found.len()
                );
                let world_id = found[0].announcement.announcement.world_id;
                let arbitrate_start = Instant::now();
                let offers: Vec<(Layer, Offer)> = lists
                    .iter()
                    .enumerate()
                    .map(|(layer, list)| {
                        let offer = if first_down && layer == 0 {
                            Offer::Failed("bench: first layer unreachable".to_owned())
                        } else {
                            registry_offer(list, &world_id)
                        };
                        (Layer::Registry(list.list.registry_key), offer)
                    })
                    .collect();
                let resolution = arbitrate(&world_id, offers, NS_NOW)?;
                arbitrate_times.push(arbitrate_start.elapsed());
                total.push(start.elapsed());
                search_times.push(searched);
                let resolved = &resolution.announcement.announcement;
                if resolved.world_id == world_ids[index as usize]
                    && resolved.seq == ns_expected_seq(index, first_down)
                {
                    oracle_ok += 1;
                }
            }
            println!(
                "profile namespace_resolution entries={} layers={} mode={} queries={} fixture_ms={} p50_ms={:.3} p90_ms={:.3} p99_ms={:.3} search_p50_ms={:.3} search_p99_ms={:.3} arbitrate_p50_ms={:.3} arbitrate_p99_ms={:.3} oracle_ok={} requested={} attained={}",
                entries,
                NS_LAYERS,
                if first_down {
                    "first_layer_down"
                } else {
                    "all_up"
                },
                queries,
                fixture_ms,
                percentile(&total, 0.50),
                percentile(&total, 0.90),
                percentile(&total, 0.99),
                percentile(&search_times, 0.50),
                percentile(&search_times, 0.99),
                percentile(&arbitrate_times, 0.50),
                percentile(&arbitrate_times, 0.99),
                oracle_ok,
                queries,
                total.len(),
            );
            ensure!(
                oracle_ok == queries,
                "namespace_resolution: {} of {queries} lookups resolved to the declared winner at {entries} entries",
                oracle_ok
            );
        }
        bench_browse(&lists, entries, quick)?;
    }
    Ok(())
}

/// Times a browse and an attributed search over the fixture, with
/// their oracles, and prints one `profile namespace_browse` line.
fn bench_browse(lists: &[SignedRegistryList], entries: u64, quick: bool) -> Result<()> {
    let (browses, attributed) = if quick {
        (2, 5)
    } else {
        (
            mw_env("ID_BENCH_NS_BROWSES", 5).max(1) as u64,
            mw_env("ID_BENCH_NS_ATTRIBUTED", 20).max(1) as u64,
        )
    };
    let mut browse_times = Vec::with_capacity(browses as usize);
    let mut oracle_ok = 0u64;
    for _ in 0..browses {
        let start = Instant::now();
        let found = search(lists, "", NS_NOW);
        browse_times.push(start.elapsed());
        let ordered = found.windows(2).all(|pair| {
            pair[0].announcement.announcement.name < pair[1].announcement.announcement.name
        });
        if found.len() as u64 == entries
            && ordered
            && found
                .iter()
                .all(|entry| entry.announcement.announcement.seq == 3)
        {
            oracle_ok += 1;
        }
    }
    let mut attributed_times = Vec::with_capacity(attributed as usize);
    for query in 0..attributed {
        let index = (query * entries / attributed).min(entries - 1);
        let name = ns_name(index);
        let start = Instant::now();
        let rows = attributed_search(lists, &name, None, NS_NOW);
        attributed_times.push(start.elapsed());
        let row_ok = rows.len() == 1
            && rows[0].shown.announcement.announcement.name == name
            && rows[0].shown.announcement.announcement.seq == 3
            && rows[0].attribution.len() == NS_LAYERS
            && rows[0]
                .attribution
                .iter()
                .all(|(_, standing)| matches!(standing, Standing::Listed { .. }));
        if row_ok {
            oracle_ok += 1;
        }
    }
    // The served view (`registry_view::query`, behind the registry
    // endpoint and `id registry browse`): a browse, and a search for
    // one name. Every world has a unique name, so no row has a
    // lookalike.
    let mut view_browse_times = Vec::with_capacity(browses as usize);
    for _ in 0..browses {
        let start = Instant::now();
        let view = registry_view::query(lists, &RegistryFilter::default(), NS_NOW);
        view_browse_times.push(start.elapsed());
        if view.rows.len() as u64 == entries
            && view.refused.is_empty()
            && view
                .rows
                .iter()
                .all(|row| row.lookalikes.is_empty() && row.seq == 3)
        {
            oracle_ok += 1;
        }
    }
    let mut view_search_times = Vec::with_capacity(attributed as usize);
    for query in 0..attributed {
        let index = (query * entries / attributed).min(entries - 1);
        let name = ns_name(index);
        let filter = RegistryFilter {
            q: name.clone(),
            ..RegistryFilter::default()
        };
        let start = Instant::now();
        let view = registry_view::query(lists, &filter, NS_NOW);
        view_search_times.push(start.elapsed());
        if view.rows.len() == 1 && view.rows[0].name == name && view.rows[0].lookalikes.is_empty() {
            oracle_ok += 1;
        }
    }
    println!(
        "profile namespace_view entries={} layers={} browses={} view_browse_p50_ms={:.3} view_browse_max_ms={:.3} searches={} view_search_p50_ms={:.3} view_search_p99_ms={:.3}",
        entries,
        NS_LAYERS,
        browses,
        percentile(&view_browse_times, 0.50),
        percentile(&view_browse_times, 1.0),
        attributed,
        percentile(&view_search_times, 0.50),
        percentile(&view_search_times, 0.99),
    );
    let wanted = 2 * (browses + attributed);
    println!(
        "profile namespace_browse entries={} layers={} browses={} browse_p50_ms={:.3} browse_max_ms={:.3} attributed={} attributed_p50_ms={:.3} attributed_p99_ms={:.3} oracle_ok={} requested={}",
        entries,
        NS_LAYERS,
        browses,
        percentile(&browse_times, 0.50),
        percentile(&browse_times, 1.0),
        attributed,
        percentile(&attributed_times, 0.50),
        percentile(&attributed_times, 0.99),
        oracle_ok,
        wanted,
    );
    ensure!(
        oracle_ok == wanted,
        "namespace_resolution: {oracle_ok} of {wanted} browse and attributed checks held at {entries} entries"
    );
    Ok(())
}
