//! Usage: `id-graph-sign-names KEY_FILE OWNER_HEX DESCRIPTOR_ID EXPIRES_UNIX > names.cbor`.
//!
//! Sign a single public policy descriptor pin. The caller selects a private
//! Unix file containing exactly one raw Ed25519 seed and independently supplies
//! its public key. This command does not discover keys or publish anything.

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail, ensure};
use ed25519_dalek::SigningKey;

use id_core::graph::record::GraphRecord;
use id_core::graph::term::{ObjectRef, Term, Triple};
use id_core::graph::version::RELATION_NAME_TAG;
use id_core::hex::hex_encode;
use id_core::id_shape::{ContentId, HashProfile, Id};
use id_core::signed_envelope::LogicalGraphId;

const USAGE: &str = "usage: id-graph-sign-names KEY_FILE OWNER_HEX DESCRIPTOR_ID EXPIRES_UNIX";

#[cfg(unix)]
fn read_key(path: &Path) -> Result<SigningKey> {
    use std::fs::{File, symlink_metadata};
    use std::io::Read;
    use std::os::unix::fs::MetadataExt;

    use zeroize::Zeroizing;

    // Reject special files before opening. Check identity and permissions on
    // the actual handle before reading any bytes.
    let before = symlink_metadata(path)?;
    ensure!(before.is_file(), "expected a regular key file");
    let mut file = File::open(path)?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.dev() == before.dev() && meta.ino() == before.ino(),
        "key file changed during open"
    );
    ensure!(
        matches!(meta.mode() & 0o7777, 0o400 | 0o600),
        "key file must have mode 0400 or 0600"
    );
    ensure!(meta.len() == 32, "expected a raw 32-byte Ed25519 seed");
    let mut seed = Zeroizing::new([0_u8; 32]);
    file.read_exact(&mut seed[..])?;
    let mut extra = Zeroizing::new([0_u8; 1]);
    ensure!(file.read(&mut extra[..])? == 0, "key file grew during read");
    Ok(SigningKey::from_bytes(&seed))
}

#[cfg(not(unix))]
fn read_key(_path: &Path) -> Result<SigningKey> {
    bail!("a Unix filesystem with owner-only permissions is required")
}

fn issue(args: &[OsString], now: u64) -> Result<Vec<u8>> {
    let [path, owner, descriptor, expiry] = args else {
        bail!(USAGE);
    };
    ensure!(
        !path.is_empty() && !path.as_encoded_bytes().starts_with(b"-"),
        USAGE
    );
    let owner = owner.to_str().context(USAGE)?;
    ensure!(
        owner.len() == 64
            && owner
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
        "expected a lowercase 64-hex public key"
    );
    let Id::Content(id) = Id::parse_text(descriptor.to_str().context(USAGE)?)? else {
        bail!("expected a content ID");
    };
    ensure!(
        id.profile() == HashProfile::RawBlake3_256,
        "expected a raw-blake3-256 descriptor ID"
    );
    let expiry = expiry.to_str().context(USAGE)?;
    let expires = expiry.parse::<u64>().context("invalid Unix expiry")?;
    ensure!(
        expires.to_string() == expiry && expires > now,
        "expected a future Unix time in canonical decimal seconds"
    );
    let key = read_key(Path::new(path))?;
    sign(&key, owner, id, expires)
}

fn sign(key: &SigningKey, owner: &str, id: ContentId, expires: u64) -> Result<Vec<u8>> {
    let public = key.verifying_key().to_bytes();
    ensure!(
        hex_encode(&public) == owner,
        "public key does not match owner"
    );
    let triple = Triple::new(
        Term::typed(1, public.to_vec()),
        Term::typed(
            RELATION_NAME_TAG,
            format!("id/names-until/{expires}").into_bytes(),
        ),
        Term::Object(ObjectRef::Content(id)),
    );
    let record = GraphRecord::new(LogicalGraphId::new(public), vec![triple]);
    let signed = record.sign("id/graph-names/v1", owner, key)?;
    Ok(signed.envelope.canonical_bytes()?)
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let bytes = issue(&args, now)?;
    io::stdout().lock().write_all(&bytes)?;
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs::{Permissions, set_permissions};
    use std::os::unix::fs::{PermissionsExt, symlink};

    use tempfile::NamedTempFile;

    use super::*;
    use id_core::graph::record::open;
    use id_core::hash_profile::ProfileDispatch;
    use id_core::signed_envelope::Envelope;

    #[test]
    fn test_owner_pin_and_expiry() -> Result<()> {
        // Oracle: the native opener verifies the exact graph and signed terms.
        let mut file = NamedTempFile::new()?;
        let seed = [7; 32];
        file.write_all(&seed)?;
        set_permissions(file.path(), Permissions::from_mode(0o600))?;
        let public = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
        let owner = hex_encode(&public);
        let id = ContentId::new(HashProfile::RawBlake3_256, [9; 32]);
        let mut args = [
            file.path().as_os_str().to_owned(),
            owner.clone().into(),
            Id::Content(id).to_text().into(),
            "101".into(),
        ];
        let bytes = issue(&args, 100)?;
        let signed = open(Envelope::decode(&bytes)?, &ProfileDispatch::default())?;
        assert_eq!(signed.envelope.body.context, "id/graph-names/v1");
        assert_eq!(signed.envelope.body.signer_id, owner);
        assert_eq!(signed.envelope.body.key, public);
        assert_eq!(signed.record.graph, LogicalGraphId::new(public));
        assert!(signed.record.source_record.is_none());
        assert_eq!(
            signed.record.triples,
            [Triple::new(
                Term::typed(1, public.to_vec()),
                Term::typed(1, b"id/names-until/101".to_vec()),
                Term::Object(ObjectRef::Content(id)),
            )]
        );
        assert!(issue(&args, 101).is_err());
        assert!(issue(&args[..3], 100).is_err());
        args[3] = "0101".into();
        assert!(issue(&args, 100).is_err());
        args[3] = "101".into();
        args[1] = "00".repeat(32).into();
        assert!(issue(&args, 100).is_err());
        args[1] = owner.into();
        args[2] = format!("content/atlas-chunk-sha256-utf8.{}", "ab".repeat(32)).into();
        assert!(issue(&args, 100).is_err());
        Ok(())
    }

    #[test]
    fn test_only_explicit_private_seed_files() -> Result<()> {
        // Oracle: only 32-byte regular files with private permissions qualify.
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("seed");
        let link = dir.path().join("link");
        std::fs::write(&path, [3; 32])?;
        set_permissions(&path, Permissions::from_mode(0o640))?;
        assert!(read_key(&path).is_err());
        set_permissions(&path, Permissions::from_mode(0o400))?;
        read_key(&path)?;
        symlink(&path, &link)?;
        assert!(read_key(&link).is_err());
        set_permissions(&path, Permissions::from_mode(0o600))?;
        for n in [31, 33] {
            std::fs::write(&path, vec![3; n])?;
            assert!(read_key(&path).is_err());
        }
        Ok(())
    }
}
