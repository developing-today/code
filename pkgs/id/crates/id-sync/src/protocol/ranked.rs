//! Stable ranked blob search, shared by the CLI and metadata server.

use std::collections::VecDeque;

use anyhow::{Result, ensure};
use iroh_blobs::api::tags::TagInfo;
use serde::{Deserialize, Serialize};

use super::{FindMatch, match_kind};

/// Maximum number of retained matches in a bounded request.
pub const MAX_FIND_ROWS: u32 = 4096;
const WINDOW_BYTES: usize = 8 * 1024 * 1024;
// Covers a hash, lengths, enum and flag, with slack for the frame header.
const ROW_OVERHEAD: usize = 128;

/// Select from the stable ranked order after filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FindWindow {
    /// Count matches without retaining any names.
    Count,
    /// The best N matches. Earlier ties win.
    First(u32),
    /// The final N matches. Later ties win.
    Last(u32),
}

impl FindWindow {
    /// Maximum number of rows in this response.
    pub const fn rows(self) -> u32 {
        match self {
            Self::Count => 0,
            Self::First(n) | Self::Last(n) => n,
        }
    }
}

/// The six quality/source ranks need only FIFO queues. Keep the window
/// globally bounded, including when a better rank arrives late.
#[derive(Debug)]
pub struct RankedFind {
    needle: String,
    prefer_name: bool,
    exclude: Vec<String>,
    window: Option<FindWindow>,
    total: u64,
    retained: usize,
    bytes: usize,
    ranks: [VecDeque<FindMatch>; 6],
}

impl RankedFind {
    /// Create a search. `None` preserves the legacy unbounded result set.
    /// Exclusions are local to the caller and never sent on the wire.
    ///
    /// # Errors
    /// Rejects windows larger than [`MAX_FIND_ROWS`].
    pub fn new(
        query: &str,
        prefer_name: bool,
        window: Option<FindWindow>,
        exclude: &[String],
    ) -> Result<Self> {
        ensure!(
            window.is_none_or(|w| w.rows() <= MAX_FIND_ROWS),
            "Find window exceeds {MAX_FIND_ROWS} rows"
        );
        Ok(Self {
            needle: query.to_lowercase(),
            prefer_name,
            exclude: exclude.iter().map(|s| s.to_lowercase()).collect(),
            window,
            total: 0,
            retained: 0,
            bytes: 0,
            ranks: std::array::from_fn(|_| VecDeque::new()),
        })
    }

    /// Process one tag in listing order. Name classification wins even if
    /// the hash would have matched with a stronger quality.
    ///
    /// # Errors
    /// Fails explicitly if the bounded search would exceed its byte budget.
    pub fn push(&mut self, item: TagInfo) -> Result<()> {
        let name = String::from_utf8_lossy(item.name.as_ref());
        let lower = name.to_lowercase();
        let name_match = match_kind(&lower, &self.needle);
        let hash =
            (name_match.is_none() || !self.exclude.is_empty()).then(|| item.hash.to_string());
        let Some(kind) = name_match.or_else(|| match_kind(hash.as_deref()?, &self.needle)) else {
            return Ok(());
        };
        if self
            .exclude
            .iter()
            .any(|s| lower.contains(s) || hash.as_deref().is_some_and(|h| h.contains(s)))
        {
            return Ok(());
        }
        self.total = self.total.saturating_add(1);
        let is_hash_match = name_match.is_none();
        let rank = (kind as usize)
            .saturating_mul(2)
            .saturating_add(usize::from(is_hash_match == self.prefer_name));
        if let Some(window) = self.window {
            let limit = window.rows() as usize;
            if limit == 0 {
                return Ok(());
            }
            if self.retained == limit {
                // Evict only if the new match belongs inside the requested
                // window. For equal ranks append only for a trailing window.
                let evicted = match window {
                    FindWindow::Last(_) => self
                        .ranks
                        .get_mut(..=rank)
                        .and_then(|buckets| buckets.iter_mut().find_map(VecDeque::pop_front)),
                    _ => self
                        .ranks
                        .get_mut(rank.saturating_add(1)..)
                        .and_then(|buckets| {
                            buckets.iter_mut().rev().find_map(VecDeque::pop_back)
                        }),
                };
                let Some(old) = evicted else {
                    return Ok(());
                };
                self.bytes = self
                    .bytes
                    .saturating_sub(old.name.len().saturating_add(ROW_OVERHEAD));
                self.retained = self.retained.saturating_sub(1);
            }
            let row_bytes = name.len().saturating_add(ROW_OVERHEAD);
            ensure!(
                row_bytes <= WINDOW_BYTES.saturating_sub(self.bytes),
                "Find window exceeds 8 MiB. Request fewer results."
            );
            self.bytes = self.bytes.saturating_add(row_bytes);
        }
        if let Some(bucket) = self.ranks.get_mut(rank) {
            bucket.push_back(FindMatch {
                hash: item.hash,
                name: name.into_owned(),
                kind,
                is_hash_match,
            });
            self.retained = self.retained.saturating_add(1);
        }
        Ok(())
    }

    /// Return the total number of eligible matches and the ordered window.
    #[must_use]
    pub fn finish(self) -> (u64, Vec<FindMatch>) {
        let mut rows = Vec::with_capacity(self.retained);
        for bucket in self.ranks {
            rows.extend(bucket);
        }
        (self.total, rows)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use iroh_blobs::{BlobFormat, Hash};
    use proptest::prelude::*;

    fn tag(name: &str, hash: u8) -> TagInfo {
        TagInfo {
            name: name.into(),
            format: BlobFormat::Raw,
            hash: Hash::from_bytes([hash; 32]),
        }
    }

    proptest! {
        // Oracle: the original stable full sort, with the slice taken only
        // after every eligible name and hash has been ranked.
        #[test]
        fn streaming_matches_full_sort(
            input in prop::collection::vec((0u8..7, any::<u8>()), 0..160),
            prefer in any::<bool>(),
            limit in 0u32..40,
            exclude in any::<bool>(),
        ) {
            let names=["A","aa","BA","a\u{fffd}","other","abc","β"];
            let filter=if exclude {vec![String::from("Ba")]} else {vec![]};
            let mut expected=Vec::new();
            for &(i,b) in &input {
                let name=names[i as usize].to_lowercase();
                let hash=Hash::from_bytes([b;32]).to_string();
                if exclude && (name.contains("ba") || hash.contains("ba")) {continue;}
                if let Some(kind)=match_kind(&name,"a") {
                    expected.push((kind,false,names[i as usize],b));
                } else if let Some(kind)=match_kind(&hash,"a") {
                    expected.push((kind,true,names[i as usize],b));
                }
            }
            expected.sort_by_key(|(kind,is_hash,_,_)| (*kind, *is_hash==prefer));
            for window in [None,Some(FindWindow::First(limit)),Some(FindWindow::Last(limit)),Some(FindWindow::Count)] {
                let mut scan=RankedFind::new("A", prefer, window, &filter).unwrap();
                for &(i,b) in &input {
                    scan.push(tag(names[i as usize],b)).unwrap();
                    if let Some(w)=window {prop_assert!(scan.retained<=w.rows() as usize);}
                }
                let (total,rows)=scan.finish();
                prop_assert_eq!(total,expected.len() as u64);
                let wanted=match window {
                    None=>&expected[..],
                    Some(FindWindow::First(n))=>&expected[..expected.len().min(n as usize)],
                    Some(FindWindow::Last(n))=>&expected[expected.len().saturating_sub(n as usize)..],
                    Some(FindWindow::Count)=>&expected[..0],
                };
                let actual:Vec<_>=rows.iter().map(|m|(m.kind,m.is_hash_match,m.name.as_str(),m.hash.as_bytes()[0])).collect();
                prop_assert_eq!(actual.as_slice(),wanted);
            }
        }
    }

    #[test]
    fn large_listing_retains_only_selected_rows() {
        let mut count = RankedFind::new("item", false, Some(FindWindow::Count), &[]).unwrap();
        let mut front = RankedFind::new("item", false, Some(FindWindow::First(8)), &[]).unwrap();
        let mut back = RankedFind::new("item", false, Some(FindWindow::Last(8)), &[]).unwrap();
        for i in 0..100_000_u32 {
            let name = format!("item-{i}");
            for collector in [&mut front, &mut back, &mut count] {
                collector.push(tag(&name, 7)).unwrap();
                assert!(collector.retained <= 8);
            }
            assert_eq!(count.retained, 0);
        }
        let (total, rows) = count.finish();
        assert_eq!(total, 100_000);
        assert!(rows.is_empty());
        assert_eq!(front.finish().1[7].name, "item-7");
        assert_eq!(back.finish().1[0].name, "item-99992");
    }

    #[test]
    fn bounded_search_rejects_instead_of_truncating() {
        assert!(RankedFind::new("", true, Some(FindWindow::Last(MAX_FIND_ROWS + 1)), &[]).is_err());
        let mut scan =
            RankedFind::new("", true, Some(FindWindow::First(MAX_FIND_ROWS)), &[]).unwrap();
        let name = "x".repeat(4096);
        for _ in 0..MAX_FIND_ROWS {
            if let Err(error) = scan.push(tag(&name, 0)) {
                assert!(error.to_string().contains("8 MiB"));
                assert!(scan.bytes <= WINDOW_BYTES);
                return;
            }
        }
        panic!("byte budget was ignored");
    }
}
