//! End-to-end proofs for a fixed, origin-selected route.
//!
//! The origin signs the entire plan, including all relays and the destination.
//! Only the destination signs results. The B17 exchange therefore has one
//! named responder and no delegated grants. The transport must independently
//! authenticate adjacent peers against the signed path. These signatures do
//! not prove that each relay participated or that the result is exhaustive.

use std::collections::BTreeSet;

use anyhow::{Context, Result, anyhow, ensure};
use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use id_core::hex::hex_encode;
use id_core::portable_graph::canonical;
use id_sync::federation::slices::{
    b17_query_grants::{
        Completeness, HOP_CEILING, OriginQuery, RelayedResponse, SignedResponse, verify_response,
    },
    b20_request_identity::{QueryBinding, RequestId},
};

const SCOPE: &[u8] = b"id/portable-graph/fixed-route/v1";
const MAX_TTL: u64 = 180;

/// Wire form of an immutable B17 origin query. Check before using any field.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    /// The complete plan, including the intended route and return mode.
    pub plan: Value,
    /// Origin's canonical Ed25519 public ID.
    pub origin: String,
    nonce: String,
    id: String,
    signature: String,
}

/// The responder ID and request ID are reconstructed from the signed request.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Answer {
    /// Verify before using or forwarding the result.
    pub payload: Value,
    generated: u64,
    signature: String,
}

fn decode<const N: usize>(s: &str) -> Result<[u8; N]> {
    ensure!(
        s.len() == 2 * N && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
        "expected canonical lowercase hex"
    );
    let mut bytes = [0u8; N];
    for (byte, pair) in bytes.iter_mut().zip(s.as_bytes().chunks_exact(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair)?, 16)?;
    }
    Ok(bytes)
}

fn route(plan: &Value, origin: &str) -> Result<Vec<String>> {
    let path = plan["path"].as_array().context("missing query route")?;
    ensure!(
        (1..=HOP_CEILING as usize).contains(&path.len()),
        "bad route length"
    );
    let mut seen = BTreeSet::from([decode::<32>(origin)?]);
    let mut out = Vec::with_capacity(path.len());
    for item in path {
        let peer = item.as_str().context("invalid route ID")?;
        ensure!(
            seen.insert(decode::<32>(peer)?),
            "query route contains a cycle"
        );
        out.push(peer.to_owned());
    }
    Ok(out)
}

fn binding(plan: &Value, origin: &str) -> Result<QueryBinding> {
    let issued = plan["issued"]
        .as_u64()
        .context("missing query issue time")?;
    let expires = plan["expires"].as_u64().context("missing query expiry")?;
    ensure!(
        expires > issued && expires - issued <= MAX_TTL,
        "invalid query lifetime"
    );
    ensure!(
        plan["direct"].is_boolean() && !plan["query"].is_null(),
        "invalid query plan"
    );
    Ok(QueryBinding {
        query_digest: *blake3::hash(&canonical(plan)?).as_bytes(),
        scope: SCOPE.to_vec(),
        issued_at: issued,
        expires_at: expires,
        initial_max_hops: u32::try_from(route(plan, origin)?.len())?,
    })
}

fn response(
    query: &OriginQuery,
    responder: [u8; 32],
    payload: &Value,
    generated: u64,
) -> Result<SignedResponse> {
    Ok(SignedResponse {
        request_id: query.request_id,
        responder_id: responder,
        scope: query.binding.scope.clone(),
        policy_digest: *blake3::hash(SCOPE).as_bytes(),
        completeness: Completeness::Unstated,
        results: vec![canonical(payload)?],
        generated_at: generated,
        signature: [0; 64],
    })
}

impl Request {
    /// Mint a distinct request. The caller supplies a fresh random nonce.
    pub(super) fn sign(key: &SigningKey, plan: Value, nonce: [u8; 32]) -> Result<Self> {
        let origin = hex_encode(&key.verifying_key().to_bytes());
        let query = OriginQuery::sign(key, nonce, binding(&plan, &origin)?);
        Ok(Self {
            plan,
            origin,
            nonce: hex_encode(&nonce),
            id: hex_encode(&query.request_id.0),
            signature: hex_encode(&query.signature),
        })
    }

    /// Stable B20 request ID. Use only after verification.
    pub(super) fn id(&self) -> String {
        self.id.clone()
    }

    /// Ordered route excluding the origin and including the final responder.
    pub(super) fn path(&self) -> Result<Vec<String>> {
        route(&self.plan, &self.origin)
    }

    fn destination(&self) -> Result<[u8; 32]> {
        decode(self.path()?.last().context("missing graph destination")?)
    }

    fn checked(&self, now: u64) -> Result<OriginQuery> {
        let query = OriginQuery {
            request_id: RequestId(decode(&self.id)?),
            origin: decode(&self.origin)?,
            nonce: decode(&self.nonce)?,
            binding: binding(&self.plan, &self.origin)?,
            signature: decode(&self.signature)?,
        };
        ensure!(query.binding.issued_at <= now, "query issued in the future");
        query
            .verify(now)
            .map_err(|err| anyhow!("invalid graph request: {err:?}"))?;
        Ok(query)
    }

    /// Verify the route, lifetime, request ID and origin signature.
    pub(super) fn check(&self, now: u64) -> Result<()> {
        self.checked(now).map(drop)
    }

    /// Sign an answer only at the selected destination.
    pub(super) fn answer(&self, key: &SigningKey, payload: Value, now: u64) -> Result<Answer> {
        let query = self.checked(now)?;
        let dest = self.destination()?;
        ensure!(
            key.verifying_key().to_bytes() == dest,
            "wrong graph responder"
        );
        let mut signed = response(&query, dest, &payload, now)?;
        signed.sign(key);
        Ok(Answer {
            payload,
            generated: now,
            signature: hex_encode(&signed.signature),
        })
    }

    /// Verify the final responder's signature, regardless of the return route.
    pub(super) fn verify(&self, answer: &Answer, now: u64) -> Result<()> {
        let query = self.checked(now)?;
        ensure!(
            (query.binding.issued_at..=now).contains(&answer.generated),
            "invalid answer time"
        );
        let dest = self.destination()?;
        let mut signed = response(&query, dest, &answer.payload, answer.generated)?;
        signed.signature = decode(&answer.signature)?;
        let reply = RelayedResponse {
            response: signed,
            grants: Vec::new(),
            receipts: Vec::new(),
        };
        verify_response(&query, &dest, &reply, now)
            .map_err(|err| anyhow!("invalid graph answer: {err:?}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn id(key: &SigningKey) -> String {
        hex_encode(&key.verifying_key().to_bytes())
    }

    #[test]
    fn test_fixed_route_binds_request_and_responder() -> Result<()> {
        // Oracle: an unchanged request and result round-trip under either
        // return mode. Every signed field and the final identity must match.
        let [origin, relay, dest] = [1, 2, 3].map(|n| SigningKey::from_bytes(&[n; 32]));
        for direct in [false, true] {
            let plan = json!({"issued":100, "expires":280, "path":[id(&relay),id(&dest)],
                              "direct":direct, "query":{"relation":"cites"}});
            let signed = Request::sign(&origin, plan.clone(), [4; 32])?;
            let req: Request = serde_json::from_slice(&serde_json::to_vec(&signed)?)?;
            req.check(100)?;
            assert_eq!(signed.id(), req.id());
            assert!(req.check(99).is_err());
            assert!(req.check(280).is_err());
            assert!(req.answer(&relay, json!([]), 120).is_err());
            let answer = req.answer(&dest, json!({"rows":[1]}), 120)?;
            let mut wire: Answer = serde_json::from_slice(&serde_json::to_vec(&answer)?)?;
            req.verify(&wire, 120)?;
            assert!(req.verify(&wire, 119).is_err());
            assert!(req.verify(&wire, 280).is_err());
            let other = Request::sign(&origin, plan, [5; 32])?;
            assert_ne!(req.id(), other.id());
            assert!(other.verify(&wire, 120).is_err());
            let mut bad = req.clone();
            bad.plan["query"]["relation"] = json!("likes");
            assert!(bad.check(120).is_err());
            bad.id = Request::sign(&origin, bad.plan.clone(), [4; 32])?.id();
            assert!(bad.check(120).is_err());
            let mut reversed = req.clone();
            reversed.plan["direct"] = json!(!direct);
            assert!(reversed.check(120).is_err());
            wire.payload["rows"] = json!([]);
            assert!(req.verify(&wire, 120).is_err());
            let mut forged = response(
                &req.checked(120)?,
                dest.verifying_key().to_bytes(),
                &answer.payload,
                120,
            )?;
            forged.sign(&relay);
            let impostor = Answer {
                signature: hex_encode(&forged.signature),
                ..answer
            };
            assert!(req.verify(&impostor, 120).is_err());
        }
        Ok(())
    }

    #[test]
    fn test_reject_unbounded_or_cyclic_route() {
        // Oracle: one through eight distinct destinations, excluding origin,
        // and a positive lifetime no greater than three minutes.
        let key = SigningKey::from_bytes(&[10; 32]);
        let peer = id(&SigningKey::from_bytes(&[11; 32]));
        let route: Vec<String> = (1..=9)
            .map(|i| id(&SigningKey::from_bytes(&[i; 32])))
            .collect();
        let sign = |path: Value, expires: u64| {
            Request::sign(
                &key,
                json!({
                    "path":path,"issued":20,"expires":expires,"direct":false,"query":{}
                }),
                [0; 32],
            )
        };
        for path in [
            json!([]),
            json!([id(&key)]),
            json!([peer, peer]),
            json!([peer.to_uppercase()]),
            json!([1]),
            json!(route),
        ] {
            assert!(sign(path, 100).is_err());
        }
        assert!(sign(json!(&route[..8]), 200).is_ok());
        for expires in [0, 20, 201, u64::MAX] {
            assert!(sign(json!([peer]), expires).is_err());
        }
    }
}
