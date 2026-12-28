//! Offline-replay verification threat-model tests for `id_sync::announcement_relay`.
//!
//! Covers relay URL validation, contested 409 stale-publish detection,
//! highest-`seq` selection across divergent relays, tampered/wrong-key/expired
//! payload rejection during offline replay, and fail-closed empty/all-bad relay
//! behavior.
//!
//! Refs #10706, Refs #18843, Refs #4406.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::future::Future;

use anyhow::{Result, bail};
use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{PkarrItem, Publisher, z32_encode};
use id_sync::announcement_relay::{DEVELOPING_TODAY_RELAY, RelaySinks, SinkOutcome};
use id_sync::bridge_http::{BridgeHttp, HttpRequest, HttpResponse};

const NOW_US: u64 = 1_763_500_000_000_000;
const NOW: u64 = 1_763_500_000;

#[derive(Default)]
struct ScriptedRelay {
    stored: HashMap<String, (u64, Vec<u8>)>,
    raw_get: HashMap<String, HttpResponse>,
    down: Vec<String>,
}

impl BridgeHttp for ScriptedRelay {
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        let base = request
            .url
            .rsplit_once('/')
            .map_or(request.url.as_str(), |(b, _)| b)
            .to_owned();
        if self.down.contains(&base) {
            bail!("simulated transport error");
        }
        match request.method.as_str() {
            "PUT" => {
                let item = PkarrItem::from_relay_payload(&request.body)?;
                if let Some((stored_ts, _)) = self.stored.get(&request.url)
                    && *stored_ts >= item.timestamp_us
                {
                    return Ok(HttpResponse {
                        status: 409,
                        headers: Vec::new(),
                        body: b"stale timestamp".to_vec(),
                    });
                }
                self.stored
                    .insert(request.url, (item.timestamp_us, request.body));
                Ok(HttpResponse {
                    status: 204,
                    headers: Vec::new(),
                    body: Vec::new(),
                })
            }
            "GET" => {
                if let Some(resp) = self.raw_get.get(&request.url) {
                    return Ok(resp.clone());
                }
                Ok(match self.stored.get(&request.url) {
                    Some((_, body)) => HttpResponse {
                        status: 200,
                        headers: Vec::new(),
                        body: body.clone(),
                    },
                    None => HttpResponse {
                        status: 404,
                        headers: Vec::new(),
                        body: b"not found".to_vec(),
                    },
                })
            }
            other => bail!("unexpected HTTP method {other}"),
        }
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("single-thread tokio runtime")
        .block_on(future)
}

fn make_world(seed: u8, name: &str) -> (SigningKey, Announcement) {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: format!("{name} description"),
        subject: Subject::Endpoint {
            node_id: SigningKey::from_bytes(&[seed.wrapping_add(1); 32])
                .verifying_key()
                .to_bytes(),
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["relay".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    };
    (key, ann)
}

#[test]
fn relay_sinks_rejects_non_http_queries_fragments_whitespace_and_duplicates() {
    assert!(RelaySinks::new(["ftp://relay.example.net"]).is_err());
    assert!(RelaySinks::new(["https://relay.example.net#frag"]).is_err());
    assert!(RelaySinks::new(["https://relay.example.net/path with space"]).is_err());
    assert!(RelaySinks::new(["https:///no-host"]).is_err());
    assert!(
        RelaySinks::new([
            DEVELOPING_TODAY_RELAY,
            &format!("{DEVELOPING_TODAY_RELAY}///")
        ])
        .is_err()
    );

    let normalized =
        RelaySinks::new([format!("{DEVELOPING_TODAY_RELAY}///")]).expect("valid relay");
    assert_eq!(normalized.bases(), [DEVELOPING_TODAY_RELAY]);
}

#[test]
fn stale_replay_publish_reports_contested_409_and_does_not_overwrite_newer_record() {
    let (key, fields) = make_world(11, "harbor");
    let world_key = key.verifying_key().to_bytes();
    let mut publisher = Publisher::new(key, 3_600).expect("publisher");

    let old_item = publisher.publish(&fields, NOW_US).expect("old item");
    let new_item = publisher
        .publish(&fields, NOW_US + 5_000_000)
        .expect("new item");

    let sinks = RelaySinks::new(["https://a.example", "https://b.example"]).expect("sinks");
    let mut relay = ScriptedRelay::default();

    // Publish newer record to both relays first.
    let first = block_on(sinks.publish(&mut relay, &world_key, &new_item));
    assert!(first.succeeded());
    assert!(!first.contested());

    // Replaying the older record yields 409 Stale on both relays (contested, not succeeded).
    let replay = block_on(sinks.publish(&mut relay, &world_key, &old_item));
    assert!(!replay.succeeded());
    assert!(replay.contested());
    assert_eq!(replay.outcomes[0].1, SinkOutcome::Stale);
    assert_eq!(replay.outcomes[1].1, SinkOutcome::Stale);

    // Subsequent fetch still returns the newer seq.
    let fetched = block_on(sinks.fetch(&mut relay, &world_key, NOW + 10)).expect("fetch");
    assert_eq!(fetched.announcement.seq, new_item.timestamp_us);
}

#[test]
fn divergent_relays_pick_highest_seq_and_skip_tampered_or_wrong_key_payloads() {
    let (key, fields) = make_world(22, "beacon");
    let world_key = key.verifying_key().to_bytes();
    let mut publisher = Publisher::new(key, 3_600).expect("publisher");

    let older = publisher.publish(&fields, NOW_US).expect("older");
    let newer = publisher
        .publish(&fields, NOW_US + 2_000_000)
        .expect("newer");

    // Different world's valid payload to test cross-key substitution.
    let (other_key, other_fields) = make_world(99, "impostor");
    let mut other_pub = Publisher::new(other_key, 3_600).expect("other pub");
    let other_item = other_pub
        .publish(&other_fields, NOW_US + 9_000_000)
        .expect("other item");

    let z32 = z32_encode(&world_key);
    let url_a = format!("https://a.example/{z32}");
    let url_b = format!("https://b.example/{z32}");
    let url_c = format!("https://c.example/{z32}");
    let url_d = format!("https://d.example/{z32}");

    let mut tampered_bytes = newer.to_relay_payload();
    if let Some(last) = tampered_bytes.last_mut() {
        *last ^= 0xFF;
    }

    let mut relay = ScriptedRelay::default();
    // Relay A serves tampered bytes; Relay B serves wrong-key higher timestamp;
    // Relay C serves older valid; Relay D serves newer valid.
    relay.raw_get.insert(
        url_a,
        HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: tampered_bytes,
        },
    );
    relay.raw_get.insert(
        url_b,
        HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: other_item.to_relay_payload(),
        },
    );
    relay
        .stored
        .insert(url_c, (older.timestamp_us, older.to_relay_payload()));
    relay
        .stored
        .insert(url_d, (newer.timestamp_us, newer.to_relay_payload()));

    let sinks = RelaySinks::new([
        "https://a.example",
        "https://b.example",
        "https://c.example",
        "https://d.example",
    ])
    .expect("sinks");

    let winning = block_on(sinks.fetch(&mut relay, &world_key, NOW + 10))
        .expect("valid higher-seq relay must win despite tampered and wrong-key siblings");
    assert_eq!(winning.announcement.world_id, world_key);
    assert_eq!(winning.announcement.seq, newer.timestamp_us);
}

#[test]
fn fetch_fails_closed_when_empty_or_only_expired_or_unreachable_relays_exist() {
    let (key, fields) = make_world(33, "ephemeral");
    let world_key = key.verifying_key().to_bytes();
    let mut publisher = Publisher::new(key, 60).expect("publisher");
    let item = publisher.publish(&fields, NOW_US).expect("item");

    let mut relay = ScriptedRelay::default();
    let empty_sinks = RelaySinks::new(Vec::<String>::new()).expect("empty sinks");
    let empty_err = block_on(empty_sinks.fetch(&mut relay, &world_key, NOW))
        .expect_err("empty relay list must fail closed");
    assert!(empty_err.to_string().contains("no pkarr relay"));

    let sinks = RelaySinks::new(["https://a.example", "https://b.example"]).expect("sinks");
    relay.down.push("https://b.example".to_owned());
    let pub_rep = block_on(sinks.publish(&mut relay, &world_key, &item));
    assert!(pub_rep.succeeded());

    // After lifetime (60s) has elapsed, replay from relay A is rejected as expired and relay B is down.
    let expired_err = block_on(sinks.fetch(&mut relay, &world_key, NOW + 3_600))
        .expect_err("expired announcement plus unreachable sibling must fail closed");
    assert!(
        expired_err
            .to_string()
            .contains("no pkarr relay served a valid announcement")
    );
}
