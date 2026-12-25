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

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(48))]

            /// Signed ServerList packets verify iff `now` lies within
            /// `[issued - CLOCK_SKEW, issued + MAX_AGE]`, and fail on wrong pin
            /// or single-bit body tamper.
            #[test]
            fn prop_verified_time_window_pin_and_tamper(
                seed in any::<[u8; 32]>(),
                other_seed in any::<[u8; 32]>(),
                issued in (CLOCK_SKEW + 10)..2_000_000_000u64,
                in_past_offset in 0u64..=MAX_AGE,
                in_future_skew in 0u64..=CLOCK_SKEW,
                flip_idx in 0usize..1024,
                flip_bit in 0u8..8,
            ) {
                let signing = n0_mainline::SigningKey::from_bytes(&seed);
                let key = signing.verifying_key().to_bytes();
                let other_key = n0_mainline::SigningKey::from_bytes(&other_seed)
                    .verifying_key()
                    .to_bytes();
                prop_assume!(key != other_key);

                let list = ServerList::new(vec!["203.0.113.12:6882".parse().unwrap()]).unwrap();
                let seq = i64::try_from(issued.saturating_mul(1_000_000)).unwrap();
                let item = list.sign(&signing, seq).unwrap();
                let bytes = encode_signed_packet(&item).unwrap();
                let body = &bytes[32..];

                // Within [issued - CLOCK_SKEW, issued + MAX_AGE] -> Ok.
                prop_assert_eq!(verified(body, &key, issued + in_past_offset).unwrap(), item);
                prop_assert_eq!(verified(body, &key, issued - in_future_skew).unwrap(), item);

                // Strictly outside the window -> Err.
                prop_assert!(verified(body, &key, issued + MAX_AGE + 1).is_err());
                prop_assert!(verified(body, &key, issued - CLOCK_SKEW - 1).is_err());

                // Wrong pinned key -> Err.
                prop_assert!(verified(body, &other_key, issued).is_err());

                // Single-bit tamper -> Err.
                let mut tampered = body.to_vec();
                let idx = flip_idx % tampered.len();
                tampered[idx] ^= 1u8 << flip_bit;
                prop_assert!(verified(&tampered, &key, issued).is_err());
            }

            /// Payloads shorter than 73 bytes or longer than MAX_BYTES are always
            /// rejected cleanly without panicking.
            #[test]
            fn prop_verified_size_bounds_and_garbage(
                seed in any::<[u8; 32]>(),
                short_body in prop::collection::vec(any::<u8>(), 0..73),
                extra_len in 1usize..64,
                now in any::<u64>(),
            ) {
                let key = n0_mainline::SigningKey::from_bytes(&seed)
                    .verifying_key()
                    .to_bytes();
                prop_assert!(verified(&short_body, &key, now).is_err());
                let oversize = vec![0u8; MAX_BYTES + extra_len];
                prop_assert!(verified(&oversize, &key, now).is_err());
            }

            /// Negative signed sequence numbers fail cleanly on u64 conversion.
            #[test]
            fn prop_verified_rejects_negative_sequence(
                seed in any::<[u8; 32]>(),
                neg_seq in i64::MIN..0i64,
                now in any::<u64>(),
            ) {
                let signing = n0_mainline::SigningKey::from_bytes(&seed);
                let key = signing.verifying_key().to_bytes();
                let list = ServerList::new(vec!["203.0.113.12:6882".parse().unwrap()]).unwrap();
                if let Ok(item) = list.sign(&signing, neg_seq) {
                    let bytes = encode_signed_packet(&item).unwrap();
                    prop_assert!(verified(&bytes[32..], &key, now).is_err());
                }
            }
        }
    }
}
