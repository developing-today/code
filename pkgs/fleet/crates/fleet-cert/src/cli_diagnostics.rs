//! Diagnostic and explanation commands for the cert CLI.

use super::*;

const NOT_BUILT: &[(&str, &str)] = &[
    (
        "publish live publication/status",
        "live AIA/CDP publication and status (production-gated; local staging apply/status are supported)",
    ),
    (
        "key escrow/restore",
        "remaining standalone key ceremonies (spec §6.1); import, export (public half) and rotate are built",
    ),
    (
        "format",
        "format list/describe/export (spec §7.5; convert/verify is built)",
    ),
    (
        "bundle pack/unpack/diff/migrate",
        "bundle packaging verbs (spec §7)",
    ),
];

pub(super) fn explain_cmd(args: &[String], json_out: bool) -> Result<i32> {
    let topic = args.first().map(|s| s.as_str()).unwrap_or("overview");
    let body = match topic {
        "overview" => {
            "fleet cert implements the §6.1 command tree's core: root, issuer, leaf, ocsp, \
chain, revoke, crl, bundle, inventory (list | show | search | audit, read-only), publish (plan | status | verify read-only, apply local staging only), trust (export | stage | ack | activate | retire | status — the §3.5 trust bundle and the broker-client trust store, BT-2), profile, algorithms, explain, doctor. Signing is library-first (§6.4): \
the CLI is a thin shell over the fleet-cert crate. Cross-signing is policy data \
(§§3.2/24.2), time is Gregorian calendar arithmetic (§5.4), and ML-DSA-44 is a \
first-class algorithm with RFC 9881 identifiers. Topics: signer-source, \
cross-signing, pq-policy, time, profiles."
                .to_string()
        }
        "ocsp" => "OCSP (RFC 6960) is built as a responder core, not a URL: \
fleet cert ocsp sign produces real signed responses from an issuer bundle — \
directly with the issuer key, or with a delegated responder certificate \
issued under the ocsp-responder leaf profile (EKU id-kp-OCSPSigning + \
NoCheck): spec §4.3’s signing-authorized responder. ocsp inspect parses a \
response and, with --issuer and --leaf/--serial, verifies it against the \
crate chain code: signature, responder authorization, CertID binding, \
freshness. ocsp test runs the synthetic end-to-end (good and revoked \
served and verified locally). No OCSP URL is embedded anywhere by these \
verbs; serving these responses over HTTP is a deployment of this core."
            .to_string(),
        "crl" => "CRLs are generated from checksum-verified revocation bundles and signed by \
the selected primary CA certificate. `crl generate` requires an explicit --issuer-key-dir and \
positive --crl-number; use --previous-crl to reject a non-increasing number. `--issuer-algorithm` \
accepts an issuer fingerprint, algorithm, or subject DN and errors if that selector is ambiguous. \
Only Ed25519, P-256, RSA-SHA256, and ML-DSA-44 signatures are supported. `crl inspect` parses \
the CRL; `crl verify` checks issuer, signature, freshness, and supplied revocation evidence. \
Output is local DER unless --pem is requested. This command does not publish a distribution point."
            .to_string(),
        "signer-source" => "Spec §24.3: a root private key is used only when the operator \
explicitly provides an authorized root source. In this CLI that is --root-key-dir \
(for issuer create) and --issuer-key-dir (for leaf issue): directories holding the \
signer's PKCS#8 keys. There is no default lookup, no config-file discovery, and no \
environment fallback — a missing flag is a policy error, not a prompt. Root creation \
is a ceremony the other way: it must name its key destination (--private-store or \
--private-in-bundle) before any key is generated."
            .to_string(),
        "cross-signing" => "The cross-sign graph is data (crate::graph::GraphPolicy), never a \
hardcoded loop. Root level (§3.2): classical roots cross-certify each other's keys and \
the ML-DSA key; the ML-DSA root certifies nothing classical. Issuer level (§24.2): \
issuer keys are directly cross-signed under every eligible root with the same \
asymmetry. --cross-signing selects none | roots-only | issuers-direct | both. \
Root cross-certificates never clone the root expiry: they expire at \
min(root not-after, not-before + 15y) by default, or at an explicit \
--cross-not-after / --cross-valid-for at or under that cap (past-cap is \
refused) — final PKI design 2027-01-02, #9163."
            .to_string(),
        "pq-policy" => "Post-quantum assurance is a verifier policy (§3.2), not an issuance \
property. `chain test --trust pq` trusts only the ML-DSA root AND requires every key \
and signature in the path to be ML-DSA (87 root / 65 intermediate / 44 leaf tiers, \
parent never smaller than child); a classical cross-certificate over the \
ML-DSA key does not create a PQ path for a classical leaf. `roots-all` trust gives \
compatibility, not PQ assurance."
            .to_string(),
        "time" => "Lifetimes are Gregorian calendar arithmetic (§5.4): 20y is twenty \
calendar years from the start date (Feb 29 + 1y = Feb 28), never a fixed second \
count. Defaults: root 20y, issuer 5y, leaf 90d unprofiled (idp-ca profiles carry \
their own defaults). --not-after takes an exact RFC3339 instant and is mutually \
exclusive with --valid-for. Every bundle manifest records the resolved RFC3339 \
window."
            .to_string(),
        "profiles" => "Leaf profiles mirror pkgs/idp-pki's idp-ca: server (P-256, \
serverAuth, 730d, SAN defaults to DNS:<cn>), client (P-256, clientAuth, 730d), \
saml-signing and oidc-signing (RSA-2048, digitalSignature + nonRepudiation, 1095d, \
no EKU). Two more are the fleet brokers' TLS leaves (broker-TLS ADR-0001): \
broker-server and broker-client (P-256, serverAuth or clientAuth, 90d, renewed with 30d \
left). They issue only from a Base (general) issuer set, only from a CSR made on the \
broker's host (--csr; the issuer never holds the key), and only with internal SANs: \
at least one --dns name under .internal and a tailnet --ip (100.64.0.0/10 or \
fd7a:115c:a1e0::/48); wildcards, public names and other IPs are refused. Revocation \
is CRL-only: no OCSP URL or AIA is embedded. See `fleet cert profile list`."
            .to_string(),
        "trust" => "Two trust surfaces share one rule: only signature-proven \
self-signed roots become anchors (the record's role label alone never admits one). \
The versioned trust bundle (`trust export --root ... --version N`) feeds the \
broker-client store's stage -> ack -> activate -> retire rollover. The root-set verbs \
work on one root set directly: `trust inspect` lists the anchors a selection admits, \
`trust pin` records approved fingerprints, `trust verify --pins/--store` reports \
rotation, new anchors and consumer-store drift, and `trust export --target <consumer>` \
writes PEM files plus that consumer's install/verify/remove guidance. None of them \
installs trust: live trust-store mutation is production-gated (#9155, spec §44). \
`ssh` is refused because native OpenSSH CA trust is not X.509."
            .to_string(),
        other => {
            return Err(CertError::usage(format!(
                "unknown explain topic '{other}' (overview | signer-source | cross-signing | pq-policy | time | trust | profiles | crl)"
            )));
        }
    };
    Ok(emit(
        json_out,
        format!("{body}\n"),
        json!({"topic": topic, "explanation": body}),
    ))
}

pub(super) fn doctor_cmd(_args: &[String], json_out: bool) -> Result<i32> {
    // Live engine self-test per supported algorithm: generate,
    // self-sign, verify — the honest form of "supported".
    let mut algo_results = Vec::new();
    let mut all_ok = true;
    for info in algorithm::registry() {
        let ok = algorithm_lab::engine_self_test(info.id);
        if !ok {
            all_ok = false;
        }
        algo_results.push((info, ok));
    }
    let openssl = std::process::Command::new("openssl")
        .arg("version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let mut text =
        String::from("fleet cert doctor\n  engine self-test (generate + self-sign + verify):\n");
    for (info, ok) in &algo_results {
        text.push_str(&format!(
            "    {:10} {}\n",
            info.name,
            if *ok { "ok" } else { "FAIL" }
        ));
    }
    text.push_str(&format!(
        "  openssl (independent validator): {}\n",
        openssl.as_deref().unwrap_or("not found")
    ));
    text.push_str("  built: root, issuer (create/renew/rotate/inspect/list), leaf (issue/renew/inspect/list), key (generate/inspect/import/export public/rotate), format (convert/verify: PEM/DER certificate+key, PKCS#12, JWK), chain, revoke, crl, bundle (inspect), inventory (list/show/search/audit read-only), publish (plan/status/verify read-only, apply to local staging), dns (plan/render/verify offline), batch (validate/plan/apply/status), trust (export/stage/ack/activate/retire/status/inspect/pin/verify/install-plan), profile (list/show/validate/scaffold), algorithms (list/describe/benchmark/doctor), explain, doctor\n");
    text.push_str("  not built yet (tracked as child issues under #9157):\n");
    for (name, what) in NOT_BUILT {
        text.push_str(&format!("    {name} — {what}\n"));
    }
    let value = json!({
        "engine_self_test": algo_results.iter().map(|(i, ok)| json!({"algorithm": i.name, "ok": ok})).collect::<Vec<_>>(),
        "openssl": openssl,
        "built": ["root", "root-renew", "root-rotate", "root-replace", "issuer", "issuer-replace", "issuer-renew", "issuer-rotate", "leaf", "leaf-renew", "leaf-rotate", "key-generate/inspect", "format-convert/verify", "chain", "revoke", "crl", "bundle-inspect", "inventory-list/show/search/audit", "publish-plan/apply-staging/status-staging/verify", "dns-plan/render/verify", "batch-validate/plan/apply/status", "trust-export/stage/ack/activate/retire/status/inspect/pin/verify/install-plan", "profile-list/show/validate/scaffold", "algorithms-list/describe/benchmark/doctor", "explain", "doctor"],
        "not_built": NOT_BUILT.iter().map(|(n, w)| json!({"surface": n, "scope": w})).collect::<Vec<_>>(),
    });
    let code = emit(json_out, text, value);
    Ok(if all_ok { code } else { 1 })
}
