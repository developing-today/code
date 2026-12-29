//! Owner-local two-phase document merge. Only trusted host options can
//! select an installed editor, resolve authorizations, or request signing.
use std::io::{BufWriter, Read, stdin};
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, ensure};
use id_cli::cli::graph::DocumentMergeArgs;
use id_core::json_unique::parse_json_without_duplicate_keys;
use id_core::portable_graph::{MAX_HEADER, canonical, cid};
use id_store::collab_graph::witness::{
    NoteWitness,
    divergence::Divergence,
    merge::{MergeAuthority, ReviewedMerge},
};
use id_store::collab_graph::{Batch, DocumentLog, MergeChange};
use serde_json::{Value, json};

use super::{LOG_FILE, authorized, note_public_key};

fn decision(input: impl Read) -> Result<String> {
    let mut text = String::new();
    input
        .take((MAX_HEADER + 1) as u64)
        .read_to_string(&mut text)?;
    ensure!(text.len() <= MAX_HEADER, "oversized catalog decision");
    // Reject ambiguous JSON but preserve the signed field order for JS.
    ensure!(
        parse_json_without_duplicate_keys(&text)?.is_object(),
        "expected a signed catalog decision"
    );
    Ok(text)
}

fn editor(args: &DocumentMergeArgs) -> Result<tempfile::TempDir> {
    ensure!(
        args.node.is_absolute() && args.node.is_file() && args.editor.is_file(),
        "expected a trusted runtime and editor file"
    );
    let mut bytes = Vec::new();
    std::fs::File::open(&args.editor)?
        .take((MAX_HEADER + 1) as u64)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= MAX_HEADER && cid(&bytes) == args.editor_pin,
        "unapproved editor bundle"
    );
    // Execute only the pinned bytes, never reopen a mutable source path.
    let private = tempfile::tempdir()?;
    std::fs::write(private.path().join("review.mjs"), bytes)?;
    Ok(private)
}

// Stream the bounded frame lists directly into the pipe. A Value per
// byte would needlessly amplify every signed operation in memory.
#[derive(serde::Serialize)]
struct EditorInput<'a> {
    projection: &'a Divergence,
    revisions: [&'a Value; 3],
    catalog: &'a str,
    authority: &'a Value,
    decision: &'a str,
}

fn replay(
    args: &DocumentMergeArgs,
    directory: &Path,
    authority: &Value,
    decision: &str,
    history: &Value,
    projection: &Divergence,
    catalog: &str,
) -> Result<ReviewedMerge> {
    ensure!(
        catalog == args.catalog
            && projection.doc == args.doc
            && projection.left.tip.head == args.left
            && projection.right.tip.head == args.right,
        "wrong catalog or parent pins"
    );
    // Send only the three records selected by the verified paths. Do not
    // disclose unrelated branches to the pinned editor.
    let row = |head: &str| {
        history["revisions"]
            .get(head)
            .context("missing signed document revision")
    };
    let revisions = [
        row(&projection.base.head)?,
        row(&projection.left.tip.head)?,
        row(&projection.right.tip.head)?,
    ];
    let script = directory.join("review.mjs");
    let mut child = Command::new(&args.node)
        .env_clear()
        .current_dir(directory)
        .arg("--permission")
        .arg(format!("--allow-fs-read={}", script.display()))
        .arg(script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let sent = serde_json::to_writer(
        BufWriter::new(child.stdin.take().context("missing editor input")?),
        &EditorInput {
            projection,
            revisions,
            catalog,
            authority,
            decision,
        },
    );
    let output = child.wait_with_output()?;
    ensure!(
        output.status.success() && sent.is_ok(),
        "editor refused decision"
    );
    let checked = parse_json_without_duplicate_keys(std::str::from_utf8(&output.stdout)?)?;
    let result: ReviewedMerge = serde_json::from_value(checked)?;
    ensure!(
        result.receipt.catalog == catalog && result.receipt.base == projection.base.head,
        "editor returned different pins"
    );
    for (row, id) in revisions.iter().zip(&result.receipt.objects) {
        ensure!(
            row["object"] == *id || row["checkpointObject"] == *id,
            "editor returned an unrelated catalog revision"
        );
    }
    Ok(result)
}

/// Verify without opening a graph index. Only an explicit, matching review
/// ID may use the local note key. The catalog never supplies CLI options.
pub(crate) async fn run(root: &Path, args: &DocumentMergeArgs) -> Result<Value> {
    let owner = note_public_key(&args.note_owner)?;
    let log = DocumentLog::open_existing(root.join(LOG_FILE))?;
    let descriptor = authorized(&log, &args.doc)?;
    ensure!(
        descriptor.classification == "private",
        "expected private note"
    );
    let authority = json!({
        "namespace": descriptor.owner.id,
        "classification": descriptor.classification,
        "actor": args.actor, "era": args.era, "home": args.home,
        "signer": args.signer, "authorization": args.authorization,
    });
    let auth = MergeAuthority {
        owner,
        ceiling: "private",
        build: &args.editor_build,
    };
    let allowed = |batch: &Batch| {
        batch.doc == args.doc
            && batch.author == args.note_owner
            && batch.authority == args.authority
    };
    let signed = decision(stdin().lock())?;
    let bundle = editor(args)?;
    let history = super::history::verified(
        &log,
        &args.doc,
        &args.note_owner,
        &args.editor_build,
        &args.authority,
    )?;
    let check = |path: &Divergence, catalog: &str| {
        replay(
            args,
            bundle.path(),
            &authority,
            &signed,
            &history,
            path,
            catalog,
        )
    };
    if let Some(head) = &args.verify {
        let result = log.verified_merge(&args.doc, head, &auth, allowed, check)?;
        return Ok(json!({"verified": head, "result": result}));
    }
    let parents = [args.left.clone(), args.right.clone()];
    let path = log.verified_divergence(
        &args.doc,
        [&args.left, &args.right],
        owner,
        auth.ceiling,
        auth.build,
        allowed,
    )?;
    let result = check(&path, &args.catalog)?;
    let expected_head = log
        .document_changelog(&args.doc, auth.ceiling)?
        .last()
        .map(|entry| entry.checkpoint())
        .transpose()?;
    let preview = json!({
        "schema": "id.collab.owner-review/v1", "doc": args.doc, "parents": parents,
        "owner": args.note_owner, "historical": args.authority, "authority": authority,
        "build": args.editor_build, "bundle": args.editor_pin, "result": result,
        "base": path.base, "left": path.left.tip, "right": path.right.tip,
        "changelog": expected_head.map(|p| (p.seq, p.hash.to_string())),
    });
    let review = cid(&canonical(&preview)?);
    let Some(confirm) = &args.review else {
        return Ok(json!({"review": review, "preview": preview}));
    };
    ensure!(confirm == &review, "stale or different document review");
    ensure!(
        std::fs::symlink_metadata(id_core::KEY_FILE)?.is_file(),
        "expected an existing owner key"
    );
    let key = id_store::store::load_or_create_keypair(id_core::KEY_FILE).await?;
    let secret = zeroize::Zeroizing::new(key.to_bytes());
    let signer = ed25519_dalek::SigningKey::from_bytes(&secret);
    ensure!(
        signer.verifying_key().as_bytes() == &owner,
        "wrong note owner"
    );
    let author = p2panda_core::SigningKey::from_bytes(&secret);
    let witness = NoteWitness::merge(&author, &descriptor, &parents, &result)?;
    let merged_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis()
        .try_into()?;
    let saved = log.save_verified_merge(
        &descriptor,
        &parents,
        &result.pm,
        &witness,
        &auth,
        MergeChange {
            signer: &signer,
            merged_at,
            expected_head,
        },
        allowed,
        check,
    )?;
    Ok(json!({"head": saved.head, "parents": saved.parents, "review": review, "result": result}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decision_is_bounded_unambiguous_and_preserves_signed_order() -> Result<()> {
        let input = r#"{"z":1,"a":2}"#;
        assert_eq!(decision(input.as_bytes())?, input);
        assert!(decision(br#"{"z":1,"z":2}"#.as_slice()).is_err());
        assert!(decision(b"null".as_slice()).is_err());
        assert!(decision(std::io::repeat(b' ')).is_err());
        Ok(())
    }
}
