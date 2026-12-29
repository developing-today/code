//! Signed per-owner path bindings stored as ordinary graph assertions.
//!
//! Replicas union immutable descriptors. The greatest verified generation
//! wins, retaining distinct equal-generation writes until the owner resolves
//! the conflict. A signature authenticates the answer, never grants access
//! to the target, and never changes which owner the reader trusts.

use std::collections::BTreeMap;

use anyhow::{Result, anyhow, ensure};
use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{canonical, digest, property, text, validate};
use crate::hex::hex_encode;
use crate::json_unique::from_slice_without_duplicate_keys;

const DOMAIN: &[u8] = b"id/portable-graph/name/v1\0";
const MAX_SAFE: u64 = (1_u64 << 53) - 1;

/// A verified name assertion. Keep the ID to distinguish concurrent writes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Binding {
    /// Content ID of the entire property descriptor, including the signature.
    pub id: String,
    /// Lowercase hexadecimal Iroh public key.
    pub owner: String,
    /// Exact, case-sensitive name in this owner's namespace.
    pub path: String,
    /// Portable graph descriptor identified by this answer.
    pub target: String,
    /// Owner-selected positive revision number for this path.
    pub generation: u64,
    /// Signer's Unix time in seconds. Never used as a tiebreaker.
    pub issued: i64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Claim {
    owner: String,
    path: String,
    target: String,
    generation: u64,
    issued: i64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Signed {
    claim: Claim,
    signature: String,
}

fn bytes<const N: usize>(hex: &str) -> Result<[u8; N]> {
    ensure!(
        hex.len() == N * 2 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
        "expected fixed-length lowercase hex"
    );
    let mut out = [0; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16)?;
    }
    Ok(out)
}

/// Owner-specific SQL scan prefix. The full owner is checked after lookup.
pub fn prefix(owner: &str) -> Result<String> {
    bytes::<32>(owner)?;
    Ok(format!("id.name.v1.{}.", &owner[..32]))
}

/// Derive the graph property index key. Paths are text, never URL-decoded
/// or interpreted as filesystem locations.
pub fn key(owner: &str, path: &str) -> Result<String> {
    let public = bytes::<32>(owner)?;
    ensure!(
        (1..=1024).contains(&path.len())
            && !path.chars().any(|c| c == '\\'
                || c.is_control()
                || crate::is_format_char(c)
                || matches!(c, '\u{2028}' | '\u{2029}'))
            && path.split('/').all(|part| {
                (1..=256).contains(&part.len())
                    && part.trim() == part
                    && !matches!(part, "." | "..")
            }),
        "invalid namespace path"
    );
    let mut hash = blake3::Hasher::new();
    hash.update(b"id/portable-graph/name-key/v1\0");
    hash.update(&public);
    hash.update(path.as_bytes());
    Ok(format!("{}{}", prefix(owner)?, hash.finalize().to_hex()))
}

impl Claim {
    fn check(&self) -> Result<String> {
        digest(&self.target)?;
        ensure!(
            (1..=MAX_SAFE).contains(&self.generation),
            "invalid name generation"
        );
        ensure!(
            self.issued >= 0 && self.issued.unsigned_abs() <= MAX_SAFE,
            "invalid issue time"
        );
        key(&self.owner, &self.path)
    }

    fn message(&self) -> Result<Vec<u8>> {
        let mut message = DOMAIN.to_vec();
        message.extend(canonical(&serde_json::to_value(self)?)?);
        Ok(message)
    }
}

impl Signed {
    fn encode(&self) -> Result<String> {
        Ok(String::from_utf8(canonical(&serde_json::to_value(self)?)?)?)
    }
}

/// Sign a path binding and construct its portable property descriptor.
pub fn issue(
    key: &SigningKey,
    path: &str,
    target: &str,
    generation: u64,
    issued: i64,
) -> Result<Value> {
    let claim = Claim {
        owner: hex_encode(&key.verifying_key().to_bytes()),
        path: path.to_owned(),
        target: target.to_owned(),
        generation,
        issued,
    };
    let index = claim.check()?;
    let signature = hex_encode(&key.sign(&claim.message()?).to_bytes());
    let value = Signed { claim, signature }.encode()?;
    property(target, &index, &Value::String(value))
}

/// Verify canonical encoding, the owner's signature, and the outer property
/// fields. The caller still checks target visibility and owner policy.
pub fn verify(obj: &Value) -> Result<Binding> {
    ensure!(obj["kind"] == "property", "expected name assertion");
    let id = validate(obj)?;
    let raw = text(obj, "value")?;
    let signed: Signed = from_slice_without_duplicate_keys(raw.as_bytes())?;
    ensure!(signed.encode()? == raw, "noncanonical name assertion");
    let claim = signed.claim;
    ensure!(
        claim.check()? == text(obj, "key")? && claim.target == text(obj, "subject")?,
        "name assertion does not match property"
    );
    let public = VerifyingKey::from_bytes(&bytes::<32>(&claim.owner)?)
        .map_err(|_error| anyhow!("invalid namespace owner public key"))?;
    let signature = Signature::from_bytes(&bytes::<64>(&signed.signature)?);
    public
        .verify_strict(&claim.message()?, &signature)
        .map_err(|_error| anyhow!("invalid namespace signature"))?;
    Ok(Binding {
        id,
        owner: claim.owner,
        path: claim.path,
        target: claim.target,
        generation: claim.generation,
        issued: claim.issued,
    })
}

/// Fold candidate assertions for exactly one owner and path.
///
/// Unrelated,
/// malformed or forged assertions cannot mask an honest answer. Retain all
/// distinct heads in descriptor ID order so merge order never breaks ties.
pub fn heads<'a>(
    candidates: impl IntoIterator<Item = &'a Value>,
    owner: &str,
    path: &str,
) -> Result<Vec<Binding>> {
    let index = key(owner, path)?;
    let mut generation = 0;
    let mut winners = BTreeMap::new();
    for obj in candidates {
        if obj["key"] != index.as_str() {
            continue;
        }
        let Ok(binding) = verify(obj) else {
            continue;
        };
        if binding.owner != owner || binding.path != path || binding.generation < generation {
            continue;
        }
        if binding.generation > generation {
            winners.clear();
            generation = binding.generation;
        }
        winners.insert(binding.id.clone(), binding);
    }
    Ok(winners.into_values().collect())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::portable_graph::cid;

    #[test]
    fn concurrent_updates_converge_without_clock_order() -> Result<()> {
        // Oracle: highest generation set, independent of arrival, duplication and clock skew.
        let signer = SigningKey::from_bytes(&[1; 32]);
        let other = SigningKey::from_bytes(&[2; 32]);
        let owner = hex_encode(&signer.verifying_key().to_bytes());
        let path = "apps/checkers";
        let old = issue(&signer, path, &cid(b"old"), 1, 1000)?;
        let a = issue(&signer, path, &cid(b"a"), 2, 10)?;
        let b = issue(&signer, path, &cid(b"b"), 2, 1)?;
        let alt = issue(&other, path, &cid(b"alt"), 99, 99)?;
        let next = issue(&signer, path, &cid(b"new"), 3, 0)?;
        let mut expected = vec![verify(&a)?, verify(&b)?];
        expected.sort_unstable_by(|x, y| x.id.cmp(&y.id));
        assert_eq!(heads([&old, &a, &b, &a, &alt], &owner, path)?, expected);
        assert_eq!(heads([&b, &alt, &a, &old], &owner, path)?, expected);
        assert_eq!(heads([&a, &next, &b], &owner, path)?, [verify(&next)?]);
        assert_eq!(
            heads([&a], &owner, "apps/Checkers")?,
            [] as [crate::portable_graph::names::Binding; 0]
        );
        Ok(())
    }

    #[test]
    fn forged_claims_cannot_suppress_valid_heads() -> Result<()> {
        // Oracle: tampering with one signed field or either outer field breaks the binding.
        let signer = SigningKey::from_bytes(&[3; 32]);
        let honest = issue(&signer, "chat", &cid(b"target"), 1, 10)?;
        let binding = verify(&honest)?;
        let mut bad = honest.clone();
        let mut signed_value: Signed = serde_json::from_str(text(&honest, "value")?)?;
        signed_value.claim.generation = MAX_SAFE;
        bad["value"] = json!(signed_value.encode()?);
        assert!(verify(&bad).is_err());
        let mut redirected = honest.clone();
        redirected["subject"] = json!(cid(b"other"));
        assert!(verify(&redirected).is_err());
        let mut renamed = honest.clone();
        renamed["key"] = json!(key(&binding.owner, "other")?);
        assert!(verify(&renamed).is_err());
        let unsigned = property(&binding.target, text(&honest, "key")?, &json!(true))?;
        assert_eq!(
            heads(
                [&bad, &unsigned, &honest, &redirected, &renamed],
                &binding.owner,
                "chat"
            )?,
            [binding]
        );
        Ok(())
    }

    #[test]
    fn path_and_number_domains() -> Result<()> {
        // Oracle: creator and resolver enforce the same exact, segment-oriented grammar.
        let signer = SigningKey::from_bytes(&[4; 32]);
        let owner = hex_encode(&signer.verifying_key().to_bytes());
        let target = cid(b"content");
        for path in [
            "",
            "/",
            "/a",
            "a/",
            "a//b",
            ".",
            "x/../y",
            "x/.",
            " a",
            "x/ y",
            "a\\b",
            "a\n",
            "a\u{200b}",
        ] {
            assert!(key(&owner, path).is_err());
            assert!(issue(&signer, path, &target, 1, 1).is_err());
        }
        assert!(key(&"AB".repeat(32), "chat").is_err());
        assert!(key(&owner, &"é".repeat(129)).is_err());
        assert!(issue(&signer, "chat", &target, 0, 1).is_err());
        assert!(issue(&signer, "chat", &target, MAX_SAFE + 1, 1).is_err());
        assert!(issue(&signer, "chat", &target, 1, -1).is_err());
        let obj = issue(&signer, "apps/café", &target, MAX_SAFE, 0)?;
        assert_eq!(verify(&obj)?.path, "apps/café");
        Ok(())
    }

    proptest::proptest! {
        #![proptest_config(proptest::test_runner::Config::with_cases(24))]
        #[test]
        fn test_merge_laws(writes in proptest::collection::vec((1u64..5,0i64..100,0u8..4),1..10)) {
            // Oracle: independent set of all signed events at the maximum
            // generation, even after duplication and reversed replay.
            let signer=SigningKey::from_bytes(&[32;32]);
            let owner=hex_encode(&signer.verifying_key().to_bytes());
            let max=writes.iter().map(|w|w.0).max().unwrap_or(0);
            let mut expected=std::collections::BTreeSet::new();
            let mut records=Vec::new();
            for (generation,issued,n) in writes {
                let obj=issue(&signer,"games/chat",&cid(&[n]),generation,issued)
                    .map_err(|e|proptest::test_runner::TestCaseError::fail(e.to_string()))?;
                if generation==max {
                    expected.insert(validate(&obj).map_err(|e|proptest::test_runner::TestCaseError::fail(e.to_string()))?);
                }
                records.push(obj);
            }
            let seen=heads(records.iter().rev().chain(records.iter()),&owner,"games/chat")
                .map_err(|e|proptest::test_runner::TestCaseError::fail(e.to_string()))?;
            proptest::prop_assert_eq!(seen.into_iter().map(|b|b.id).collect::<Vec<_>>(),expected.into_iter().collect::<Vec<_>>());
        }
    }
}
