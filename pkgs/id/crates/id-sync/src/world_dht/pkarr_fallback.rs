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
    let mut packet = Vec::with_capacity(32 + body.len());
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
        ensure!(body.len() + chunk.len() <= MAX_BYTES, "oversize Pkarr list");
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
}
