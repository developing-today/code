//! The gallery read surface over a program registry (#10003; v3 design
//! `doc/2026-11-14T13-33-00Z_design_id_program_ecosystem_v3/`, G1, G3, G7).
//!
//! A [`Gallery`] is a [`Registry`] plus a full-text [`SearchIndex`] over the
//! records' signed discovery metadata (name, description, categories,
//! author key). The index is a cache, not a source: [`SearchIndex::rebuild`]
//! recreates it from registry records at any time, and it holds nothing a
//! record does not (G3). List and fetch are the registry's own operations,
//! unchanged (G1).
//!
//! Search order is deterministic and documented (G3): records whose name
//! equals the query come first, then records with a category equal to a
//! query word, then everything else; within each group the most recent
//! version comes first, then name, author and content hash break ties.
//! There is no engagement ranking.
//!
//! What the gallery lists is its operator's admission (G6,
//! [`crate::program_gallery_admission`]): list, fetch, search and author
//! pages show only records the admission state lists, and every removal,
//! refusal and reinstatement goes on the public transparency list. A
//! removed record keeps its bundle file here and keeps verifying elsewhere.

use std::collections::{BTreeMap, BTreeSet};

use crate::program_bundle::{BundleManifest, BundleRecord, ProgramBundle, ProgramIdentity};
use crate::program_gallery_admission::{
    Admission, AdmissionConfig, AdmissionError, MAX_TOMBSTONES_FILE_BYTES, ProgramTombstone,
    ReasonClass, SignedProgramTombstone, TOMBSTONES_FILE, TombstoneError, TombstoneRole,
    TombstoneSet, TransparencyEntry,
};
use crate::program_gallery_operator::{
    AuthorPage, OPERATOR_DIR, OperatorData, OperatorError, OperatorOverlay, SignedCollection,
    check_author_key,
};
use crate::program_registry::{AdmissionPolicy, ListQuery, Registry, RegistryError};

/// Most results one search returns, whatever the caller asks for.
pub const MAX_SEARCH_RESULTS: usize = 200;

/// Longest query text, in bytes.
pub const MAX_QUERY_BYTES: usize = 512;

/// One search request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchQuery {
    /// Free text. Every word must appear in the record's name, description,
    /// categories or author key; empty text matches every record.
    pub text: String,
    /// Only records whose signed categories include this one.
    pub category: Option<String>,
    /// Most results wanted; capped at [`MAX_SEARCH_RESULTS`].
    pub limit: Option<usize>,
}

/// Why a search was refused.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SearchError {
    /// The query text is longer than [`MAX_QUERY_BYTES`].
    #[error("the query is {0} bytes; the limit is {MAX_QUERY_BYTES}")]
    QueryTooLong(usize),
}

#[derive(Clone, Debug)]
struct Indexed {
    record: BundleRecord,
    manifest: BundleManifest,
    text: String,
}

/// A rebuildable full-text index over verified records' discovery metadata.
#[derive(Clone, Debug, Default)]
pub struct SearchIndex {
    entries: BTreeMap<String, Indexed>,
}

impl SearchIndex {
    /// An index of `records`. A record that does not verify is left out: it
    /// is not a record anyone may serve (v2 §1).
    #[must_use]
    pub fn rebuild(records: impl IntoIterator<Item = BundleRecord>) -> Self {
        let mut index = Self::default();
        for record in records {
            index.insert(record);
        }
        index
    }

    /// Index one record, replacing any with the same content hash. Returns
    /// whether it verified and was indexed.
    pub fn insert(&mut self, record: BundleRecord) -> bool {
        let Ok(manifest) = record.verify() else {
            return false;
        };
        let text = searchable_text(&manifest);
        self.entries.insert(
            manifest.content_hash.clone(),
            Indexed {
                record,
                manifest,
                text,
            },
        );
        true
    }

    /// Drop the record with this content hash, if indexed.
    pub fn remove(&mut self, content_hash: &str) {
        self.entries.remove(content_hash);
    }

    /// How many records are indexed.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether nothing is indexed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The records matching `query`, in the documented order.
    ///
    /// # Errors
    ///
    /// The query text is too long.
    pub fn search(&self, query: &SearchQuery) -> Result<Vec<BundleRecord>, SearchError> {
        if query.text.len() > MAX_QUERY_BYTES {
            return Err(SearchError::QueryTooLong(query.text.len()));
        }
        let words = words(&query.text);
        let phrase = words.join(" ");
        let mut hits: Vec<(Rank, &Indexed)> = self
            .entries
            .values()
            .filter(|entry| {
                query
                    .category
                    .as_ref()
                    .is_none_or(|wanted| entry.manifest.categories.contains(wanted))
            })
            .filter(|entry| words.iter().all(|word| entry.text.contains(word.as_str())))
            .map(|entry| (rank(&entry.manifest, &phrase, &words), entry))
            .collect();
        hits.sort_by(|(a, _), (b, _)| a.cmp(b));
        let limit = query
            .limit
            .unwrap_or(MAX_SEARCH_RESULTS)
            .min(MAX_SEARCH_RESULTS);
        Ok(hits
            .into_iter()
            .take(limit)
            .map(|(_, entry)| entry.record.clone())
            .collect())
    }
}

/// A sort key: smaller sorts first.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    /// 0 for an exact-name match, 1 otherwise.
    exact_name: u8,
    /// 0 for a category match, 1 otherwise.
    category: u8,
    /// The version, reversed so the most recent sorts first.
    newest: std::cmp::Reverse<u64>,
    name: String,
    author: String,
    content_hash: String,
}

fn rank(manifest: &BundleManifest, phrase: &str, words: &[String]) -> Rank {
    let exact_name = !phrase.is_empty() && manifest.name.to_lowercase() == phrase;
    let category = manifest
        .categories
        .iter()
        .any(|category| words.iter().any(|word| word == category));
    Rank {
        exact_name: u8::from(!exact_name),
        category: u8::from(!category),
        newest: std::cmp::Reverse(manifest.version),
        name: manifest.name.clone(),
        author: manifest.author.clone(),
        content_hash: manifest.content_hash.clone(),
    }
}

/// The lower-cased words of `text`: runs of letters, digits and `-`.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '-'))
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn searchable_text(manifest: &BundleManifest) -> String {
    let mut text = manifest.name.to_lowercase();
    if let Some(description) = &manifest.description {
        text.push('\n');
        text.push_str(&description.to_lowercase());
    }
    for category in &manifest.categories {
        text.push('\n');
        text.push_str(category);
    }
    text.push('\n');
    text.push_str(&manifest.author);
    text
}

/// A registry with its search index kept in step.
#[derive(Debug)]
pub struct Gallery {
    registry: Registry,
    index: SearchIndex,
    operator: OperatorData,
    admission: Admission,
    tombstones: TombstoneSet,
    tombstone_log_lines: usize,
    tombstone_log_bytes: u64,
    dir: Option<std::path::PathBuf>,
}

impl Gallery {
    /// Serve `registry`, indexing every record it lists, with no operator
    /// data and nothing kept on disk beyond what the registry keeps.
    #[must_use]
    pub fn new(registry: Registry) -> Self {
        let index = SearchIndex::rebuild(registry.list(&ListQuery::default()));
        Self {
            registry,
            index,
            operator: OperatorData::default(),
            admission: Admission::default(),
            tombstones: TombstoneSet::default(),
            tombstone_log_lines: 0,
            tombstone_log_bytes: 0,
            dir: None,
        }
    }

    /// Open the gallery stored in `dir`: its bundles (verified as
    /// [`Registry::open_dir`] does), its operator data (verified as
    /// [`OperatorData::load`] does), its admission state (checked as
    /// [`Admission::load`] does), and its signed tombstones (re-verified
    /// fail-closed as [`TombstoneSet::load`] does).
    ///
    /// # Errors
    ///
    /// The registry, operator data, admission state, or tombstones do not load
    /// or fail verification.
    pub fn open_dir(
        dir: impl Into<std::path::PathBuf>,
        policy: impl AdmissionPolicy + 'static,
    ) -> anyhow::Result<Self> {
        let dir = dir.into();
        let operator_dir = dir.join(OPERATOR_DIR);
        let registry = Registry::open_dir(&dir, policy)?;
        let operator = OperatorData::load(&dir)?;
        let admission = Admission::load(&operator_dir)?;
        let (tombstones, stats) = TombstoneSet::load_with_stats(
            &operator_dir,
            &admission.config().trusted_tombstone_keys,
        )?;
        let mut gallery = Self::new(registry);
        gallery.operator = operator;
        gallery.admission = admission;
        gallery.tombstones = tombstones;
        gallery.tombstone_log_lines = stats.non_empty_lines;
        gallery.tombstone_log_bytes = stats.file_bytes;
        gallery.dir = Some(dir);
        gallery.rebuild_index();
        Ok(gallery)
    }

    /// Serve `registry` under this admission state, with no operator data
    /// and nothing kept on disk beyond what the registry keeps.
    #[must_use]
    pub fn with_admission(registry: Registry, admission: Admission) -> Self {
        let mut gallery = Self::new(registry);
        gallery.admission = admission;
        gallery.rebuild_index();
        gallery
    }

    /// Every record `author` published here, addressed by the key alone
    /// (G5), with the operator's tags for that author kept apart.
    ///
    /// # Errors
    ///
    /// `author` is not a key in canonical form.
    pub fn author_page(&self, author: &str) -> Result<AuthorPage, OperatorError> {
        check_author_key(author)?;
        Ok(AuthorPage {
            author: author.to_owned(),
            records: self.list(&ListQuery {
                author: Some(author.to_owned()),
                name: None,
            }),
            operator_tags: self
                .operator
                .overlay
                .authors
                .get(author)
                .cloned()
                .unwrap_or_default(),
        })
    }

    /// Every featured collection, ordered by operator key then name.
    pub fn collections(&self) -> impl Iterator<Item = &SignedCollection> {
        self.operator.collections.values()
    }

    /// One operator's collection by name.
    #[must_use]
    pub fn collection(&self, operator: &str, name: &str) -> Option<&SignedCollection> {
        self.operator
            .collections
            .get(&(operator.to_owned(), name.to_owned()))
    }

    /// Feature a collection (G4), keeping the higher revision, and store it
    /// when the gallery has a directory. Returns whether it was kept.
    ///
    /// # Errors
    ///
    /// It does not verify, or it cannot be stored.
    pub fn feature(&mut self, signed: &SignedCollection) -> Result<bool, OperatorError> {
        let kept = self.operator.insert_collection(signed.clone())?;
        if kept && let Some(dir) = &self.dir {
            OperatorData::save_collection(dir, signed)?;
        }
        Ok(kept)
    }

    /// The operator's tags (G2).
    #[must_use]
    pub const fn overlay(&self) -> &OperatorOverlay {
        &self.operator.overlay
    }

    /// Replace the operator's tags, storing them when the gallery has a
    /// directory.
    ///
    /// # Errors
    ///
    /// They do not check, or they cannot be stored.
    pub fn set_overlay(&mut self, overlay: OperatorOverlay) -> Result<(), OperatorError> {
        overlay.check()?;
        if let Some(dir) = &self.dir {
            OperatorData::save_overlay(dir, &overlay)?;
        }
        self.operator.overlay = overlay;
        Ok(())
    }

    /// The registry behind this gallery.
    #[must_use]
    pub const fn registry(&self) -> &Registry {
        &self.registry
    }

    /// The current search index.
    #[must_use]
    pub const fn index(&self) -> &SearchIndex {
        &self.index
    }

    /// Throw the index away and rebuild it from the listed records.
    pub fn rebuild_index(&mut self) {
        self.index = SearchIndex::rebuild(self.list(&ListQuery::default()));
    }

    /// Publish through the registry, and index the new record if the
    /// admission state lists it (under the reviewed posture it waits for
    /// [`Self::approve`]).
    ///
    /// # Errors
    ///
    /// Whatever [`Registry::publish`] refuses.
    pub fn publish(&mut self, bytes: &[u8]) -> Result<BundleRecord, RegistryError> {
        let bundle = ProgramBundle::decode(bytes)?;
        let identity = bundle.identity();
        if self.tombstones.is_identity_tombstoned(&identity) {
            return Err(RegistryError::Tombstoned(identity.content_hash));
        }
        let record = self.registry.publish(bytes)?;
        if record
            .verify()
            .is_ok_and(|manifest| self.is_listed_identity(&manifest.identity()))
        {
            self.index.insert(record.clone());
        }
        Ok(record)
    }

    /// Withdraw on the author's signed request and drop it from the index.
    ///
    /// # Errors
    ///
    /// Whatever [`Registry::unpublish`] refuses.
    pub fn unpublish(
        &mut self,
        content_hash: &str,
        signature: &str,
    ) -> Result<BundleRecord, RegistryError> {
        let record = self.registry.unpublish(content_hash, signature)?;
        self.index.remove(content_hash);
        Ok(record)
    }

    /// Stop listing a record here, on the operator's authority, and write
    /// the removal to the transparency list (G6). The bundle file stays,
    /// so [`Self::reinstate`] can reverse it.
    ///
    /// # Errors
    ///
    /// No such bundle is held or listed, the note is too long, or the list
    /// cannot be stored.
    pub fn remove(
        &mut self,
        content_hash: &str,
        reason: ReasonClass,
        at: u64,
        note: Option<String>,
    ) -> Result<TransparencyEntry, AdmissionError> {
        let (_, identity) = self.held(content_hash)?;
        if self.tombstones.is_identity_tombstoned(&identity) {
            return Err(AdmissionError::Tombstoned(content_hash.to_owned()));
        }
        let operator_dir = self.operator_dir();
        let entry = self
            .admission
            .remove(identity, reason, at, note, operator_dir.as_deref())?;
        self.index.remove(content_hash);
        Ok(entry)
    }

    /// Refuse a record that waits for review, and write the refusal to the
    /// transparency list.
    ///
    /// # Errors
    ///
    /// No such bundle is held or pending, the note is too long, or the list
    /// cannot be stored.
    pub fn refuse(
        &mut self,
        content_hash: &str,
        reason: ReasonClass,
        at: u64,
        note: Option<String>,
    ) -> Result<TransparencyEntry, AdmissionError> {
        let (_, identity) = self.held(content_hash)?;
        if self.tombstones.is_identity_tombstoned(&identity) {
            return Err(AdmissionError::Tombstoned(content_hash.to_owned()));
        }
        let operator_dir = self.operator_dir();
        self.admission
            .refuse(identity, reason, at, note, operator_dir.as_deref())
    }

    /// Reverse a removal or refusal (an appeal upheld, or a mistake), write
    /// that to the transparency list, and list the record again.
    ///
    /// # Errors
    ///
    /// The record is not removed or refused, the note is too long, or the
    /// list cannot be stored.
    pub fn reinstate(
        &mut self,
        content_hash: &str,
        at: u64,
        note: Option<String>,
    ) -> Result<TransparencyEntry, AdmissionError> {
        if self.tombstone_for_hash(content_hash).is_some() {
            return Err(AdmissionError::Tombstoned(content_hash.to_owned()));
        }
        let operator_dir = self.operator_dir();
        let entry = self
            .admission
            .reinstate(content_hash, at, note, operator_dir.as_deref())?;
        if let Some((record, _)) = self.registry.get(content_hash) {
            self.index.insert(record);
        }
        Ok(entry)
    }

    /// List a record that waits for review.
    ///
    /// # Errors
    ///
    /// No such bundle is held or pending, the record is tombstoned, or the
    /// approval cannot be stored.
    pub fn approve(&mut self, content_hash: &str) -> Result<BundleRecord, AdmissionError> {
        let (record, identity) = self.held(content_hash)?;
        if self.tombstones.is_identity_tombstoned(&identity) {
            return Err(AdmissionError::Tombstoned(content_hash.to_owned()));
        }
        let operator_dir = self.operator_dir();
        self.admission
            .approve(content_hash, operator_dir.as_deref())?;
        self.index.insert(record.clone());
        Ok(record)
    }

    /// The records waiting for review, in list order (excluding tombstoned records).
    #[must_use]
    pub fn pending(&self) -> Vec<BundleRecord> {
        self.registry.list_where(&ListQuery::default(), |manifest| {
            !self.tombstones.is_identity_tombstoned(&manifest.identity())
                && self.admission.is_pending(&manifest.content_hash)
        })
    }

    /// The admission state: configuration, approvals and the public list.
    #[must_use]
    pub const fn admission(&self) -> &Admission {
        &self.admission
    }

    /// Change the admission configuration (posture, stated response times, and
    /// trusted operator tombstone keys), storing it when the gallery has a
    /// directory. What is listed changes at once.
    ///
    /// Refuses removing a key from `trusted_tombstone_keys` while it backs an
    /// active [`TombstoneRole::Operator`] tombstone in this gallery, preserving
    /// terminal takedowns and guaranteeing `Gallery::open_dir` stays loadable
    /// without memory/disk split-brain.
    ///
    /// # Errors
    ///
    /// The configuration is invalid, removes a trusted key backing an active
    /// operator tombstone, or cannot be stored.
    pub fn set_admission_config(&mut self, config: AdmissionConfig) -> Result<(), AdmissionError> {
        config.validate()?;
        if let Some(key) = self
            .tombstones
            .first_untrusted_active_operator_key(&config.trusted_tombstone_keys)
        {
            return Err(AdmissionError::Data(format!(
                "cannot revoke trusted_tombstone_keys entry {key} while it backs an active operator tombstone"
            )));
        }
        let removed_trusted_key = self
            .admission
            .config()
            .trusted_tombstone_keys
            .iter()
            .any(|k| !config.trusted_tombstone_keys.contains(k));
        let operator_dir = self.operator_dir();
        if removed_trusted_key
            && let Some(dir) = operator_dir.as_deref()
            && dir.join(TOMBSTONES_FILE).is_file()
        {
            // Compact before narrowing trusted_tombstone_keys so superseded
            // Operator lines from a dual-role Operator->Author downgrade are
            // removed before replay (PROBE_3b).
            let bytes = self
                .tombstones
                .save_with_bytes(dir)
                .map_err(|e| AdmissionError::Storage(e.to_string()))?;
            self.tombstone_log_lines = self.tombstones.len();
            self.tombstone_log_bytes = bytes;
        }
        self.admission.set_config(config, operator_dir.as_deref())?;
        self.rebuild_index();
        Ok(())
    }

    /// The removal or refusal that keeps this record unlisted here, if any.
    #[must_use]
    pub fn unlisted_by(&self, content_hash: &str) -> Option<&TransparencyEntry> {
        self.admission
            .list()
            .latest(content_hash)
            .filter(|entry| entry.hides())
    }

    /// The operator keys trusted to sign `TombstoneRole::Operator` tombstones.
    #[must_use]
    pub const fn trusted_tombstone_keys(&self) -> &BTreeSet<String> {
        &self.admission.config().trusted_tombstone_keys
    }

    /// The verified tombstone set held by this gallery.
    #[must_use]
    pub const fn tombstones(&self) -> &TombstoneSet {
        &self.tombstones
    }

    /// Whether a trusted operator tombstone or an identity-matching author
    /// tombstone covers `id`.
    #[must_use]
    pub fn is_identity_tombstoned(&self, id: &ProgramIdentity) -> bool {
        self.tombstones.is_identity_tombstoned(id)
    }

    /// The authoritative tombstone covering `id`, if any.
    #[must_use]
    pub fn tombstone_for_identity(&self, id: &ProgramIdentity) -> Option<&SignedProgramTombstone> {
        self.tombstones.tombstone_for_identity(id)
    }

    /// The authoritative tombstone covering `content_hash`: checks the held
    /// bundle's full [`ProgramIdentity`] if held, else the latest transparency
    /// entry's identity if recorded, else only trusted
    /// [`TombstoneRole::Operator`] tombstones.
    #[must_use]
    pub fn tombstone_for_hash(&self, content_hash: &str) -> Option<&SignedProgramTombstone> {
        if let Some((_, identity)) = self.registry.get(content_hash) {
            return self.tombstones.tombstone_for_identity(&identity);
        }
        if let Some(entry) = self.admission.list().latest(content_hash) {
            return self.tombstones.tombstone_for_identity(&entry.record);
        }
        self.tombstones.operator_tombstone_for(content_hash)
    }

    fn check_author_identity_against_registry(
        &self,
        parsed: &ProgramTombstone,
    ) -> Result<(), TombstoneError> {
        if parsed.role == TombstoneRole::Author
            && let Some((_, held_id)) = self.registry.get(&parsed.record.content_hash)
            && held_id != parsed.record
        {
            return Err(TombstoneError::IdentityMismatch {
                content_hash: parsed.record.content_hash.clone(),
            });
        }
        Ok(())
    }

    /// Verify and apply one signed tombstone, persisting durably to
    /// `operator/tombstones.jsonl` when backed by a directory (using single-line
    /// append with periodic compaction) and evicting matching records from the
    /// search index.
    ///
    /// # Errors
    ///
    /// Fails if verification, operator authorization, held-bundle identity
    /// matching, equivocation checks, capacity checks, or storage fail.
    pub fn apply_tombstone(
        &mut self,
        signed: SignedProgramTombstone,
    ) -> Result<bool, TombstoneError> {
        let operator_dir = self.operator_dir();
        self.apply_tombstone_with_persist(signed, |set, log_lines, log_bytes, entry| {
            let Some(dir) = operator_dir.as_deref() else {
                return Ok((log_lines, log_bytes));
            };
            let compact = log_lines >= set.len().saturating_mul(2).max(128)
                || log_bytes >= MAX_TOMBSTONES_FILE_BYTES;
            if compact {
                let bytes = set.save_with_bytes(dir)?;
                Ok((set.len(), bytes))
            } else if let Some(bytes) =
                TombstoneSet::append_one_within_limit(dir, entry, MAX_TOMBSTONES_FILE_BYTES)?
            {
                Ok((log_lines.saturating_add(1), bytes))
            } else {
                // Appending would exceed MAX_TOMBSTONES_FILE_BYTES (e.g.
                // externally whitespace-padded file, PROBE_2d): compact instead.
                let bytes = set.save_with_bytes(dir)?;
                Ok((set.len(), bytes))
            }
        })
    }

    fn apply_tombstone_with_persist(
        &mut self,
        signed: SignedProgramTombstone,
        persist: impl FnOnce(
            &TombstoneSet,
            usize,
            u64,
            &SignedProgramTombstone,
        ) -> Result<(usize, u64), TombstoneError>,
    ) -> Result<bool, TombstoneError> {
        let trusted = self.admission.config().trusted_tombstone_keys.clone();
        let parsed = signed.verify_authorized(&trusted)?;
        self.check_author_identity_against_registry(&parsed)?;
        let role = parsed.role;
        let record = parsed.record.clone();
        let Some(undo) = self
            .tombstones
            .apply_parsed_staged(signed.clone(), parsed, &trusted)?
        else {
            return Ok(false);
        };
        match persist(
            &self.tombstones,
            self.tombstone_log_lines,
            self.tombstone_log_bytes,
            &signed,
        ) {
            Ok((next_lines, next_bytes)) => {
                self.tombstone_log_lines = next_lines;
                self.tombstone_log_bytes = next_bytes;
                if role == TombstoneRole::Operator
                    || self
                        .registry
                        .get(&record.content_hash)
                        .is_some_and(|(_, id)| id == record)
                {
                    self.index.remove(&record.content_hash);
                }
                Ok(true)
            }
            Err(err) => {
                self.tombstones.rollback(undo);
                Err(err)
            }
        }
    }

    /// Merge tombstones from another gallery/node into this one (CRDT join),
    /// skipping valid author tombstones whose `content_hash` conflicts with a
    /// held bundle's different [`ProgramIdentity`] (legal via fork) and
    /// skipping capacity-exceeding unheld author tombstones at the author quota
    /// so they cannot poison replication of urgent trusted operator tombstones
    /// (`PROBE_2a`). Trusted operator entries are applied before author entries.
    /// Persists atomically and rebuilds the index when changed.
    ///
    /// # Errors
    ///
    /// Fails atomically if any entry fails verification, operator
    /// authorization, equivocation checks, capacity checks (other than unheld
    /// author tombstones at author quota), or storage.
    pub fn sync_tombstones(&mut self, other: &TombstoneSet) -> Result<usize, TombstoneError> {
        self.sync_tombstones_with_caps(
            other,
            crate::program_gallery_admission::MAX_TOMBSTONES,
            crate::program_gallery_admission::MAX_AUTHOR_TOMBSTONES,
        )
    }

    fn sync_tombstones_with_caps(
        &mut self,
        other: &TombstoneSet,
        max_entries: usize,
        max_author_entries: usize,
    ) -> Result<usize, TombstoneError> {
        let trusted = self.admission.config().trusted_tombstone_keys.clone();
        let mut operator_entries = Vec::new();
        let mut author_entries = Vec::new();
        for signed in other.iter() {
            let parsed = signed.verify_authorized(&trusted)?;
            if parsed.role == TombstoneRole::Operator {
                operator_entries.push((signed, parsed));
            } else {
                if let Err(TombstoneError::IdentityMismatch { .. }) =
                    self.check_author_identity_against_registry(&parsed)
                {
                    continue;
                }
                author_entries.push((signed, parsed));
            }
        }
        let mut next = self.tombstones.clone();
        let mut changed = 0_usize;
        for (signed, parsed) in operator_entries {
            if next
                .apply_parsed_staged_with_caps(
                    signed.clone(),
                    parsed,
                    &trusted,
                    max_entries,
                    max_author_entries,
                )?
                .is_some()
            {
                changed = changed.saturating_add(1);
            }
        }
        for (signed, parsed) in author_entries {
            let is_held = self.registry.get(&parsed.record.content_hash).is_some();
            match next.apply_parsed_staged_with_caps(
                signed.clone(),
                parsed,
                &trusted,
                max_entries,
                max_author_entries,
            ) {
                Ok(Some(_)) => changed = changed.saturating_add(1),
                Ok(None) => {}
                Err(TombstoneError::Capacity) if !is_held => continue,
                Err(err) => return Err(err),
            }
        }
        if changed > 0 {
            let mut next_bytes = self.tombstone_log_bytes;
            if let Some(dir) = self.operator_dir() {
                next_bytes = next.save_with_bytes(&dir)?;
            }
            self.tombstones = next;
            self.tombstone_log_lines = self.tombstones.len();
            self.tombstone_log_bytes = next_bytes;
            self.rebuild_index();
        }
        Ok(changed)
    }

    fn is_listed_identity(&self, id: &ProgramIdentity) -> bool {
        !self.tombstones.is_identity_tombstoned(id) && self.admission.lists(&id.content_hash)
    }

    /// The listed records matching `query`: the registry's list operation,
    /// narrowed to what the admission state lists and not tombstoned.
    #[must_use]
    pub fn list(&self, query: &ListQuery) -> Vec<BundleRecord> {
        self.registry.list_where(query, |manifest| {
            self.is_listed_identity(&manifest.identity())
        })
    }

    /// Whether this gallery lists the record with `content_hash`: it holds the
    /// bundle, is not tombstoned, and the admission state lists it.
    #[must_use]
    pub fn lists(&self, content_hash: &str) -> bool {
        self.registry
            .get(content_hash)
            .is_some_and(|(_, id)| self.is_listed_identity(&id))
    }

    /// The registry's fetch operation, for listed non-tombstoned records only.
    #[must_use]
    pub fn fetch(&self, content_hash: &str) -> Option<Vec<u8>> {
        if !self.lists(content_hash) {
            return None;
        }
        self.registry.fetch(content_hash)
    }

    fn held(&self, content_hash: &str) -> Result<(BundleRecord, ProgramIdentity), AdmissionError> {
        self.registry
            .get(content_hash)
            .ok_or_else(|| AdmissionError::NotFound(content_hash.to_owned()))
    }

    fn operator_dir(&self) -> Option<std::path::PathBuf> {
        self.dir.as_ref().map(|dir| dir.join(OPERATOR_DIR))
    }

    /// Search the index (excluding any tombstoned records).
    ///
    /// # Errors
    ///
    /// The query text is too long.
    pub fn search(&self, query: &SearchQuery) -> Result<Vec<BundleRecord>, SearchError> {
        let mut hits = self.index.search(query)?;
        hits.retain(|record| {
            record
                .verify()
                .is_ok_and(|manifest| !self.tombstones.is_identity_tombstoned(&manifest.identity()))
        });
        Ok(hits)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use ed25519_dalek::SigningKey;

    use super::*;
    use crate::program_bundle::{ProgramBundle, ProgramSpec, export};
    use crate::program_gallery_operator::{OperatorOverlay, SignedCollection};
    use crate::program_registry::{AdmitAll, sign_unpublish};

    fn alice() -> SigningKey {
        SigningKey::from_bytes(&[1; 32])
    }

    fn bob() -> SigningKey {
        SigningKey::from_bytes(&[2; 32])
    }

    fn program(
        author: &SigningKey,
        name: &str,
        version: u64,
        description: &str,
        categories: &[&str],
    ) -> ProgramBundle {
        export(
            format!("{name} v{version}").into_bytes(),
            ProgramSpec {
                name,
                version,
                licence: None,
                description: Some(description),
                categories,
                http_fetch_sources: &[],
                level: None,
            },
            author,
        )
        .unwrap()
    }

    fn names(records: &[BundleRecord]) -> Vec<(String, u64)> {
        records
            .iter()
            .map(|record| {
                let manifest = record.verify().unwrap();
                (manifest.name, manifest.version)
            })
            .collect()
    }

    fn gallery() -> Gallery {
        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        for bundle in [
            program(&alice(), "chess", 1, "The classic board game.", &["board"]),
            program(
                &alice(),
                "chess",
                2,
                "The classic board game, faster.",
                &["board"],
            ),
            program(
                &bob(),
                "chess-puzzles",
                3,
                "Daily chess problems.",
                &["puzzle"],
            ),
            program(
                &bob(),
                "go",
                1,
                "Stones on a grid; a board classic.",
                &["board"],
            ),
            program(&alice(), "board", 1, "A blank board to draw on.", &["art"]),
            program(&bob(), "racer", 5, "Arcade driving.", &["arcade"]),
        ] {
            gallery.publish(&bundle.to_bytes()).unwrap();
        }
        gallery
    }

    fn search(gallery: &Gallery, text: &str) -> Vec<(String, u64)> {
        names(
            &gallery
                .search(&SearchQuery {
                    text: text.to_owned(),
                    ..SearchQuery::default()
                })
                .unwrap(),
        )
    }

    #[test]
    fn exact_name_comes_first_then_newest_version() {
        assert_eq!(
            search(&gallery(), "chess"),
            vec![
                ("chess".to_owned(), 2),
                ("chess".to_owned(), 1),
                ("chess-puzzles".to_owned(), 3),
            ]
        );
    }

    #[test]
    fn exact_name_then_category_match_then_the_rest() {
        assert_eq!(
            search(&gallery(), "Board"),
            vec![
                ("board".to_owned(), 1),
                ("chess".to_owned(), 2),
                ("chess".to_owned(), 1),
                ("go".to_owned(), 1),
            ],
            "the program named board, then the board category newest first"
        );
    }

    #[test]
    fn every_word_must_match_and_description_counts() {
        assert_eq!(
            search(&gallery(), "classic faster"),
            vec![("chess".to_owned(), 2)]
        );
        assert_eq!(search(&gallery(), "stones"), vec![("go".to_owned(), 1)]);
        assert_eq!(
            search(&gallery(), "nothing-like-this"),
            [] as [(String, u64); 0]
        );
    }

    #[test]
    fn empty_text_lists_everything_newest_first_and_the_limit_caps_it() {
        let gallery = gallery();
        let all = search(&gallery, "");
        assert_eq!(all.len(), 6);
        assert_eq!(all[0], ("racer".to_owned(), 5));
        let two = gallery
            .search(&SearchQuery {
                limit: Some(2),
                ..SearchQuery::default()
            })
            .unwrap();
        assert_eq!(names(&two), all[..2].to_vec());
    }

    #[test]
    fn a_category_filter_keeps_only_that_signed_category() {
        let gallery = gallery();
        let board = gallery
            .search(&SearchQuery {
                category: Some("board".to_owned()),
                ..SearchQuery::default()
            })
            .unwrap();
        assert_eq!(
            names(&board),
            vec![
                ("chess".to_owned(), 2),
                ("chess".to_owned(), 1),
                ("go".to_owned(), 1),
            ]
        );
        let author = alice().verifying_key();
        let hex = crate::world_session::encode_hex(&author.to_bytes());
        assert_eq!(
            search(&gallery, &hex).len(),
            3,
            "the author key is searchable"
        );
    }

    #[test]
    fn the_order_does_not_depend_on_publish_order() {
        let records = gallery().list(&ListQuery::default());
        let forward = SearchIndex::rebuild(records.clone());
        let backward = SearchIndex::rebuild(records.into_iter().rev());
        for text in ["", "chess", "board", "classic"] {
            let query = SearchQuery {
                text: text.to_owned(),
                ..SearchQuery::default()
            };
            assert_eq!(
                forward.search(&query).unwrap(),
                backward.search(&query).unwrap()
            );
        }
    }

    #[test]
    fn the_index_rebuilds_from_records_alone_and_tracks_withdrawals() {
        let mut gallery = gallery();
        let before = search(&gallery, "board");
        gallery.rebuild_index();
        assert_eq!(search(&gallery, "board"), before);
        let rebuilt = SearchIndex::rebuild(gallery.list(&ListQuery::default()));
        assert_eq!(rebuilt.len(), gallery.index().len());

        let go = gallery
            .list(&ListQuery {
                author: None,
                name: Some("go".to_owned()),
            })
            .remove(0);
        let hash = go.verify().unwrap().content_hash;
        gallery
            .unpublish(&hash, &sign_unpublish(&hash, &bob()))
            .unwrap();
        assert_eq!(search(&gallery, "stones"), [] as [(String, u64); 0]);
        let racer = gallery
            .list(&ListQuery {
                author: None,
                name: Some("racer".to_owned()),
            })
            .remove(0)
            .verify()
            .unwrap()
            .content_hash;
        gallery.remove(&racer, ReasonClass::Spam, 0, None).unwrap();
        assert_eq!(search(&gallery, "arcade"), [] as [(String, u64); 0]);
        assert_eq!(gallery.index().len(), 4);
    }

    #[test]
    fn an_unverifiable_record_is_never_indexed() {
        let record = program(&alice(), "chess", 1, "x", &[]).record();
        let forged = BundleRecord {
            manifest: record.manifest.replace("\"x\"", "\"y\""),
            ..record
        };
        let index = SearchIndex::rebuild([forged]);
        assert!(index.is_empty());
    }

    #[test]
    fn an_overlong_query_is_refused() {
        let error = gallery()
            .search(&SearchQuery {
                text: "a".repeat(MAX_QUERY_BYTES + 1),
                ..SearchQuery::default()
            })
            .unwrap_err();
        assert_eq!(error, SearchError::QueryTooLong(MAX_QUERY_BYTES + 1));
    }

    #[test]
    fn an_author_page_is_addressed_by_key_with_operator_tags_apart() {
        let mut gallery = gallery();
        let bob_key = crate::world_session::encode_hex(&bob().verifying_key().to_bytes());
        let mut overlay = OperatorOverlay::default();
        overlay
            .authors
            .insert(bob_key.clone(), vec!["prolific".to_owned()]);
        gallery.set_overlay(overlay).unwrap();
        let page = gallery.author_page(&bob_key).unwrap();
        assert_eq!(page.author, bob_key);
        assert_eq!(
            names(&page.records),
            vec![
                ("chess-puzzles".to_owned(), 3),
                ("go".to_owned(), 1),
                ("racer".to_owned(), 5),
            ]
        );
        assert_eq!(page.operator_tags, ["prolific"]);
        for record in &page.records {
            assert!(
                !record
                    .verify()
                    .unwrap()
                    .categories
                    .contains(&"prolific".to_owned()),
                "operator tags never enter signed categories"
            );
        }
        assert!(gallery.author_page("bob").is_err());
        let nobody = "ab".repeat(32);
        assert_eq!(
            gallery.author_page(&nobody).unwrap().records,
            [] as [BundleRecord; 0]
        );
    }

    #[test]
    fn a_directory_gallery_keeps_collections_and_overlay_across_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let operator = SigningKey::from_bytes(&[9; 32]);
        let chess = program(&alice(), "chess", 1, "Board game.", &["board"]);
        {
            let mut gallery = Gallery::open_dir(dir.path(), AdmitAll).unwrap();
            gallery.publish(&chess.to_bytes()).unwrap();
            let picks =
                SignedCollection::sign("picks", "Picks", 1, vec![chess.identity()], &operator)
                    .unwrap();
            assert!(gallery.feature(&picks).unwrap());
            let mut overlay = OperatorOverlay::default();
            overlay.programs.insert(
                chess.manifest().content_hash.clone(),
                vec!["classic".to_owned()],
            );
            gallery.set_overlay(overlay).unwrap();
        }
        let gallery = Gallery::open_dir(dir.path(), AdmitAll).unwrap();
        assert_eq!(gallery.list(&ListQuery::default()), vec![chess.record()]);
        let operator_key = crate::world_session::encode_hex(&operator.verifying_key().to_bytes());
        let picks = gallery.collection(&operator_key, "picks").unwrap();
        assert_eq!(picks.verify().unwrap().items, vec![chess.identity()]);
        assert_eq!(gallery.collections().count(), 1);
        assert_eq!(
            gallery.overlay().tags_for(&[chess.record()]),
            BTreeMap::from([(
                chess.manifest().content_hash.clone(),
                vec!["classic".to_owned()]
            )])
        );
    }

    #[test]
    fn a_removal_hides_the_record_here_only_and_reinstatement_restores_it() {
        use crate::program_gallery_admission::{AdmissionAction, AdmissionError};

        let dir = tempfile::tempdir().unwrap();
        let chess = program(&alice(), "chess", 1, "Board game.", &["board"]);
        let hash = chess.manifest().content_hash.clone();
        let key = crate::world_session::encode_hex(&alice().verifying_key().to_bytes());
        {
            let mut gallery = Gallery::open_dir(dir.path(), AdmitAll).unwrap();
            gallery.publish(&chess.to_bytes()).unwrap();
            let removed = gallery
                .remove(&hash, ReasonClass::Malware, 100, None)
                .unwrap();
            assert_eq!(removed.action, AdmissionAction::Removed);
            assert_eq!(removed.record, chess.identity());
            assert_eq!(gallery.list(&ListQuery::default()), [] as [BundleRecord; 0]);
            assert!(gallery.fetch(&hash).is_none());
            assert_eq!(search(&gallery, "board"), [] as [(String, u64); 0]);
            assert_eq!(
                gallery.author_page(&key).unwrap().records,
                [] as [BundleRecord; 0]
            );
            assert_eq!(gallery.unlisted_by(&hash), Some(&removed));
            assert_eq!(
                gallery.registry().fetch(&hash),
                Some(chess.to_bytes()),
                "removal binds this endpoint only; the bundle is kept"
            );
            gallery.publish(&chess.to_bytes()).unwrap();
            assert!(
                gallery.list(&ListQuery::default()).is_empty(),
                "republishing does not undo it"
            );
        }
        let mut gallery = Gallery::open_dir(dir.path(), AdmitAll).unwrap();
        assert!(
            gallery.fetch(&hash).is_none(),
            "the removal survives a restart"
        );
        assert_eq!(gallery.admission().list().len(), 1);
        let back = gallery
            .reinstate(&hash, 200, Some("appeal upheld".to_owned()))
            .unwrap();
        assert_eq!(back.reverses, Some(1));
        assert_eq!(gallery.list(&ListQuery::default()), vec![chess.record()]);
        assert_eq!(search(&gallery, "board"), vec![("chess".to_owned(), 1)]);
        assert!(gallery.unlisted_by(&hash).is_none());
        assert_eq!(
            gallery.remove(&"0".repeat(64), ReasonClass::Spam, 0, None),
            Err(AdmissionError::NotFound("0".repeat(64)))
        );
    }

    #[test]
    fn under_review_a_record_waits_and_the_posture_switches_by_configuration() {
        use crate::program_gallery_admission::{AdmissionConfig, AdmissionPosture};

        let dir = tempfile::tempdir().unwrap();
        let chess = program(&alice(), "chess", 1, "Board game.", &["board"]);
        let spam = program(&bob(), "free-coins", 1, "Click.", &[]);
        let (chess_hash, spam_hash) = (
            chess.manifest().content_hash.clone(),
            spam.manifest().content_hash.clone(),
        );
        {
            let mut gallery = Gallery::open_dir(dir.path(), AdmitAll).unwrap();
            gallery
                .set_admission_config(AdmissionConfig {
                    posture: AdmissionPosture::Reviewed,
                    ..AdmissionConfig::default()
                })
                .unwrap();
            gallery.publish(&chess.to_bytes()).unwrap();
            gallery.publish(&spam.to_bytes()).unwrap();
            assert_eq!(gallery.list(&ListQuery::default()), [] as [BundleRecord; 0]);
            assert_eq!(gallery.pending().len(), 2);
            gallery.approve(&chess_hash).unwrap();
            gallery
                .refuse(&spam_hash, ReasonClass::Spam, 1, None)
                .unwrap();
            assert_eq!(gallery.pending(), [] as [BundleRecord; 0]);
            assert_eq!(gallery.list(&ListQuery::default()), vec![chess.record()]);
            assert_eq!(search(&gallery, "board").len(), 1);
        }
        let mut gallery = Gallery::open_dir(dir.path(), AdmitAll).unwrap();
        assert_eq!(gallery.list(&ListQuery::default()), vec![chess.record()]);
        let later = program(&alice(), "go", 1, "Stones.", &[]);
        gallery.publish(&later.to_bytes()).unwrap();
        assert!(
            search(&gallery, "stones").is_empty(),
            "pending is not searchable"
        );
        gallery
            .set_admission_config(AdmissionConfig::default())
            .unwrap();
        assert_eq!(search(&gallery, "stones").len(), 1, "open lists it at once");
        assert!(
            gallery.fetch(&spam_hash).is_none(),
            "a refusal holds under any posture"
        );
    }

    fn sign_tombstone(
        signer: &SigningKey,
        role: TombstoneRole,
        record: ProgramIdentity,
        seq: u64,
    ) -> SignedProgramTombstone {
        let issuer = crate::world_session::encode_hex(&signer.verifying_key().to_bytes());
        SignedProgramTombstone::sign(
            &ProgramTombstone {
                record,
                role,
                issuer,
                seq,
                issued_at: 1_800_000_000 + seq,
                reason: ReasonClass::Policy,
                note: None,
            },
            signer,
        )
        .unwrap()
    }

    #[test]
    fn removing_dual_role_trusted_key_after_author_downgrade_compacts_and_reopens_probe_3b() {
        // Oracle (PROBE_3b, #28216): removing a trusted key after a dual-role
        // Operator(seq=1) -> Author(seq=2) downgrade must compact out line 1
        // before persisting the narrowed config so Gallery::open_dir succeeds.
        let dir = tempfile::tempdir().unwrap();
        let dual = alice();
        let dual_hex = crate::world_session::encode_hex(&dual.verifying_key().to_bytes());
        let chess = program(&dual, "chess", 1, "Board.", &["board"]);
        let chess_id = chess.identity();

        {
            let mut gallery = Gallery::open_dir(dir.path(), AdmitAll).unwrap();
            gallery.publish(&chess.to_bytes()).unwrap();
            gallery
                .set_admission_config(AdmissionConfig {
                    trusted_tombstone_keys: BTreeSet::from([dual_hex.clone()]),
                    ..AdmissionConfig::default()
                })
                .unwrap();
            let op_seq1 = sign_tombstone(&dual, TombstoneRole::Operator, chess_id.clone(), 1);
            let auth_seq2 = sign_tombstone(&dual, TombstoneRole::Author, chess_id.clone(), 2);
            assert!(gallery.apply_tombstone(op_seq1).unwrap());
            assert!(gallery.apply_tombstone(auth_seq2).unwrap());
            gallery
                .set_admission_config(AdmissionConfig::default())
                .unwrap();
        }

        let reopened = Gallery::open_dir(dir.path(), AdmitAll).unwrap();
        assert!(reopened.is_identity_tombstoned(&chess_id));
        assert!(reopened.trusted_tombstone_keys().is_empty());
    }

    #[test]
    fn sync_tombstones_applies_operator_and_skips_unheld_author_at_quota_probe_2a() {
        // Oracle (PROBE_2a, #28216): at author quota, a sync batch mixing a
        // new unheld Author tombstone with an urgent trusted Operator tombstone
        // must apply the Operator tombstone and skip the unheld Author entry.
        let op = SigningKey::from_bytes(&[9; 32]);
        let op_hex = crate::world_session::encode_hex(&op.verifying_key().to_bytes());
        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        gallery
            .set_admission_config(AdmissionConfig {
                trusted_tombstone_keys: BTreeSet::from([op_hex]),
                ..AdmissionConfig::default()
            })
            .unwrap();

        let existing = program(&alice(), "existing", 1, "Held.", &[]);
        let unheld_new = program(&bob(), "unheld", 1, "Not held.", &[]);
        let urgent_target = program(&bob(), "malware", 1, "Bad.", &[]);
        gallery.publish(&existing.to_bytes()).unwrap();
        gallery.publish(&urgent_target.to_bytes()).unwrap();

        let t_existing = sign_tombstone(&alice(), TombstoneRole::Author, existing.identity(), 1);
        assert!(gallery.apply_tombstone(t_existing).unwrap());

        let mut remote = TombstoneSet::default();
        let trusted = gallery.trusted_tombstone_keys().clone();
        let t_unheld = sign_tombstone(&bob(), TombstoneRole::Author, unheld_new.identity(), 1);
        let t_op = sign_tombstone(&op, TombstoneRole::Operator, urgent_target.identity(), 1);
        remote.apply(t_unheld, &trusted).unwrap();
        remote.apply(t_op, &trusted).unwrap();

        let changed = gallery.sync_tombstones_with_caps(&remote, 4, 1).unwrap();
        assert_eq!(changed, 1);
        assert!(gallery.is_identity_tombstoned(&urgent_target.identity()));
        assert!(!gallery.is_identity_tombstoned(&unheld_new.identity()));
        assert!(
            gallery
                .fetch(&urgent_target.manifest().content_hash)
                .is_none()
        );
    }

    #[test]
    fn apply_tombstone_compacts_when_file_bytes_reach_cap_probe_2d() {
        // Oracle (PROBE_2d, #28216): when tombstone_log_bytes reaches the byte
        // cap due to external blank-line padding, apply_tombstone compacts the
        // file instead of appending past MAX_TOMBSTONES_FILE_BYTES.
        let dir = tempfile::tempdir().unwrap();
        let mut gallery = Gallery::open_dir(dir.path(), AdmitAll).unwrap();
        let a = program(&alice(), "a", 1, "A.", &[]);
        let b = program(&alice(), "b", 1, "B.", &[]);
        let t_a = sign_tombstone(&alice(), TombstoneRole::Author, a.identity(), 1);
        let t_b = sign_tombstone(&alice(), TombstoneRole::Author, b.identity(), 1);
        assert!(gallery.apply_tombstone(t_a).unwrap());
        gallery.tombstone_log_bytes = MAX_TOMBSTONES_FILE_BYTES;

        assert!(gallery.apply_tombstone(t_b).unwrap());
        assert!(gallery.tombstone_log_bytes < MAX_TOMBSTONES_FILE_BYTES);
        assert_eq!(gallery.tombstone_log_lines, 2);
        let reopened = Gallery::open_dir(dir.path(), AdmitAll).unwrap();
        assert_eq!(reopened.tombstones().len(), 2);
    }

    #[test]
    fn apply_tombstone_rolls_back_single_entry_on_persist_failure() {
        // Oracle (#28216): an I/O error in persist rolls back the staged entry
        // and leaves tombstones, log counters, and search index unchanged.
        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        let chess = program(&alice(), "chess", 1, "Board game.", &["board"]);
        gallery.publish(&chess.to_bytes()).unwrap();
        let t_chess = sign_tombstone(&alice(), TombstoneRole::Author, chess.identity(), 1);
        let before = gallery.tombstones().clone();

        let err = gallery
            .apply_tombstone_with_persist(t_chess, |_, _, _, _| {
                Err(TombstoneError::Storage("injected io failure".to_owned()))
            })
            .unwrap_err();
        assert!(matches!(err, TombstoneError::Storage(_)));
        assert_eq!(gallery.tombstones(), &before);
        assert_eq!(gallery.tombstone_log_lines, 0);
        assert_eq!(gallery.tombstone_log_bytes, 0);
        assert_eq!(search(&gallery, "chess"), vec![("chess".to_owned(), 1)]);
    }

    mod proptest_invariants {
        use proptest::prelude::*;

        use super::*;

        fn word_strategy() -> impl Strategy<Value = String> {
            "[a-zA-Z0-9 _-]{0,48}"
        }

        fn reason_strategy() -> impl Strategy<Value = ReasonClass> {
            prop_oneof![
                Just(ReasonClass::Malware),
                Just(ReasonClass::Spam),
                Just(ReasonClass::Policy),
                Just(ReasonClass::IllegalContent),
            ]
        }

        proptest! {
            #[test]
            fn prop_words_are_lowercase_non_empty_and_case_insensitive(text in word_strategy()) {
                let lower = words(&text);
                let upper = words(&text.to_ascii_uppercase());
                prop_assert_eq!(&lower, &upper);
                for token in &lower {
                    prop_assert!(!token.is_empty());
                    prop_assert!(token.chars().all(|c| (c.is_alphanumeric() || c == '-') && !c.is_uppercase()));
                }
            }

            #[test]
            fn prop_search_query_limit_bounds_and_determinism(
                text in "[a-zA-Z0-9 ]{0,24}",
                cat_idx in 0usize..5,
                limit in prop::option::of(0usize..=16),
            ) {
                let g = gallery();
                let category = match cat_idx {
                    0 => None,
                    1 => Some("board".to_owned()),
                    2 => Some("puzzle".to_owned()),
                    3 => Some("art".to_owned()),
                    _ => Some("nonexistent".to_owned()),
                };
                let query = SearchQuery {
                    text,
                    category,
                    limit,
                };
                let first = g.search(&query).unwrap();
                let second = g.search(&query).unwrap();
                prop_assert_eq!(&first, &second);
                let cap = limit.unwrap_or(MAX_SEARCH_RESULTS).min(MAX_SEARCH_RESULTS);
                prop_assert!(first.len() <= cap);
            }

            #[test]
            fn prop_remove_and_reinstate_toggle_visibility(
                reason in reason_strategy(),
                at in 1u64..1_000_000,
                delta in 0u64..10_000,
            ) {
                let mut g = Gallery::new(Registry::in_memory(AdmitAll));
                let b = program(&alice(), "prop-game", 1, "A deterministic game.", &["arcade"]);
                let record = g.publish(&b.to_bytes()).unwrap();
                let hash = record.verify().unwrap().content_hash;

                prop_assert!(g.lists(&hash));
                prop_assert!(g.fetch(&hash).is_some());

                g.remove(&hash, reason, at, None).unwrap();
                prop_assert!(!g.lists(&hash));
                prop_assert!(g.fetch(&hash).is_none());
                prop_assert!(g.search(&SearchQuery::default()).unwrap().is_empty());

                g.reinstate(&hash, at.saturating_add(delta), None).unwrap();
                prop_assert!(g.lists(&hash));
                prop_assert!(g.fetch(&hash).is_some());
                prop_assert_eq!(g.search(&SearchQuery::default()).unwrap().len(), 1);
            }

            #[test]
            fn prop_rebuild_index_preserves_search_results(
                text in "[a-z ]{0,16}",
            ) {
                let mut g = gallery();
                let query = SearchQuery {
                    text,
                    category: None,
                    limit: None,
                };
                let before = g.search(&query).unwrap();
                g.rebuild_index();
                let after = g.search(&query).unwrap();
                prop_assert_eq!(before, after);
            }
        }
    }

}
