//! HTTPS recovery for the public n0 list only. The relay supplies bytes,
//! never authority. The pinned key and signed packet parser come from Iroh.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};
use iroh_mainline_endpoint_discovery::{
    AddrIndex, DEFAULT_INDEX_LIST_KEY, ServerList, decode_signed_packet, pkarr_name,
};
use n0_mainline::{Dht, MutableItem};

const MAX_BYTES: usize = 64 + 8 + 1000;
const MAX_AGE: u64 = 180 * 86400;
const CLOCK_SKEW: u64 = 300;

fn verified(body: &[u8], key: &[u8; 32], now: u64) -> Result<MutableItem> {
    ensure!(
        (73..=MAX_BYTES).contains(&body.len()),
        "invalid Pkarr payload size"
    );
    let mut packet = Vec::with_capacity(32usize.saturating_add(body.len()));
    packet.extend_from_slice(key);
    packet.extend_from_slice(body);
    let item = decode_signed_packet(&packet).context("invalid Pkarr signature")?;
    let issued = u64::try_from(item.seq())? / 1_000_000;
    ensure!(
        issued <= now.saturating_add(CLOCK_SKEW) && now.saturating_sub(issued) <= MAX_AGE,
        "Pkarr list sequence outside the accepted time window"
    );
    let list = ServerList::decode(item.value(), key).context("invalid signed server list")?;
    ensure!(
        !list.addresses().is_empty(),
        "the signed server list is empty"
    );
    Ok(item)
}

async fn fetch() -> Result<MutableItem> {
    let key = DEFAULT_INDEX_LIST_KEY;
    let url = format!("https://pkarr.pubky.org/{}", pkarr_name(&key));
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()?;
    let mut response = client.get(url).send().await?;
    ensure!(
        response.status() == reqwest::StatusCode::OK,
        "Pkarr HTTP {}",
        response.status()
    );
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            body.len()
                .checked_add(chunk.len())
                .is_some_and(|total| total <= MAX_BYTES),
            "oversize Pkarr list"
        );
        body.extend_from_slice(&chunk);
    }
    verified(
        &body,
        &key,
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
    )
}

pub(super) async fn discover(node: Dht) -> Result<AddrIndex> {
    // Never race the native lookup with a public HTTP request. A successful
    // native lookup, including an authoritative withdrawal, wins outright.
    if let Ok(Ok(index)) =
        tokio::time::timeout(Duration::from_secs(15), AddrIndex::discover(node.clone())).await
    {
        return Ok(index);
    }
    let item = fetch()
        .await
        .context("recovering the signed n0 index list")?;
    AddrIndex::builder(node)
        .n0_defaults()
        .fallback_list(item)
        .build()
        .await
        .map_err(|error| anyhow::anyhow!("address index with signed fallback: {error}"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use iroh_mainline_endpoint_discovery::encode_signed_packet;

    #[test]
    fn test_public_directory_pinned_index() {
        // Oracle: the original pinned packet at its signed sequence is valid.
        // A changed signature, wrong pin, stale or future sequence must fail.
        let signing = n0_mainline::SigningKey::from_bytes(&[7; 32]);
        let key = signing.verifying_key().to_bytes();
        let list = ServerList::new(vec!["203.0.113.12:6882".parse().unwrap()]).unwrap();
        let now = 1_800_000_000u64;
        let item = list
            .sign(&signing, i64::try_from(now * 1_000_000).unwrap())
            .unwrap();
        let bytes = encode_signed_packet(&item).unwrap();
        let mut body = bytes[32..].to_vec();
        assert_eq!(verified(&body, &key, now).unwrap(), item);
        assert!(verified(&body, &DEFAULT_INDEX_LIST_KEY, now).is_err());
        assert!(verified(&body, &key, now + MAX_AGE + 1).is_err());
        assert!(verified(&body, &key, now - CLOCK_SKEW - 1).is_err());
        body[3] ^= 1;
        assert!(verified(&body, &key, now).is_err());
        assert!(verified(&vec![0; MAX_BYTES + 1], &key, now).is_err());
    }

    mod proptests {
        use super::*;
        use proptest::prelude::*;
        use std::net::{Ipv4Addr, SocketAddrV4};

        #[test]
        fn server_list_rejects_multicast() {
            let addr = SocketAddrV4::new(Ipv4Addr::new(232, 183, 216, 175), 56956);
            assert!(ServerList::new(vec![addr]).is_err());
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(32))]

            #[test]
            fn verified_accepts_signed_packet_within_window_and_rejects_violations(
                key_seed in any::<[u8; 32]>(),
                wrong_seed in any::<[u8; 32]>(),
                ip in any::<[u8; 4]>()
                    .prop_map(Ipv4Addr::from)
                    .prop_filter("valid server list IPv4 address", |ip| {
                        !ip.is_unspecified() && !ip.is_multicast() && !ip.is_broadcast()
                    }),
                port in 1u16..=u16::MAX,
                now in 1_000_000_000u64..=4_000_000_000u64,
                stale_extra in 1u64..=86_400u64,
                future_extra in 1u64..=86_400u64,
                flip_pos in any::<usize>(),
                flip_mask in 1u8..=u8::MAX,
            ) {
                let signing = n0_mainline::SigningKey::from_bytes(&key_seed);
                let key = signing.verifying_key().to_bytes();
                let addr = SocketAddrV4::new(ip, port);
                let Ok(list) = ServerList::new(vec![addr]) else {
                    prop_assert!(false, "single-address ServerList must construct");
                    return Ok(());
                };
                let Ok(seq) = i64::try_from(now.saturating_mul(1_000_000)) else {
                    prop_assert!(false, "now * 1_000_000 must fit i64");
                    return Ok(());
                };
                let Ok(item) = list.sign(&signing, seq) else {
                    prop_assert!(false, "ServerList::sign must succeed");
                    return Ok(());
                };
                let Some(bytes) = encode_signed_packet(&item) else {
                    prop_assert!(false, "encode_signed_packet must succeed");
                    return Ok(());
                };
                let Some(body_slice) = bytes.get(32..) else {
                    prop_assert!(false, "encoded packet must include 32-byte key prefix");
                    return Ok(());
                };
                let body = body_slice.to_vec();

                prop_assert_eq!(verified(&body, &key, now).ok(), Some(item));

                let wrong_key = n0_mainline::SigningKey::from_bytes(&wrong_seed)
                    .verifying_key()
                    .to_bytes();
                if wrong_key != key {
                    prop_assert!(verified(&body, &wrong_key, now).is_err());
                }

                prop_assert!(verified(&body, &key, now.saturating_add(MAX_AGE).saturating_add(stale_extra)).is_err());
                prop_assert!(verified(&body, &key, now.saturating_sub(CLOCK_SKEW).saturating_sub(future_extra)).is_err());

                let mut tampered = body.clone();
                let idx = flip_pos % tampered.len();
                tampered[idx] ^= flip_mask;
                prop_assert!(verified(&tampered, &key, now).is_err());
            }

            #[test]
            fn verified_rejects_out_of_range_body_lengths(
                short_len in 0usize..73,
                extra_len in 1usize..=64,
                key in any::<[u8; 32]>(),
                now in 1_000_000_000u64..=4_000_000_000u64,
            ) {
                let short_body = vec![0u8; short_len];
                prop_assert!(verified(&short_body, &key, now).is_err());
                let long_body = vec![0u8; MAX_BYTES.saturating_add(extra_len)];
                prop_assert!(verified(&long_body, &key, now).is_err());
            }
        }
    }
}
