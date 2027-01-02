//! `fleet cert` display-only command groups (format | profile |
//! algorithms | trust).
//!
//! Split out of `cli.rs` (#16255 production-line-guard slice): the
//! read-only rendering verb cluster plus its private helpers. Entry
//! points are the `*_cmd` functions, called from the dispatch arms
//! in `cli.rs`.

use crate::algorithm::{self, AlgorithmId};
use crate::algorithm_lab;
use crate::bundle::{load_bundle, read_artifact};
use crate::chain::TrustSelection;
use crate::cli::{Parsed, emit, parse_algorithm_name, parse_args, write_new_file};
use crate::engine;
use crate::error::{CertError, Result};
use crate::profile;
use crate::timeparse::Rfc3339;
use serde_json::{Value, json};
use std::io::Write as _;
use std::path::{Path, PathBuf};

pub(crate) fn format_cmd(args: &[String], json_out: bool) -> Result<i32> {
    let verb = args.first().map(|s| s.as_str()).unwrap_or("");
    let rest = &args[1.min(args.len())..];
    match verb {
        "convert" => {
            let p = parse_args(
                rest,
                &[
                    "in",
                    "to",
                    "from",
                    "out",
                    "bundle",
                    "password-file",
                    "algorithm",
                ],
                &["json"],
            )?;
            if let Some(from) = p.get("from") {
                if from == "jwk" {
                    if p.get("bundle").is_some() || p.get("password-file").is_some() {
                        return Err(CertError::usage(
                            "format convert --from jwk takes no --bundle or --password-file",
                        ));
                    }
                    let input = p.require("in", "format convert --from jwk")?;
                    let target = p.require("to", "format convert --from jwk")?;
                    let to = crate::format::Encoding::parse(&target)?;
                    let bytes = std::fs::read(&input)
                        .map_err(|e| CertError::usage(format!("cannot read {input}: {e}")))?;
                    let text = std::str::from_utf8(&bytes)
                        .map_err(|_| CertError::validation("JWK input is not UTF-8 JSON"))?;
                    let value: Value = serde_json::from_str(text).map_err(|e| {
                        CertError::validation(format!("JWK input is not a JSON object: {e}"))
                    })?;
                    // Strict public-only subset: private members, unknown
                    // members, RSA, and ML-DSA are rejected here, never
                    // silently dropped.
                    let (algorithm, raw) = crate::jwk::public_to_raw(&value)?;
                    let spki = engine::public_key_spki_der(algorithm, &raw);
                    let out = match to {
                        crate::format::Encoding::Pem => {
                            crate::bundle::pem_encode("PUBLIC KEY", &spki).into_bytes()
                        }
                        crate::format::Encoding::Der => spki,
                    };
                    let fingerprint = crate::bundle::sha256_hex(&raw);
                    match p.get("out") {
                        Some(path) => {
                            std::fs::write(path, &out).map_err(|e| {
                                CertError::engine(format!("cannot write {path}: {e}"))
                            })?;
                            return Ok(emit(
                                json_out,
                                format!(
                                    "wrote {} public key ({}) from JWK {input} to {path}\n  public-key SHA-256: {fingerprint}\n  private material: not exported\n",
                                    algorithm.name(),
                                    to.as_str(),
                                ),
                                json!({ "out": path, "kind": "public-key", "algorithm": algorithm.name(), "format": to.as_str(), "from": "jwk", "bytes": out.len(), "public_key_fingerprint_sha256": fingerprint, "private_material_emitted": false }),
                            ));
                        }
                        None => {
                            std::io::stdout().write_all(&out).map_err(|e| {
                                CertError::engine(format!("cannot write stdout: {e}"))
                            })?;
                            return Ok(0);
                        }
                    }
                }
                if from != "pkcs12" {
                    return Err(CertError::usage(format!(
                        "unknown format convert --from '{from}' (pkcs12)"
                    )));
                }
                if p.get("to").is_some() {
                    return Err(CertError::usage(
                        "format convert --from pkcs12 takes no --to; output is DER files in --out",
                    ));
                }
                if p.get("bundle").is_some() || p.get("algorithm").is_some() {
                    return Err(CertError::usage(
                        "format convert --from pkcs12 takes no --bundle or --algorithm",
                    ));
                }
                let input = p.require("in", "format convert --from pkcs12")?;
                let password_path =
                    PathBuf::from(p.require("password-file", "format convert --from pkcs12")?);
                let out_dir = PathBuf::from(p.require("out", "format convert --from pkcs12")?);
                let password = std::fs::read_to_string(&password_path).map_err(|e| {
                    CertError::policy(format!(
                        "cannot read PKCS#12 password file {}: {e}",
                        password_path.display()
                    ))
                })?;
                let password = password.trim_end_matches(['\r', '\n']);
                let bytes = std::fs::read(&input)
                    .map_err(|e| CertError::usage(format!("cannot read {input}: {e}")))?;
                let imported = crate::pkcs12::import(&bytes, password)?;
                std::fs::create_dir(&out_dir).map_err(|e| {
                    CertError::policy(format!(
                        "cannot create PKCS#12 import directory {}: {e}",
                        out_dir.display()
                    ))
                })?;
                let mut created: Vec<PathBuf> = Vec::new();
                let cert_path = out_dir.join("certificate.der");
                if let Err(e) = write_new_file(
                    &cert_path,
                    &imported.certificate_der,
                    false,
                    "imported certificate",
                ) {
                    for path in created.iter().rev() {
                        let _ = std::fs::remove_file(path);
                    }
                    let _ = std::fs::remove_dir(&out_dir);
                    return Err(e);
                }
                created.push(cert_path.clone());
                let key_path = out_dir.join("private-key.pk8");
                if let Err(e) = write_new_file(
                    &key_path,
                    &imported.private_key_pkcs8_der,
                    true,
                    "imported private key",
                ) {
                    for path in created.iter().rev() {
                        let _ = std::fs::remove_file(path);
                    }
                    let _ = std::fs::remove_dir(&out_dir);
                    return Err(e);
                }
                created.push(key_path.clone());
                let mut chain_paths: Vec<PathBuf> = Vec::new();
                for (index, der) in imported.chain_der.iter().enumerate() {
                    let path = out_dir.join(format!("chain-{index:02}.der"));
                    match write_new_file(&path, der, false, "imported chain certificate") {
                        Ok(()) => {
                            created.push(path.clone());
                            chain_paths.push(path);
                        }
                        Err(e) => {
                            for path in created.iter().rev() {
                                let _ = std::fs::remove_file(path);
                            }
                            let _ = std::fs::remove_dir(&out_dir);
                            return Err(e);
                        }
                    }
                }
                let fingerprint = crate::bundle::sha256_hex(&imported.certificate_der);
                return Ok(emit(
                    json_out,
                    format!(
                        "imported PKCS#12 identity to {} (leaf sha256 {}, {} chain certificates; private key owner-only)\n",
                        out_dir.display(),
                        fingerprint,
                        imported.chain_der.len()
                    ),
                    json!({
                        "out": out_dir,
                        "format": "pkcs12",
                        "from": "pkcs12",
                        "certificate": cert_path,
                        "private_key": key_path,
                        "chain": chain_paths,
                        "certificate_sha256": fingerprint,
                        "chain_certificates": imported.chain_der.len(),
                        "private_material_emitted": true,
                    }),
                ));
            }
            let target = p.require("to", "format convert")?;
            let algorithm = p.get("algorithm").map(parse_algorithm_name).transpose()?;
            if target == "jwk" {
                if p.get("password-file").is_some() {
                    return Err(CertError::usage(
                        "format convert --to jwk takes no --password-file (the JWK holds public material only)",
                    ));
                }
                let algorithm = algorithm.ok_or_else(|| {
                    CertError::usage("format convert --to jwk requires --algorithm <id>")
                })?;
                // Keys in bundles: select by registry algorithm among the
                // bundle's private-key identities, mirroring the PKCS#12
                // export's exactly-one-identity rule.
                let (source, key_der) = match (p.get("in"), p.get("bundle")) {
                    (Some(input), None) => {
                        let bytes = std::fs::read(input)
                            .map_err(|e| CertError::usage(format!("cannot read {input}: {e}")))?;
                        (
                            input.to_string(),
                            crate::format::private_key_der(&bytes, algorithm)?,
                        )
                    }
                    (None, Some(bundle_dir)) => {
                        let bundle = load_bundle(&PathBuf::from(bundle_dir))?;
                        let identities: Vec<_> = bundle
                            .manifest
                            .certificates
                            .iter()
                            .filter(|c| c.key_path.is_some() && c.algorithm == algorithm)
                            .collect();
                        if identities.len() != 1 {
                            return Err(CertError::validation(format!(
                                "JWK export requires exactly one {} private-key identity in bundle; found {}",
                                algorithm.name(),
                                identities.len()
                            )));
                        }
                        let key_path = identities[0]
                            .key_path
                            .as_deref()
                            .expect("filtered key path");
                        let key_bytes = read_artifact(&bundle, key_path)?;
                        (
                            bundle_dir.to_string(),
                            crate::format::private_key_der(&key_bytes, algorithm)?,
                        )
                    }
                    _ => {
                        return Err(CertError::usage(
                            "format convert --to jwk requires exactly one of --in <key> or --bundle <dir>",
                        ));
                    }
                };
                let jwk = crate::jwk::public_from_pkcs8(algorithm, &key_der)?;
                // Re-parse the export through the strict reader: the
                // bytes on disk must be exactly the public subset.
                let (_, raw) = crate::jwk::public_to_raw(&jwk)?;
                let fingerprint = crate::bundle::sha256_hex(&raw);
                let mut text = serde_json::to_string_pretty(&jwk)
                    .map_err(|e| CertError::engine(format!("cannot render JWK: {e}")))?;
                text.push('\n');
                let bytes = text.into_bytes();
                match p.get("out") {
                    Some(path) => {
                        write_new_file(Path::new(path), &bytes, false, "public JWK")?;
                        return Ok(emit(
                            json_out,
                            format!(
                                "wrote public JWK for {} key ({source}) to {path}\n  public-key SHA-256: {fingerprint}\n  private material: not exported\n",
                                algorithm.name(),
                            ),
                            json!({ "out": path, "kind": "jwk", "algorithm": algorithm.name(), "format": "jwk", "source": source, "bytes": bytes.len(), "public_key_fingerprint_sha256": fingerprint, "private_material_emitted": false }),
                        ));
                    }
                    None => {
                        std::io::stdout()
                            .write_all(&bytes)
                            .map_err(|e| CertError::engine(format!("cannot write stdout: {e}")))?;
                        return Ok(0);
                    }
                }
            }
            if target == "pkcs12" {
                let bundle_dir = p.require("bundle", "format convert --to pkcs12")?;
                let password_path =
                    PathBuf::from(p.require("password-file", "format convert --to pkcs12")?);
                let password = std::fs::read_to_string(&password_path).map_err(|e| {
                    CertError::policy(format!(
                        "cannot read PKCS#12 password file {}: {e}",
                        password_path.display()
                    ))
                })?;
                let password = password.trim_end_matches(['\r', '\n']);
                let bundle = load_bundle(&PathBuf::from(&bundle_dir))?;
                let identities: Vec<_> = bundle
                    .manifest
                    .certificates
                    .iter()
                    .filter(|c| c.key_path.is_some())
                    .collect();
                if identities.len() != 1 {
                    return Err(CertError::validation(format!(
                        "PKCS#12 export requires exactly one private-key identity in bundle; found {}",
                        identities.len()
                    )));
                }
                let identity = identities[0];
                let certificate_bytes = read_artifact(&bundle, &identity.cert_path)?;
                let certificate_der = crate::format::certificate_der(&certificate_bytes)?;
                let key_path = identity.key_path.as_deref().expect("filtered key path");
                let key_der = read_artifact(&bundle, key_path)?;
                let chain_der = bundle
                    .manifest
                    .certificates
                    .iter()
                    .filter(|c| c.cert_path != identity.cert_path)
                    .map(|c| {
                        read_artifact(&bundle, &c.cert_path)
                            .and_then(|bytes| crate::format::certificate_der(&bytes))
                    })
                    .collect::<Result<Vec<_>>>()?;
                let archive =
                    crate::pkcs12::export(&certificate_der, &key_der, &chain_der, password)?;
                let path = PathBuf::from(p.require("out", "format convert --to pkcs12")?);
                write_new_file(&path, &archive, true, "PKCS#12 archive")?;
                return Ok(emit(
                    json_out,
                    format!(
                        "wrote password-protected PKCS#12 identity to {}\n",
                        path.display()
                    ),
                    json!({"out": path, "format": "pkcs12", "bundle": bundle_dir, "bytes": archive.len(), "private_material_emitted": true}),
                ));
            }
            let input = p.require("in", "format convert")?;
            let to = crate::format::Encoding::parse(&target)?;
            let bytes = std::fs::read(&input)
                .map_err(|e| CertError::usage(format!("cannot read {input}: {e}")))?;

            if let Some(algorithm) = algorithm {
                // Private-key material is never written to stdout and the
                // destination is created owner-only without replacing an
                // existing file.
                let path = p.require("out", "private-key format convert")?;
                let out = crate::format::convert_private_key(&bytes, to, algorithm)?;
                write_new_file(Path::new(&path), &out, true, "converted private key")?;
                return Ok(emit(
                    json_out,
                    format!(
                        "wrote {} private-key encoding ({}, {})\n",
                        path,
                        algorithm.name(),
                        to.as_str()
                    ),
                    json!({
                        "out": path,
                        "kind": "private-key",
                        "algorithm": algorithm.name(),
                        "format": to.as_str(),
                        "bytes": out.len(),
                    }),
                ));
            }

            // Without --algorithm, preserve the original certificate path,
            // including its stdout behavior and overwrite semantics.
            let out = crate::format::convert(&bytes, to)?;
            match p.get("out") {
                Some(path) => {
                    std::fs::write(path, &out)
                        .map_err(|e| CertError::engine(format!("cannot write {path}: {e}")))?;
                    Ok(emit(
                        json_out,
                        format!("wrote {} ({})\n", path, to.as_str()),
                        json!({ "out": path, "format": to.as_str(), "bytes": out.len() }),
                    ))
                }
                None => {
                    std::io::stdout()
                        .write_all(&out)
                        .map_err(|e| CertError::engine(format!("cannot write stdout: {e}")))?;
                    Ok(0)
                }
            }
        }
        "verify" => {
            let p = parse_args(
                rest,
                &["in", "password-file", "algorithm", "key"],
                &["json"],
            )?;
            let input = p.require("in", "format verify")?;
            let algorithm = p.get("algorithm").map(parse_algorithm_name).transpose()?;
            let bytes = std::fs::read(&input)
                .map_err(|e| CertError::usage(format!("cannot read {input}: {e}")))?;
            if let Some(key_path) = p.get("key") {
                // JWK verification proves the JWK matches the canonical
                // DER key material: the JWK alone can only be
                // well-formedness, never byte-faithfulness.
                if p.get("password-file").is_some() {
                    return Err(CertError::usage(
                        "format verify of a JWK takes no --password-file",
                    ));
                }
                let algorithm = algorithm.ok_or_else(|| {
                    CertError::usage(
                        "format verify of a JWK requires --algorithm <id> and --key <pkcs8>",
                    )
                })?;
                let text = std::str::from_utf8(&bytes)
                    .map_err(|_| CertError::validation("JWK input is not UTF-8 JSON"))?;
                let value: Value = serde_json::from_str(text).map_err(|e| {
                    CertError::validation(format!("JWK input is not a JSON object: {e}"))
                })?;
                let key_bytes = std::fs::read(key_path)
                    .map_err(|e| CertError::usage(format!("cannot read {key_path}: {e}")))?;
                let key_der = crate::format::private_key_der(&key_bytes, algorithm)?;
                crate::jwk::verify_public_roundtrip(algorithm, &key_der, &value)?;
                let (_, raw) = crate::jwk::public_to_raw(&value)?;
                let fingerprint = crate::bundle::sha256_hex(&raw);
                return Ok(emit(
                    json_out,
                    format!(
                        "{input}: well-formed public JWK ({}) matching {key_path} (public-key SHA-256 {fingerprint}); JWK round trip preserves the DER key\n",
                        algorithm.name(),
                    ),
                    json!({
                        "in": input,
                        "kind": "jwk",
                        "algorithm": algorithm.name(),
                        "key": key_path,
                        "public_key_fingerprint_sha256": fingerprint,
                        "private_material_emitted": false,
                    }),
                ));
            }
            if let Some(password_path) = p.get("password-file") {
                let password_path = PathBuf::from(password_path);
                let password = std::fs::read_to_string(&password_path).map_err(|e| {
                    CertError::policy(format!(
                        "cannot read PKCS#12 password file {}: {e}",
                        password_path.display()
                    ))
                })?;
                let password = password.trim_end_matches(['\r', '\n']);
                let verified = crate::pkcs12::verify(&bytes, password)?;
                return Ok(emit(
                    json_out,
                    format!(
                        "{input}: valid password-protected PKCS#12 identity (leaf sha256 {}, {} chain certificates); key material redacted\n",
                        verified.certificate_sha256, verified.chain_certificates
                    ),
                    json!({"in": input, "format": "pkcs12", "certificate_sha256": verified.certificate_sha256, "chain_certificates": verified.chain_certificates, "private_material_emitted": false}),
                ));
            }

            if let Some(algorithm) = algorithm {
                let verified = crate::format::verify_private_key(&bytes, algorithm)?;
                return Ok(emit(
                    json_out,
                    format!(
                        "{input}: well-formed {} PKCS#8 private key ({} input, {} DER bytes); PEM and DER round trips preserve the key\n",
                        algorithm.name(),
                        verified.input.as_str(),
                        verified.der_len
                    ),
                    json!({
                        "in": input,
                        "kind": "private-key",
                        "algorithm": algorithm.name(),
                        "input": verified.input.as_str(),
                        "der_bytes": verified.der_len,
                    }),
                ));
            }
            let v = crate::format::verify(&bytes)?;
            Ok(emit(
                json_out,
                format!(
                    "{input}: well-formed X.509 certificate ({} input, {} DER bytes, sha256 {}); PEM and DER round trips match\n",
                    v.input.as_str(),
                    v.der_len,
                    v.sha256
                ),
                json!({ "in": input, "input": v.input.as_str(), "der_bytes": v.der_len, "sha256": v.sha256 }),
            ))
        }
        other => Err(CertError::usage(format!(
            "unknown format verb '{other}' (convert | verify)"
        ))),
    }
}

fn san_policy_name(policy: profile::SanPolicy) -> &'static str {
    match policy {
        profile::SanPolicy::Free => "free",
        profile::SanPolicy::Broker => "broker",
    }
}

fn key_custody_name(custody: profile::KeyCustody) -> &'static str {
    match custody {
        profile::KeyCustody::IssuerOrCsr => "issuer-or-csr",
        profile::KeyCustody::HostCsrOnly => "host-csr-only",
    }
}

pub(crate) fn profile_cmd(args: &[String], json_out: bool) -> Result<i32> {
    let verb = args.first().map(|s| s.as_str()).unwrap_or("list");
    let rest = &args[1.min(args.len())..];
    match verb {
        "list" => {
            let mut text = String::from("Leaf profiles (mirroring pkgs/idp-pki idp-ca):\n");
            for prof in profile::leaf_profiles() {
                text.push_str(&format!(
                    "  {:14} key={:8} validity={}d  {}\n",
                    prof.name,
                    prof.key_algorithm.name(),
                    prof.default_validity.days,
                    prof.notes
                ));
            }
            let value = json!({
                "profiles": profile::leaf_profiles().iter().map(|p| json!({
                    "name": p.name,
                    "key_algorithm": p.key_algorithm.name(),
                    "key_usages": p.key_usages.iter().map(|k| format!("{k:?}")).collect::<Vec<_>>(),
                    "extended_key_usages": p.extended_key_usages.iter().map(|k| format!("{k:?}")).collect::<Vec<_>>(),
                    "default_validity_days": p.default_validity.days,
                    "san_defaults_to_cn": p.san_defaults_to_cn,
                    "san_policy": san_policy_name(p.san_policy),
                    "key_custody": key_custody_name(p.key_custody),
                    "issuer_purpose": p.issuer_purpose,
                    "renew_within_days": p.renew_within.map(|d| d.days),
                    "notes": p.notes,
                })).collect::<Vec<_>>(),
            });
            Ok(emit(json_out, text, value))
        }
        "show" => {
            let name = rest
                .first()
                .ok_or_else(|| CertError::usage("profile show needs a profile name"))?;
            let prof = profile::leaf_profile(name)?;
            let text = format!(
                "{}: key={} validity={}d san-from-cn={}\n  {}\n",
                prof.name,
                prof.key_algorithm.name(),
                prof.default_validity.days,
                prof.san_defaults_to_cn,
                prof.notes
            );
            let value = json!({
                "name": prof.name,
                "key_algorithm": prof.key_algorithm.name(),
                "default_validity_days": prof.default_validity.days,
                "san_defaults_to_cn": prof.san_defaults_to_cn,
                "san_policy": san_policy_name(prof.san_policy),
                "key_custody": key_custody_name(prof.key_custody),
                "issuer_purpose": prof.issuer_purpose,
                "renew_within_days": prof.renew_within.map(|d| d.days),
                "notes": prof.notes,
            });
            Ok(emit(json_out, text, value))
        }
        "scaffold" => {
            let p = parse_args(rest, &["name", "out"], &["json"])?;
            let name = p
                .get("name")
                .or_else(|| p.positional(0))
                .ok_or_else(|| CertError::usage("profile scaffold needs --name <name>"))?;
            let out = p.require("out", "profile scaffold")?;
            let scaffold = profile::CustomProfile::scaffold(name);
            scaffold.validate()?;
            let bytes = serde_json::to_vec_pretty(&scaffold)
                .map_err(|e| CertError::engine(e.to_string()))?;
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&out)
                .map_err(|e| CertError::engine(format!("cannot create profile {out}: {e}")))?;
            file.write_all(&bytes)
                .map_err(|e| CertError::engine(format!("cannot write profile {out}: {e}")))?;
            Ok(emit(
                json_out,
                format!("Scaffolded custom profile {name} at {out}\n"),
                json!({"name": name, "path": out, "profile": scaffold}),
            ))
        }
        "validate" => {
            let p = parse_args(rest, &["file"], &["json"])?;
            let path = p
                .get("file")
                .or_else(|| p.positional(0))
                .ok_or_else(|| CertError::usage("profile validate needs <file>"))?;
            let (custom, resolved) = profile::load_custom_profile(&PathBuf::from(path))?;
            let text = format!(
                "Valid custom profile {} (key={}, validity={}d, ceiling={}d)\n",
                custom.name,
                resolved.key_algorithm.name(),
                custom.default_validity_days,
                custom.max_validity_days
            );
            Ok(emit(
                json_out,
                text,
                json!({"valid": true, "profile": custom}),
            ))
        }
        other => Err(CertError::usage(format!(
            "unknown profile verb '{other}' (list | show | validate | scaffold)"
        ))),
    }
}

// ---------------------------------------------------------------- algorithms

pub(crate) fn algorithms_cmd(args: &[String], json_out: bool) -> Result<i32> {
    let verb = args.first().map(|s| s.as_str()).unwrap_or("list");
    match verb {
        "list" => {
            let reg = algorithm::registry();
            let mut text = String::from("Registered algorithms (spec §3.1/§24.1):\n");
            for info in &reg {
                text.push_str(&format!(
                    "  {:10} {:9} support={:?} policy={:?} sig-oid={}\n",
                    info.name, info.display_name, info.support, info.policy, info.signature_oid
                ));
            }
            let value = json!({
                "algorithms": reg.iter().map(|i| json!({
                    "id": i.name,
                    "display_name": i.display_name,
                    "spki_oid": i.spki_oid,
                    "signature_oid": i.signature_oid,
                    "support": format!("{:?}", i.support).to_lowercase(),
                    "policy": format!("{:?}", i.policy).to_lowercase(),
                    "post_quantum": i.post_quantum,
                    "notes": i.notes,
                })).collect::<Vec<_>>(),
            });
            Ok(emit(json_out, text, value))
        }
        "describe" => {
            let name = args
                .get(1)
                .ok_or_else(|| CertError::usage("algorithms describe needs an algorithm name"))?;
            let (algo, warn) = AlgorithmId::parse(name)?;
            let info = algo.info();
            let mut text = format!(
                "{} ({})\n  spki oid: {}\n  signature oid: {}\n  support: {:?}\n  policy: {:?}\n  post-quantum: {}\n  {}\n",
                info.name,
                info.display_name,
                info.spki_oid,
                info.signature_oid,
                info.support,
                info.policy,
                info.post_quantum,
                info.notes
            );
            if let Some(w) = &warn {
                text.push_str(&format!("  warning: {w}\n"));
            }
            let value = json!({
                "id": info.name,
                "display_name": info.display_name,
                "spki_oid": info.spki_oid,
                "signature_oid": info.signature_oid,
                "support": format!("{:?}", info.support).to_lowercase(),
                "policy": format!("{:?}", info.policy).to_lowercase(),
                "post_quantum": info.post_quantum,
                "notes": info.notes,
                "warning": warn,
            });
            Ok(emit(json_out, text, value))
        }
        "benchmark" => {
            let p = parse_args(&args[1..], &["iterations"], &["json"])?;
            if p.positionals.len() > 1 {
                return Err(CertError::usage(
                    "algorithms benchmark takes one comma-separated algorithm list",
                ));
            }
            let iterations = match p.get("iterations") {
                Some(v) => v.parse::<usize>().map_err(|_| {
                    CertError::usage(format!("--iterations must be a whole number, got '{v}'"))
                })?,
                None => algorithm_lab::DEFAULT_ITERATIONS,
            };
            let iterations = algorithm_lab::check_iterations(iterations)?;
            let (infos, warnings) = algorithm_lab::select_algorithms(p.positional(0))?;
            let host = algorithm_lab::host_info();
            let mut results = Vec::new();
            for info in &infos {
                results.push(algorithm_lab::benchmark_algorithm(info.id, iterations)?);
            }
            let mut text = format!(
                "fleet cert algorithms benchmark ({iterations} samples per operation, microseconds)\n  host: {} {} · {} cpus · {}{}\n",
                host.os,
                host.arch,
                host.cpus,
                host.backend,
                if host.debug_build {
                    " · DEBUG build (numbers not representative)"
                } else {
                    ""
                }
            );
            text.push_str(&format!(
                "  {:10} {:7} {:>9} {:>9} {:>9} {:>9} {:>9}\n",
                "algorithm", "op", "min", "p50", "p95", "p99", "max"
            ));
            for r in &results {
                for (op, t) in [
                    ("keygen", &r.keygen),
                    ("sign", &r.sign),
                    ("verify", &r.verify),
                ] {
                    text.push_str(&format!(
                        "  {:10} {:7} {:>9} {:>9} {:>9} {:>9} {:>9}\n",
                        r.algorithm, op, t.min_us, t.p50_us, t.p95_us, t.p99_us, t.max_us
                    ));
                }
                text.push_str(&format!(
                    "  {:10} sizes: key {} B · cert {} B · signature {} B\n",
                    r.algorithm,
                    r.private_key_pkcs8_bytes,
                    r.certificate_der_bytes,
                    r.signature_bytes
                ));
            }
            text.push_str(
                "  Evidence for this host and build only, never a CI baseline (spec §26.2).\n",
            );
            for w in &warnings {
                text.push_str(&format!("  warning: {w}\n"));
            }
            let value = json!({
                "iterations": iterations,
                "unit": "microseconds",
                "host": host,
                "results": results,
                "warnings": warnings,
            });
            Ok(emit(json_out, text, value))
        }
        "doctor" => {
            let p = parse_args(&args[1..], &[], &["json"])?;
            if p.positionals.len() > 1 {
                return Err(CertError::usage(
                    "algorithms doctor takes one comma-separated algorithm list",
                ));
            }
            let (infos, warnings) = algorithm_lab::select_algorithms(p.positional(0))?;
            let env = algorithm_lab::OpensslEnv::detect();
            let reports: Vec<_> = infos
                .iter()
                .map(|i| algorithm_lab::doctor_algorithm(i.id, &env))
                .collect();
            let all_ok = reports.iter().all(|r| r.ok());
            let mut text = format!(
                "fleet cert algorithms doctor\n  openssl: {}{}\n",
                env.version.as_deref().unwrap_or("not found"),
                if env.version.is_some() {
                    if env.ml_dsa {
                        " (ML-DSA available)"
                    } else {
                        " (no ML-DSA)"
                    }
                } else {
                    ""
                }
            );
            for r in &reports {
                text.push_str(&format!(
                    "  {} {}\n",
                    r.algorithm,
                    if r.ok() { "ok" } else { "FAIL" }
                ));
                for probe in &r.probes {
                    let status = match probe.status {
                        algorithm_lab::ProbeStatus::Ok => "ok",
                        algorithm_lab::ProbeStatus::Fail => "FAIL",
                        algorithm_lab::ProbeStatus::Skipped => "skipped",
                    };
                    text.push_str(&format!(
                        "    {:17} {:7} {}\n",
                        probe.probe, status, probe.detail
                    ));
                }
            }
            for w in &warnings {
                text.push_str(&format!("  warning: {w}\n"));
            }
            let value = json!({
                "ok": all_ok,
                "openssl": env,
                "algorithms": reports,
                "warnings": warnings,
            });
            let code = emit(json_out, text, value);
            Ok(if all_ok { code } else { 1 })
        }
        other => Err(CertError::usage(format!(
            "unknown algorithms verb '{other}' (list | describe | benchmark | doctor)"
        ))),
    }
}

// ---------------------------------------------------------------- trust (§3.5, BT-2)

pub(crate) fn trust_cmd(args: &[String], json_out: bool) -> Result<i32> {
    let verb = args.first().map(|s| s.as_str()).unwrap_or("");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    match verb {
        "fetch" => {
            let p = parse_args(rest, &["from", "out"], &["json"])?;
            let from = p.require("from", "trust fetch")?;
            let out = PathBuf::from(p.require("out", "trust fetch")?);
            let reference = crate::drive::parse_drive_ref(&from)?;
            let written = crate::drive::fetch(&reference, &out)?;
            if json_out {
                println!(
                    "{}",
                    serde_json::json!({"user": reference.user(), "written": written.iter().map(|w| w.display().to_string()).collect::<Vec<_>>()})
                );
            } else {
                for w in &written {
                    println!("{}", w.display());
                }
            }
            Ok(0)
        }
        "export" => {
            let p = parse_args(
                rest,
                &["root", "out", "version", "name", "at", "target", "trust"],
                &["json"],
            )?;
            if p.has("target") {
                return trust_consumer_export(&p, json_out);
            }
            if p.has("trust") {
                return Err(CertError::usage(
                    "trust export --trust applies to a consumer export (--target <consumer>); \
                     the versioned trust bundle always carries every §3.5 file",
                ));
            }
            let root_bundles: Vec<PathBuf> = p.all("root").into_iter().map(PathBuf::from).collect();
            if root_bundles.is_empty() {
                return Err(CertError::usage(
                    "trust export requires --root <root-set-bundle-dir> (repeatable)",
                ));
            }
            let out = p.require("out", "trust export")?;
            let version_raw = p.require("version", "trust export")?;
            let version: u32 = version_raw.parse().map_err(|_| {
                CertError::usage(format!(
                    "trust export --version '{version_raw}' is not a version number"
                ))
            })?;
            let at = p
                .get("at")
                .map(Rfc3339::parse)
                .transpose()?
                .unwrap_or_else(Rfc3339::now);
            let manifest = crate::trust::export_trust_bundle(
                &crate::trust::TrustExportRequest {
                    root_bundles,
                    version,
                    name: p.get("name").unwrap_or("Fleet Trust Bundle").to_string(),
                    at,
                },
                &PathBuf::from(&out),
            )?;
            let anchors = manifest
                .certificates
                .iter()
                .filter(|c| c.role == "root")
                .count();
            let text = format!(
                "Trust bundle exported: {} (version {}, {} anchors, {} files)\n  out: {}\n",
                manifest.bundle_id,
                manifest.bundle_version,
                anchors,
                manifest.files.len(),
                out
            );
            let value = json!({
                "bundle_id": manifest.bundle_id,
                "bundle_version": manifest.bundle_version,
                "anchors": anchors,
                "files": manifest.files.iter().map(|f| f.path.clone()).collect::<Vec<_>>(),
                "out": out,
            });
            Ok(emit(json_out, text, value))
        }
        "stage" => {
            let p = parse_args(rest, &["bundle", "store"], &["json"])?;
            let bundle = p.require("bundle", "trust stage")?;
            let store = p.require("store", "trust stage")?;
            let vref = crate::trust::stage_bundle(&PathBuf::from(&store), &PathBuf::from(&bundle))?;
            let text = format!(
                "Staged trust bundle version {} ({}) in {}\n",
                vref.version, vref.bundle_id, store
            );
            Ok(emit(json_out, text, serde_json::to_value(&vref)?))
        }
        "ack" => {
            let p = parse_args(rest, &["store", "version", "at"], &["json"])?;
            let store = p.require("store", "trust ack")?;
            let version = p
                .get("version")
                .map(|v| {
                    v.parse::<u32>().map_err(|_| {
                        CertError::usage(format!(
                            "trust ack --version '{v}' is not a version number"
                        ))
                    })
                })
                .transpose()?;
            let at = p
                .get("at")
                .map(Rfc3339::parse)
                .transpose()?
                .unwrap_or_else(Rfc3339::now);
            let ack = crate::trust::acknowledge(&PathBuf::from(&store), version, at)?;
            let text = format!(
                "Acknowledged trust bundle version {} ({}) at {}\n",
                ack.version, ack.bundle_id, ack.acknowledged_at
            );
            Ok(emit(json_out, text, serde_json::to_value(&ack)?))
        }
        "activate" => {
            let p = parse_args(rest, &["store", "version"], &["json"])?;
            let store = p.require("store", "trust activate")?;
            let version = p
                .get("version")
                .map(|v| {
                    v.parse::<u32>().map_err(|_| {
                        CertError::usage(format!(
                            "trust activate --version '{v}' is not a version number"
                        ))
                    })
                })
                .transpose()?;
            let vref = crate::trust::activate(&PathBuf::from(&store), version)?;
            let text = format!(
                "Active trust bundle is now version {} ({})\n",
                vref.version, vref.bundle_id
            );
            Ok(emit(json_out, text, serde_json::to_value(&vref)?))
        }
        "retire" => {
            let p = parse_args(rest, &["store", "version"], &["json"])?;
            let store = p.require("store", "trust retire")?;
            let version_raw = p.require("version", "trust retire")?;
            let version: u32 = version_raw.parse().map_err(|_| {
                CertError::usage(format!(
                    "trust retire --version '{version_raw}' is not a version number"
                ))
            })?;
            crate::trust::retire(&PathBuf::from(&store), version)?;
            let text = format!("Retired trust bundle version {version}\n");
            Ok(emit(json_out, text, json!({"retired": version})))
        }
        "status" => {
            let p = parse_args(rest, &["store"], &["json"])?;
            let store = p.require("store", "trust status")?;
            let status = crate::trust::store_status(&PathBuf::from(&store))?;
            let fmt_ref = |r: &Option<crate::trust::VersionRef>| match r {
                Some(v) => format!("{} ({})", v.version, v.bundle_id),
                None => "none".to_string(),
            };
            let mut text = format!(
                "Trust store {}\n  active:   {}\n  previous: {}\n  staged:   {}\n  installed: {}\n",
                store,
                fmt_ref(&status.active),
                fmt_ref(&status.previous),
                fmt_ref(&status.staged),
                status
                    .installed_versions
                    .iter()
                    .map(|v| v.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            for ack in &status.acks {
                text.push_str(&format!(
                    "  ack: version {} ({}) at {}\n",
                    ack.version, ack.bundle_id, ack.acknowledged_at
                ));
            }
            Ok(emit(json_out, text, serde_json::to_value(&status)?))
        }
        "inspect" => {
            let p = parse_args(rest, &["root", "trust"], &["json"])?;
            let root_dir = p.require("root", "trust inspect")?;
            let kind = TrustSelection::parse(p.get("trust").unwrap_or("all"))?;
            let bundle = load_bundle(&PathBuf::from(&root_dir))?;
            let assembled = crate::trust_consumer::assemble(&bundle, kind)?;
            let mut text = format!(
                "Trust selection {} ({}) from {}: {} anchor(s)\n",
                crate::trust_consumer::bundle_file_name(kind),
                kind.as_str(),
                bundle.manifest.name,
                assembled.certificates.len()
            );
            for c in &assembled.certificates {
                text.push_str(&format!(
                    "  {} {} {}\n",
                    &c.fingerprint_sha256[..12.min(c.fingerprint_sha256.len())],
                    c.subject_algorithm.map(|a| a.name()).unwrap_or("unknown"),
                    c.subject_dn
                ));
            }
            text.push_str(&format!("  sha256: {}\n", assembled.sha256));
            let anchors: Vec<Value> = assembled
                .certificates
                .iter()
                .map(|c| {
                    json!({
                        "subject_dn": c.subject_dn,
                        "algorithm": c.subject_algorithm.map(|a| a.name()),
                        "fingerprint_sha256": c.fingerprint_sha256,
                    })
                })
                .collect();
            let value = json!({
                "trust": kind.as_str(),
                "bundle": bundle.manifest.name,
                "bundle_id": bundle.manifest.bundle_id,
                "anchors": anchors,
                "bundle_sha256": assembled.sha256,
            });
            Ok(emit(json_out, text, value))
        }
        "pin" => {
            let p = parse_args(rest, &["root", "trust", "out"], &["json"])?;
            let root_dir = p.require("root", "trust pin")?;
            let kind = TrustSelection::parse(p.get("trust").unwrap_or("all"))?;
            let out = p.require("out", "trust pin")?;
            if Path::new(&out).exists() {
                return Err(CertError::policy(format!(
                    "pinset already exists at {out}; remove it explicitly before re-pinning"
                )));
            }
            let bundle = load_bundle(&PathBuf::from(&root_dir))?;
            let pins = crate::trust_consumer::create_pins(&bundle, kind)?;
            std::fs::write(&out, serde_json::to_string_pretty(&pins)? + "\n")?;
            let text = format!(
                "Pinned {} {} anchor(s) -> {out}\n",
                pins.pins.len(),
                kind.as_str()
            );
            Ok(emit(json_out, text, serde_json::to_value(&pins)?))
        }
        "verify" => {
            let p = parse_args(rest, &["root", "trust", "pins", "store"], &["json"])?;
            let root_dir = p.require("root", "trust verify")?;
            let kind = TrustSelection::parse(p.get("trust").unwrap_or("all"))?;
            let pins_path = p.get("pins");
            let store_path = p.get("store");
            if pins_path.is_none() && store_path.is_none() {
                return Err(CertError::usage(
                    "trust verify requires --pins <pinset.json> and/or --store <pem-or-dir>",
                ));
            }
            let bundle = load_bundle(&PathBuf::from(&root_dir))?;
            let mut checks = Vec::new();
            if let Some(path) = pins_path {
                let pins: crate::trust_consumer::TrustPins =
                    serde_json::from_str(&std::fs::read_to_string(path)?)?;
                checks.extend(crate::trust_consumer::check_pins(&bundle, kind, &pins));
            }
            if let Some(path) = store_path {
                let assembled = crate::trust_consumer::assemble(&bundle, kind)?;
                let store = crate::trust_consumer::read_store_certs(Path::new(path))?;
                checks.extend(crate::trust_consumer::check_store(&assembled, &store));
            }
            let ok = checks.iter().all(|c| c.ok);
            let mut text = format!(
                "Trust verify ({}): {}\n",
                kind.as_str(),
                if ok { "OK" } else { "DRIFT" }
            );
            for c in &checks {
                text.push_str(&format!(
                    "  [{}] {}: {}\n",
                    if c.ok { "ok" } else { "FAIL" },
                    c.name,
                    c.detail
                ));
            }
            let code = emit(
                json_out,
                text,
                json!({"trust": kind.as_str(), "ok": ok, "checks": checks}),
            );
            Ok(if ok { code } else { 1 })
        }
        "install-plan" => {
            let p = parse_args(rest, &["target"], &["json"])?;
            let name = p.require("target", "trust install-plan")?;
            let target = trust_target(&name)?;
            let text = format!(
                "Install plan for {} ({} trust; documentation only, nothing installed):\n  install: {}\n  verify: {}\n  remove: {}\n  note: {}\n",
                target.name,
                target.kind.as_str(),
                target.install,
                target.verify,
                target.remove,
                target.note
            );
            let value = json!({
                "consumer": target.name,
                "trust": target.kind.as_str(),
                "bundle_file": crate::trust_consumer::bundle_file_name(target.kind),
                "install": target.install,
                "verify": target.verify,
                "remove": target.remove,
                "note": target.note,
            });
            Ok(emit(json_out, text, value))
        }
        other => Err(CertError::usage(format!(
            "unknown trust verb '{other}' (export | stage | ack | activate | retire | status | inspect | pin | verify | install-plan)"
        ))),
    }
}

/// Resolve a `--target` consumer, refusing `ssh` (not X.509, §44).
fn trust_target(name: &str) -> Result<&'static crate::trust_consumer::ConsumerTarget> {
    if name.trim().eq_ignore_ascii_case("ssh") {
        return Err(crate::trust_consumer::refuse_ssh());
    }
    crate::trust_consumer::consumer_target(name).ok_or_else(|| {
        CertError::usage(format!(
            "unknown trust target '{name}' ({} | ssh is refused)",
            crate::trust_consumer::consumer_names().join(" | ")
        ))
    })
}

/// `trust export --target <consumer>`: PEM files plus per-consumer
/// install/verify/remove guidance from one root set. Writes files
/// only; never touches a consumer's store.
fn trust_consumer_export(p: &Parsed, json_out: bool) -> Result<i32> {
    for flag in ["version", "name", "at"] {
        if p.has(flag) {
            return Err(CertError::usage(format!(
                "trust export --target writes a consumer export from one root set; \
                 --{flag} applies to the versioned trust bundle (omit --target)"
            )));
        }
    }
    let roots = p.all("root");
    let [root_dir] = roots.as_slice() else {
        return Err(CertError::usage(
            "trust export --target requires exactly one --root <root-set-bundle-dir>",
        ));
    };
    let target_name = p.require("target", "trust export")?;
    let out_dir = p.require("out", "trust export")?;
    let target = trust_target(&target_name)?;
    let kind = match p.get("trust") {
        Some(flag) => {
            let want = TrustSelection::parse(flag)?;
            if want != target.kind {
                return Err(CertError::usage(format!(
                    "target {} takes the {} bundle, not {}",
                    target.name,
                    target.kind.as_str(),
                    want.as_str()
                )));
            }
            want
        }
        None => target.kind,
    };
    let bundle = load_bundle(&PathBuf::from(root_dir))?;
    let assembled = crate::trust_consumer::assemble(&bundle, kind)?;
    let manifest = crate::trust_consumer::write_export(
        &PathBuf::from(&out_dir),
        &bundle,
        target.name,
        target,
        &assembled,
    )?;
    let text = format!(
        "Trust export for {} ({}): {} anchor(s) -> {out_dir}\n  manifest: {out_dir}/export.json\n",
        target.name,
        kind.as_str(),
        assembled.certificates.len(),
    );
    Ok(emit(json_out, text, serde_json::to_value(&manifest)?))
}

// ---------------------------------------------------------------- explain / doctor
