//! Comment claims for the Notion importer, slice 4 (#13524).
//!
//! Design #6436 §2.4: discussion comments become comment claims on the
//! note (block-anchored comments name the block identity), with author
//! recorded as Notion user provenance (ID + display name), timestamp,
//! and body blob; replies chain by manifest-recorded parent comment ID;
//! resolved discussions carry the resolution as a recorded provenance
//! fact. Comments the acquisition path cannot see are absent and
//! counted per page in [`CommentsCoverage`] — never silently partial
//! within a page the importer claims to have covered (§8 check 7).
//!
//! Acquisition is per anchor ID (#22222): the list-comments endpoint
//! returns only the comments anchored to the ID in its `block_id`
//! parameter, so a page query never returns discussions anchored to
//! the page's blocks. Conversion therefore queries the page and every
//! inventoried descendant block independently (each paginating on its
//! own cursor), and a comment is accepted only from the query for its
//! own anchor. If any block's endpoint cannot be queried, the page's
//! acquisition is incomplete: the page records
//! [`CommentsCoverage::Unavailable`] with the reason — never `Covered`
//! over a partial fetch.
//!
//! Two properties of the Notion comments API shape this module:
//!
//! * The list-comments response carries no parent-comment ID: replies
//!   share a `discussion_id` with their root. The chain is therefore
//!   derived — within one discussion the earliest-created comment is
//!   the root and every later comment chains to it — and recorded
//!   explicitly, so a later reader never re-derives it.
//! * The public list-comments response carries no resolution field.
//!   `resolved` is parsed when a transport supplies it and defaults to
//!   `false`; a transport that cannot see resolution records no
//!   resolved facts rather than inventing them.
//!
//! Attachment status preserves what the response reported. Comment claims
//! never store temporary URLs. [`convert_comments`] downloads nothing;
//! [`convert_comments_with_attachments`] also fetches each attachment's bytes
//! through a [`FileFetcher`] at conversion time and records, per attachment,
//! either its content-addressed blob or the reason it is missing (#22232).

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::content::FileFetcher;
use crate::{Manifest, NotionApi, crawl_pages, required_string};

/// Whether the acquisition path could see a page's comments (§2.4).
/// `Covered` means the comments endpoint was queried for the page and
/// for every inventoried descendant block — including a page with zero
/// comments. `Unavailable` means the path could not see them all (the
/// page itself, or any block's endpoint), and the page is listed as
/// such in the coverage accounting instead of silently having no
/// comments; the reason is recorded in
/// `Manifest::comments_uncovered_reasons` when it is known.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CommentsCoverage {
    Covered,
    Unavailable,
}

/// One discussion comment as a claim on a note (§2.4). The author is
/// Notion user provenance only — people values are never principals
/// (§7 point 4) — and the body is the plain-text concatenation of the
/// comment's rich-text spans.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CommentClaim {
    pub comment_id: String,
    pub note_id: String,
    /// The block this comment is anchored to, when its parent is a
    /// block. The block identity is the Notion block UUID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_id: Option<String>,
    pub discussion_id: String,
    /// Manifest-recorded reply chain: `None` for a discussion root,
    /// the root comment's ID for every later comment in the
    /// discussion. Derived from `discussion_id` + `created_time`
    /// because the API carries no parent-comment ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_comment_id: Option<String>,
    /// Notion user ID of the author (provenance, never a principal).
    pub author_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_name: Option<String>,
    pub created_time: String,
    pub body: String,
    /// Resolution state as a recorded source fact. `false` is the
    /// default when the transport cannot see resolution (§2.4).
    #[serde(default)]
    pub resolved: bool,
    /// Number of attachment descriptors reported by the response, not
    /// the number of acquired blobs. Absent when not reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reported_attachment_count: Option<usize>,
    /// Whether the response says uploads were still pending. Absence does
    /// not imply that all attachments were available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_pending_attachments: Option<bool>,
    /// Per-attachment acquisition outcome, in response order. Filled only
    /// by [`convert_comments_with_attachments`]; empty otherwise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<CommentAttachment>,
}

/// One comment attachment's acquisition outcome (§4). Exactly one of
/// `blob_hash` (with `size_bytes`) and `missing` is set. The blob is named by
/// the lowercase hex BLAKE3-256 digest of its exact bytes, like page files;
/// the temporary URL it came from is never recorded.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommentAttachment {
    /// Position in the response's `attachments` array.
    pub index: usize,
    /// The response's attachment category (such as `image`), when given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// Why the bytes were not acquired, with any URL removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<String>,
}

/// The result of converting one page's comments: its claims plus the
/// coverage accounting the fidelity report must carry (§6.4).
#[derive(Clone, Debug, PartialEq)]
pub struct CommentConversion {
    pub page_id: String,
    pub note_id: String,
    pub claims: Vec<CommentClaim>,
    pub coverage: CommentsCoverage,
    /// Attachment bytes by blob hash, fetched by
    /// [`convert_comments_with_attachments`]. Empty for
    /// [`convert_comments`] and for a page whose coverage is unavailable.
    pub blobs: BTreeMap<String, Vec<u8>>,
}

/// Convert one inventoried page's comments to claims on its note,
/// recording coverage in the manifest.
///
/// The caller must have run [`Manifest::assign_page_identities`] first
/// (the §3 two-pass rule); converting a page with no assigned note ID
/// fails rather than minting identity mid-content. A page whose
/// comments the acquisition path cannot see records
/// [`CommentsCoverage::Unavailable`] and yields no claims — and no
/// comments-endpoint call is made. The page and each of its
/// inventoried descendant blocks are queried separately (#22222); if
/// a block's endpoint cannot be queried, the acquisition is
/// incomplete and the page likewise records
/// [`CommentsCoverage::Unavailable`] — with the failing block named
/// in `Manifest::comments_uncovered_reasons` — instead of `Covered`
/// over a partial fetch. Conversion is safe to re-run: the page's
/// claims and coverage are replaced wholesale, so an unchanged
/// corpus reproduces identical artifacts (§8 check 3).
pub fn convert_comments(
    api: &mut impl NotionApi,
    manifest: &mut Manifest,
    page_id: &str,
) -> Result<CommentConversion> {
    convert_page_comments(api, None, manifest, page_id)
}

/// [`convert_comments`], also fetching every comment attachment (#22232).
///
/// Each attachment's fresh URL is handed to `fetcher` once and never stored.
/// A fetched attachment is recorded on its claim by blob hash and size, and
/// its bytes are returned in [`CommentConversion::blobs`] (identical bytes
/// share one entry). An attachment whose URL is absent, whose upload is still
/// pending, or whose fetch fails is recorded as missing with the reason, so a
/// claim never implies more than was acquired. A page whose coverage turns out
/// unavailable returns no claims and no blobs.
///
/// # Errors
///
/// The same as [`convert_comments`]; a failed attachment fetch is recorded,
/// not returned as an error.
pub fn convert_comments_with_attachments(
    api: &mut impl NotionApi,
    fetcher: &mut impl FileFetcher,
    manifest: &mut Manifest,
    page_id: &str,
) -> Result<CommentConversion> {
    convert_page_comments(
        api,
        Some(fetcher as &mut dyn FileFetcher),
        manifest,
        page_id,
    )
}

fn convert_page_comments(
    api: &mut impl NotionApi,
    mut fetcher: Option<&mut dyn FileFetcher>,
    manifest: &mut Manifest,
    page_id: &str,
) -> Result<CommentConversion> {
    let object = manifest
        .inventory
        .objects
        .get(page_id)
        .with_context(|| format!("page {page_id} is not in the inventory"))?;
    if object.kind != "page" {
        bail!(
            "inventory object {page_id} is a {}, not a page",
            object.kind
        );
    }
    let note_id = manifest
        .page_id_to_note_id
        .get(page_id)
        .with_context(|| {
            format!("page {page_id} has no assigned note id; run assign_page_identities first")
        })?
        .clone();
    let available = manifest
        .inventory
        .comments_available
        .get(page_id)
        .with_context(|| format!("comments availability is not recorded for page {page_id}"))?;
    if !available {
        manifest
            .comment_claims
            .insert(page_id.to_owned(), Vec::new());
        manifest
            .comments_coverage
            .insert(page_id.to_owned(), CommentsCoverage::Unavailable);
        return Ok(CommentConversion {
            page_id: page_id.to_owned(),
            note_id,
            claims: Vec::new(),
            coverage: CommentsCoverage::Unavailable,
            blobs: BTreeMap::new(),
        });
    }
    let mut raw_comments = Vec::new();
    let mut blobs = BTreeMap::new();
    let page_responses = crawl_pages(|cursor| api.comments(page_id, cursor))?;
    collect_comments(
        &mut raw_comments,
        &page_responses,
        &note_id,
        page_id,
        page_id,
        manifest,
        &mut Acquisition {
            fetcher: fetcher.as_deref_mut(),
            blobs: &mut blobs,
        },
    )?;
    for block_id in descendant_blocks(manifest, page_id) {
        let block_responses = match crawl_pages(|cursor| api.comments(&block_id, cursor)) {
            Ok(responses) => responses,
            Err(error) => {
                // An unqueryable block endpoint makes this page's
                // acquisition incomplete: report it as unavailable
                // with the reason, never as covered (§2.4, #22222).
                manifest
                    .comment_claims
                    .insert(page_id.to_owned(), Vec::new());
                manifest
                    .comments_coverage
                    .insert(page_id.to_owned(), CommentsCoverage::Unavailable);
                manifest.comments_uncovered_reasons.insert(
                    page_id.to_owned(),
                    format!("comments for block {block_id} could not be queried: {error:#}"),
                );
                return Ok(CommentConversion {
                    page_id: page_id.to_owned(),
                    note_id,
                    claims: Vec::new(),
                    coverage: CommentsCoverage::Unavailable,
                    blobs: BTreeMap::new(),
                });
            }
        };
        collect_comments(
            &mut raw_comments,
            &block_responses,
            &note_id,
            page_id,
            &block_id,
            manifest,
            &mut Acquisition {
                fetcher: fetcher.as_deref_mut(),
                blobs: &mut blobs,
            },
        )?;
    }
    let claims = chain_replies(raw_comments)?;
    manifest
        .comment_claims
        .insert(page_id.to_owned(), claims.clone());
    manifest
        .comments_coverage
        .insert(page_id.to_owned(), CommentsCoverage::Covered);
    Ok(CommentConversion {
        page_id: page_id.to_owned(),
        note_id,
        claims,
        coverage: CommentsCoverage::Covered,
        blobs,
    })
}

/// The inventoried blocks descending from `page_id`, in ascending ID
/// order (deterministic across runs). Descent follows block parents
/// only: a child page starts its own subtree — its blocks convert
/// with that page, never with an ancestor — and a database's rows are
/// pages of their own.
fn descendant_blocks(manifest: &Manifest, page_id: &str) -> Vec<String> {
    let mut children: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for object in manifest.inventory.objects.values() {
        if let Some(parent) = object.parent_id.as_deref() {
            children.entry(parent).or_default().push(object.id.as_str());
        }
    }
    let mut found = std::collections::BTreeSet::new();
    let mut pending = vec![page_id];
    while let Some(parent) = pending.pop() {
        for child in children.get(parent).into_iter().flatten() {
            if manifest.inventory.objects[*child].kind != "block" {
                continue;
            }
            if found.insert((*child).to_owned()) {
                pending.push(*child);
            }
        }
    }
    found.into_iter().collect()
}

/// Parse every comment in one queried ID's paginated responses into
/// `raw_comments`. `queried_id` is the page or block the responses
/// were fetched for; [`parse_comment`] accepts a comment only from
/// the query for its own anchor, so one ID's response can never
/// smuggle in another page's or block's comments.
fn collect_comments(
    raw_comments: &mut Vec<ParsedComment>,
    responses: &[Value],
    note_id: &str,
    page_id: &str,
    queried_id: &str,
    manifest: &Manifest,
    acquisition: &mut Acquisition<'_, '_, '_>,
) -> Result<()> {
    for response in responses {
        let results = response
            .get("results")
            .and_then(Value::as_array)
            .context("Notion comments response is missing results array")?;
        for raw in results {
            let mut parsed = parse_comment(raw, note_id, page_id, queried_id, manifest)?;
            if let Some(fetcher) = acquisition.fetcher.as_deref_mut() {
                parsed.claim.attachments = fetch_attachments(raw, fetcher, acquisition.blobs);
            }
            raw_comments.push(parsed);
        }
    }
    Ok(())
}

/// Where attachment bytes go during one page's conversion: no fetcher means
/// attachments are only counted, never downloaded.
/// The fetcher's own lifetime `'d` is kept apart from the borrow `'f`, so a
/// caller can lend it once per anchor without fixing it for the whole page.
struct Acquisition<'f, 'b, 'd> {
    fetcher: Option<&'f mut (dyn FileFetcher + 'd)>,
    blobs: &'b mut BTreeMap<String, Vec<u8>>,
}

/// Fetch every attachment of one raw comment, in response order. The URL is
/// passed to `fetcher` and dropped; a failure reason has it replaced by
/// `<file-url>` before it is recorded (§6.5).
fn fetch_attachments(
    raw: &Value,
    fetcher: &mut dyn FileFetcher,
    blobs: &mut BTreeMap<String, Vec<u8>>,
) -> Vec<CommentAttachment> {
    let pending = raw
        .get("has_pending_attachments")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let Some(items) = raw.get("attachments").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let category = item
                .get("category")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let url = item.pointer("/file/url").and_then(Value::as_str);
            let mut attachment = CommentAttachment {
                index,
                category,
                blob_hash: None,
                size_bytes: None,
                missing: None,
            };
            match url {
                None if pending => {
                    attachment.missing = Some("upload still pending".to_owned());
                }
                None => {
                    attachment.missing =
                        Some("file URL absent from the fresh API response".to_owned());
                }
                Some(url) => match fetcher.fetch(url) {
                    Ok(bytes) => {
                        let hash = blake3::hash(&bytes).to_hex().as_str().to_owned();
                        attachment.size_bytes = Some(bytes.len() as u64);
                        blobs.entry(hash.clone()).or_insert(bytes);
                        attachment.blob_hash = Some(hash);
                    }
                    Err(error) => {
                        attachment.missing =
                            Some(format!("fetch failed: {error:#}").replace(url, "<file-url>"));
                    }
                },
            }
            attachment
        })
        .collect()
}

/// A parsed comment before reply chaining: the root of its discussion
/// is not yet known.
struct ParsedComment {
    claim: CommentClaim,
    /// Position in the fetched sequence; breaks `created_time` ties
    /// deterministically.
    order: usize,
}

fn parse_comment(
    raw: &Value,
    note_id: &str,
    page_id: &str,
    queried_id: &str,
    manifest: &Manifest,
) -> Result<ParsedComment> {
    if raw.get("object").and_then(Value::as_str) != Some("comment") {
        bail!("Notion comments response returned a non-comment object");
    }
    let comment_id = required_string(raw, "id")?;
    let discussion_id = required_string(raw, "discussion_id")?;
    let created_time = required_string(raw, "created_time")?;
    let author_id = raw
        .pointer("/created_by/id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .with_context(|| format!("Notion comment {comment_id} is missing its author id"))?;
    let author_name = raw
        .pointer("/created_by/name")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let rich_text = raw
        .get("rich_text")
        .and_then(Value::as_array)
        .with_context(|| format!("Notion comment {comment_id} is missing rich_text"))?;
    let mut body = String::new();
    for span in rich_text {
        if let Some(text) = span
            .get("plain_text")
            .and_then(Value::as_str)
            .or_else(|| span.pointer("/text/content").and_then(Value::as_str))
        {
            body.push_str(text);
        }
    }
    let parent = raw
        .get("parent")
        .context(format!("Notion comment {comment_id} is missing its parent"))?;
    let block_id = match parent.get("type").and_then(Value::as_str) {
        Some("page_id") => {
            let parent_page = required_string(parent, "page_id")?;
            if parent_page != page_id {
                bail!("Notion comment {comment_id} belongs to page {parent_page}, not {page_id}");
            }
            if queried_id != page_id {
                bail!(
                    "Notion comment {comment_id} is anchored to page {parent_page} but was returned by the comments query for {queried_id}"
                );
            }
            None
        }
        Some("block_id") => {
            let block = required_string(parent, "block_id")?;
            if block != queried_id {
                bail!(
                    "Notion comment {comment_id} is anchored to block {block} but was returned by the comments query for {queried_id}"
                );
            }
            match manifest.inventory.objects.get(&block) {
                Some(object) if object.kind == "block" => Some(block),
                _ => {
                    bail!("Notion comment {comment_id} is anchored to unknown block {block}");
                }
            }
        }
        _ => {
            bail!("Notion comment {comment_id} has an unknown parent type");
        }
    };
    let resolved = raw
        .get("resolved")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Ok(ParsedComment {
        claim: CommentClaim {
            comment_id,
            note_id: note_id.to_owned(),
            block_id,
            discussion_id,
            parent_comment_id: None,
            author_id,
            author_name,
            created_time,
            body,
            resolved,
            reported_attachment_count: raw
                .get("attachments")
                .and_then(Value::as_array)
                .map(Vec::len),
            has_pending_attachments: raw.get("has_pending_attachments").and_then(Value::as_bool),
            attachments: Vec::new(),
        },
        order: 0,
    })
}

/// Derive the reply chain and order claims deterministically: within
/// each discussion the earliest-created comment is the root and every
/// later comment chains to it; discussions appear in first-seen
/// order and comments within a discussion in creation order. A
/// repeated comment ID fails closed — the same comment imported twice
/// would fork its identity.
fn chain_replies(mut parsed: Vec<ParsedComment>) -> Result<Vec<CommentClaim>> {
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for (order, item) in parsed.iter_mut().enumerate() {
        item.order = order;
        if !seen.insert(item.claim.comment_id.clone()) {
            bail!("Notion comments repeat comment {}", item.claim.comment_id);
        }
    }
    // Stable by created_time: equal timestamps keep fetch order.
    parsed.sort_by(|a, b| a.claim.created_time.cmp(&b.claim.created_time));
    let mut roots: BTreeMap<String, String> = BTreeMap::new();
    for item in &mut parsed {
        match roots.get(&item.claim.discussion_id) {
            Some(root) => {
                item.claim.parent_comment_id = Some(root.clone());
            }
            None => {
                roots.insert(
                    item.claim.discussion_id.clone(),
                    item.claim.comment_id.clone(),
                );
            }
        }
    }
    // Restore first-seen discussion order with creation order inside
    // each discussion: sort by (discussion first-seen order,
    // created_time). The stable sort above already ordered by
    // created_time, so re-sorting by discussion first-seen index
    // keeps that inner order.
    let mut first_seen: BTreeMap<String, usize> = BTreeMap::new();
    for item in &parsed {
        first_seen
            .entry(item.claim.discussion_id.clone())
            .or_insert(item.order);
    }
    parsed.sort_by_key(|item| {
        first_seen
            .get(&item.claim.discussion_id)
            .copied()
            .unwrap_or(usize::MAX)
    });
    Ok(parsed.into_iter().map(|item| item.claim).collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::Inventory;
    use serde_json::json;

    fn raw_comment(id: &str, discussion: &str, created: &str) -> Value {
        json!({
            "object": "comment",
            "id": id,
            "parent": {"type": "page_id", "page_id": "page-1"},
            "discussion_id": discussion,
            "created_time": created,
            "created_by": {"object": "user", "id": "user-1", "name": "Ada"},
            "rich_text": [{"type": "text", "plain_text": "hi", "text": {"content": "hi"}}],
        })
    }

    fn empty_manifest() -> Manifest {
        Manifest::new(
            "workspace-1".into(),
            vec!["api".into()],
            crate::NOTION_API_VERSION.into(),
            Inventory::default(),
        )
        .unwrap()
    }

    #[test]
    fn test_comment_reports_attachment_state_without_retaining_urls() {
        let manifest = empty_manifest();
        let mut raw = raw_comment("c1", "d1", "2026-11-20T10:00:00Z");
        raw["attachments"] = json!([{
            "category": "image",
            "file": {"url": "https://example.invalid/temporary?opaque=not-persisted"}
        }]);
        raw["has_pending_attachments"] = json!(true);
        let claim = parse_comment(&raw, "note-1", "page-1", "page-1", &manifest)
            .unwrap()
            .claim;
        let serialized = serde_json::to_string(&claim).unwrap();
        assert_eq!(claim.reported_attachment_count, Some(1));
        assert_eq!(claim.has_pending_attachments, Some(true));
        assert!(!serialized.contains("not-persisted"));
        assert_eq!(
            serde_json::from_str::<CommentClaim>(&serialized).unwrap(),
            claim
        );
    }

    struct FakeFetcher {
        calls: Vec<String>,
    }

    impl FileFetcher for FakeFetcher {
        fn fetch(&mut self, url: &str) -> Result<Vec<u8>> {
            self.calls.push(url.to_owned());
            if url.contains("broken") {
                bail!("HTTP 403 from {url}");
            }
            Ok(if url.contains("same") {
                b"same bytes".to_vec()
            } else {
                url.as_bytes().to_vec()
            })
        }
    }

    fn collect_with(
        raw: &Value,
        fetcher: Option<&mut dyn FileFetcher>,
    ) -> (CommentClaim, BTreeMap<String, Vec<u8>>) {
        let manifest = empty_manifest();
        let mut parsed = Vec::new();
        let mut blobs = BTreeMap::new();
        collect_comments(
            &mut parsed,
            &[json!({"results": [raw.clone()]})],
            "note-1",
            "page-1",
            "page-1",
            &manifest,
            &mut Acquisition {
                fetcher,
                blobs: &mut blobs,
            },
        )
        .unwrap();
        (parsed.remove(0).claim, blobs)
    }

    #[test]
    fn attachments_are_fetched_as_blobs_without_keeping_urls() {
        let mut raw = raw_comment("c1", "d1", "2026-11-20T10:00:00Z");
        raw["attachments"] = json!([
            {"category": "image", "file": {"url": "https://files.invalid/same-1?sig=secret-a"}},
            {"category": "image", "file": {"url": "https://files.invalid/same-2?sig=secret-b"}},
            {"file": {"url": "https://files.invalid/other?sig=secret-c"}},
        ]);
        let mut fetcher = FakeFetcher { calls: Vec::new() };
        let (claim, blobs) = collect_with(&raw, Some(&mut fetcher as &mut dyn FileFetcher));
        assert_eq!(fetcher.calls.len(), 3);
        assert_eq!(claim.reported_attachment_count, Some(3));
        let same = blake3::hash(b"same bytes").to_hex().as_str().to_owned();
        assert_eq!(claim.attachments.len(), 3);
        assert_eq!(
            claim.attachments[0].blob_hash.as_deref(),
            Some(same.as_str())
        );
        assert_eq!(claim.attachments[0].size_bytes, Some(10));
        assert_eq!(claim.attachments[0].category.as_deref(), Some("image"));
        assert_eq!(
            claim.attachments[1].blob_hash.as_deref(),
            Some(same.as_str())
        );
        assert_eq!(claim.attachments[2].category, None);
        assert_eq!(claim.attachments[2].index, 2);
        assert!(claim.attachments.iter().all(|a| a.missing.is_none()));
        assert_eq!(blobs.len(), 2, "identical bytes share one blob");
        let serialized = serde_json::to_string(&claim).unwrap();
        assert!(!serialized.contains("secret"));
        assert!(!serialized.contains("files.invalid"));
        assert_eq!(
            serde_json::from_str::<CommentClaim>(&serialized).unwrap(),
            claim
        );
    }

    #[test]
    fn unavailable_attachments_are_recorded_as_missing_with_url_removed() {
        let mut raw = raw_comment("c1", "d1", "2026-11-20T10:00:00Z");
        raw["attachments"] = json!([
            {"category": "file", "file": {"url": "https://files.invalid/broken?sig=secret"}},
            {"category": "image"},
        ]);
        let mut fetcher = FakeFetcher { calls: Vec::new() };
        let (claim, blobs) = collect_with(&raw, Some(&mut fetcher as &mut dyn FileFetcher));
        assert!(blobs.is_empty());
        let failed = claim.attachments[0].missing.as_deref().unwrap();
        assert!(failed.starts_with("fetch failed: HTTP 403 from <file-url>"));
        assert!(!failed.contains("secret"));
        assert_eq!(claim.attachments[0].blob_hash, None);
        assert_eq!(
            claim.attachments[1].missing.as_deref(),
            Some("file URL absent from the fresh API response")
        );

        raw["has_pending_attachments"] = json!(true);
        let (pending, _) = collect_with(&raw, Some(&mut fetcher as &mut dyn FileFetcher));
        assert_eq!(
            pending.attachments[1].missing.as_deref(),
            Some("upload still pending")
        );
    }

    #[test]
    fn without_a_fetcher_attachments_are_only_counted() {
        let mut raw = raw_comment("c1", "d1", "2026-11-20T10:00:00Z");
        raw["attachments"] = json!([{"file": {"url": "https://files.invalid/x"}}]);
        let (claim, blobs) = collect_with(&raw, None);
        assert_eq!(claim.reported_attachment_count, Some(1));
        assert!(claim.attachments.is_empty());
        assert!(blobs.is_empty());
        let json = serde_json::to_value(&claim).unwrap();
        assert!(json.get("attachments").is_none());
    }

    #[test]
    fn test_comment_distinguishes_no_attachments_from_unreported_state() {
        let manifest = empty_manifest();
        let mut raw = raw_comment("c1", "d1", "2026-11-20T10:00:00Z");
        let older = parse_comment(&raw, "note-1", "page-1", "page-1", &manifest)
            .unwrap()
            .claim;
        let older_json = serde_json::to_value(&older).unwrap();
        assert!(older_json.get("reported_attachment_count").is_none());
        assert!(older_json.get("has_pending_attachments").is_none());
        assert_eq!(
            serde_json::from_value::<CommentClaim>(older_json).unwrap(),
            older
        );

        raw["attachments"] = json!([]);
        raw["has_pending_attachments"] = json!(false);
        let explicit = parse_comment(&raw, "note-1", "page-1", "page-1", &manifest)
            .unwrap()
            .claim;
        assert_eq!(explicit.reported_attachment_count, Some(0));
        assert_eq!(explicit.has_pending_attachments, Some(false));
    }

    #[test]
    fn replies_chain_to_the_earliest_comment_in_the_discussion() {
        let manifest = empty_manifest();
        let later = parse_comment(
            &raw_comment("c-later", "d1", "2026-11-20T10:05:00Z"),
            "note-1",
            "page-1",
            "page-1",
            &manifest,
        )
        .unwrap();
        let root = parse_comment(
            &raw_comment("c-root", "d1", "2026-11-20T10:00:00Z"),
            "note-1",
            "page-1",
            "page-1",
            &manifest,
        )
        .unwrap();
        let claims = chain_replies(vec![later, root]).unwrap();
        assert_eq!(claims.len(), 2);
        assert_eq!(claims[0].comment_id, "c-root");
        assert_eq!(claims[0].parent_comment_id, None);
        assert_eq!(claims[1].comment_id, "c-later");
        assert_eq!(claims[1].parent_comment_id.as_deref(), Some("c-root"));
    }

    #[test]
    fn comments_fail_closed_on_missing_author_unknown_block_and_duplicates() {
        let manifest = empty_manifest();
        let mut no_author = raw_comment("c1", "d1", "2026-11-20T10:00:00Z");
        no_author["created_by"] = json!({"object": "user", "name": "Ada"});
        assert!(parse_comment(&no_author, "note-1", "page-1", "page-1", &manifest).is_err());
        let mut foreign_page = raw_comment("c1", "d1", "2026-11-20T10:00:00Z");
        foreign_page["parent"] = json!({"type": "page_id", "page_id": "page-2"});
        assert!(parse_comment(&foreign_page, "note-1", "page-1", "page-1", &manifest).is_err());
        let mut unknown_block = raw_comment("c1", "d1", "2026-11-20T10:00:00Z");
        unknown_block["parent"] = json!({"type": "block_id", "block_id": "block-missing"});
        assert!(
            parse_comment(
                &unknown_block,
                "note-1",
                "page-1",
                "block-missing",
                &manifest
            )
            .is_err()
        );
        let mut not_a_comment = raw_comment("c1", "d1", "2026-11-20T10:00:00Z");
        not_a_comment["object"] = json!("page");
        assert!(parse_comment(&not_a_comment, "note-1", "page-1", "page-1", &manifest).is_err());
        // A comment returned by the query for a different anchor than
        // its own fails closed (#22222): per-ID acquisition must not
        // let one ID's response carry another anchor's comments.
        let page_comment = raw_comment("c1", "d1", "2026-11-20T10:00:00Z");
        assert!(parse_comment(&page_comment, "note-1", "page-1", "block-1", &manifest).is_err());
        let first = parse_comment(
            &raw_comment("c1", "d1", "2026-11-20T10:00:00Z"),
            "note-1",
            "page-1",
            "page-1",
            &manifest,
        )
        .unwrap();
        let second = parse_comment(
            &raw_comment("c1", "d1", "2026-11-20T10:01:00Z"),
            "note-1",
            "page-1",
            "page-1",
            &manifest,
        )
        .unwrap();
        assert!(chain_replies(vec![first, second]).is_err());
    }
}
