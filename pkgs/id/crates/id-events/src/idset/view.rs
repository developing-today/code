//! Pure writer-set projection and subject discovery (§§4–5 of the writer-set
//! design). The caller supplies the immutable event and membership snapshot;
//! this module never consults live store state.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Bound::{Excluded, Unbounded};

use p2panda_core::Hash;

use crate::groups::Role;
use id_core::waiting::AuthorKey;

use super::{Entry, Excludes, Rescind, WriterSet};

/// One-level, frontier-pinned direct membership for a group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupMembers {
    /// The group being expanded.
    pub group: Hash,
    /// The publishing event's signed causal frontier.
    pub frontier: Vec<Hash>,
    /// The resolution snapshot under which membership was resolved.
    pub resolution: Hash,
    /// Direct key members and their resolved roles. Group-valued members are
    /// deliberately not represented: writer-set expansion does not recurse.
    pub members: BTreeMap<AuthorKey, Role>,
}

impl GroupMembers {
    /// A membership result for one `(group, frontier, resolution)` tuple.
    #[must_use]
    pub fn new(
        group: Hash,
        frontier: Vec<Hash>,
        resolution: Hash,
        members: BTreeMap<AuthorKey, Role>,
    ) -> Self {
        Self {
            group,
            frontier,
            resolution,
            members,
        }
    }
}

/// An expanded entry set. A public admission is represented without
/// materializing every known author; exclusions always take precedence.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExpandedWriters {
    public: bool,
    authors: BTreeSet<AuthorKey>,
    excludes_public: bool,
    excluded_authors: BTreeSet<AuthorKey>,
}

impl ExpandedWriters {
    /// Whether `author` is admitted after exclusions are applied.
    #[must_use]
    pub fn contains(&self, author: &AuthorKey) -> bool {
        !self.excludes_public
            && (self.public || self.authors.contains(author))
            && !self.excluded_authors.contains(author)
    }

    /// Whether this expansion admits every author before exclusions.
    #[must_use]
    pub const fn is_public(&self) -> bool {
        self.public
    }

    /// Explicitly named authors. A public expansion still requires an
    /// all-authors index lookup by its caller.
    #[must_use]
    pub fn explicit_authors(&self) -> &BTreeSet<AuthorKey> {
        &self.authors
    }
}

/// A binary operation over two resolved writer-set expansions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriterSetOp {
    /// Membership in either operand.
    Union,
    /// Membership in both operands.
    Intersection,
    /// Membership in the left operand but not the right.
    Difference,
}

/// Evaluate an operation only over the caller-provided finite candidates.
///
/// Both expansions must be complete at their pinned references; a missing
/// operand is not an empty set. Source exclusions are handled by each
/// expansion, and the explicit outer exclusions apply to the result.
/// This does not discover new authors, resolve references, build derivation
/// paths, or grant access.
#[must_use]
pub fn evaluate_writer_set_candidates(
    op: WriterSetOp,
    left: &ExpandedWriters,
    right: &ExpandedWriters,
    candidates: &BTreeSet<AuthorKey>,
    outer_exclusions: &BTreeSet<AuthorKey>,
) -> BTreeSet<AuthorKey> {
    candidates
        .difference(outer_exclusions)
        .filter(|&author| {
            let a = left.contains(author);
            let b = right.contains(author);
            match op {
                WriterSetOp::Union => a || b,
                WriterSetOp::Intersection => a && b,
                WriterSetOp::Difference => a && !b,
            }
        })
        .copied()
        .collect()
}

/// A projection or discovery input cannot be evaluated as specified.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProjectionError {
    /// A referenced event or causal dependency is absent from the snapshot.
    #[error("the pinned snapshot is missing event {0}")]
    MissingEvent(Hash),
    /// No resolved one-level membership was supplied for this tuple.
    #[error(
        "the pinned snapshot is missing group {group} at its frontier under resolution {resolution}"
    )]
    MissingGroupMembers {
        /// The group whose expansion is missing.
        group: Hash,
        /// The resolution snapshot required by the view.
        resolution: Hash,
    },
    /// Two events in the input use the same ID.
    #[error("the pinned snapshot contains duplicate event {0}")]
    DuplicateEvent(Hash),
    /// A selected view or writer-set input does not pass its pinned validity gate.
    #[error("the selected {0} configuration event is not applied under the pinned resolution")]
    Undefined(&'static str),
    /// The event metadata does not agree with the writer-set object it carries.
    #[error("writer-set event {0} does not match its signed author, sequence, or selected set")]
    InvalidWriterSet(Hash),
    /// A set event has the wrong body shape for its event kind.
    #[error("event {0} has a writer-set kind but no matching decoded object")]
    MissingWriterSet(Hash),
    /// A referenced published view is not present in the supplied snapshot.
    #[error("the pinned snapshot is missing referenced view {0}")]
    MissingView(Hash),
    /// A continuation cursor belongs to another snapshot or query.
    #[error("the discovery cursor does not belong to this snapshot and query")]
    StaleCursor,
    /// The discovery budget cannot make progress or is invalid.
    #[error("the discovery budget must allow at least one indexed row")]
    InvalidBudget,
    /// The first row to scan is larger than the byte budget.
    #[error("the next indexed row is larger than the discovery byte budget")]
    BudgetTooSmall,
}

/// The least role a group member must hold, in the project's role order.
fn role_at_least(actual: Role, minimum: Role) -> bool {
    actual >= minimum
}

/// Expands a writer-set's entries at their publishing frontier.
///
/// For `retro`, only admission entries with `include_history` contribute; all
/// exclusions still apply. Group snapshots are direct-member snapshots and are
/// selected by the complete `(group, frontier, resolution)` tuple.
///
/// # Errors
///
/// Returns [`ProjectionError::MissingGroupMembers`] when a group entry has no
/// matching pinned membership snapshot.
pub fn expand_set(
    set: &WriterSet,
    frontier: &[Hash],
    resolution: &Hash,
    groups: &[GroupMembers],
    retro: bool,
) -> Result<ExpandedWriters, ProjectionError> {
    let mut expanded = ExpandedWriters::default();
    add_entries(
        &mut expanded,
        &set.entries,
        frontier,
        resolution,
        groups,
        retro,
        false,
    )?;
    add_entries(
        &mut expanded,
        &set.excludes.0,
        frontier,
        resolution,
        groups,
        false,
        true,
    )?;
    Ok(expanded)
}

/// Why an exact writer-set count could not be stated.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CountError {
    /// The pure projection refused the pinned snapshot.
    #[error(transparent)]
    Projection(#[from] ProjectionError),
    /// The set admits the public, so its count is every author — not a
    /// number this projection can state exactly.
    #[error(
        "the set has a public entry, so its count is every author and cannot be stated exactly"
    )]
    PublicAdmission,
    /// The exact cardinality does not fit the counter.
    #[error("the set's cardinality overflows the counter")]
    Overflow,
}

/// Adds `n` to a running count, refusing rather than wrapping when the
/// sum does not fit (IDEA-0307 design decision 4: overflow is an error,
/// not a wrap — a wrapped count presented to a routing decision is worse
/// than no count).
fn checked_add_count(count: u64, n: u64) -> Result<u64, CountError> {
    count.checked_add(n).ok_or(CountError::Overflow)
}

/// The exact number of authors [`expand_set`] admits for the same inputs
/// (spec §9 item 4; IDEA-0307, issue #22364).
///
/// The count is exact, or the call refuses. A public admission denotes
/// every author, which no `u64` states, so it returns
/// [`CountError::PublicAdmission`] — unless a public exclusion also
/// applies, in which case the admitted set is empty and the count is
/// exactly 0. Agreement with expansion is by construction: the count is
/// taken over the same [`ExpandedWriters`] evaluation `expand_set`
/// produces, so `count_set(..)` returns `Ok(n)` exactly when the
/// materialised expansion admits `n` authors. That agreement is the
/// slice's governing invariant and the oracle its property tests check.
/// Accumulation is checked: an overflowing cardinality returns
/// [`CountError::Overflow`] instead of wrapping.
///
/// For `retro`, only admission entries with `include_history`
/// contribute; all exclusions still apply — the same narrowing as
/// [`expand_set`].
///
/// # Errors
///
/// Returns [`CountError::Projection`] when the pinned snapshot cannot
/// be evaluated, [`CountError::PublicAdmission`] for an unexcluded
/// public admission, and [`CountError::Overflow`] when the cardinality
/// does not fit a `u64`.
pub fn count_set(
    set: &WriterSet,
    frontier: &[Hash],
    resolution: &Hash,
    groups: &[GroupMembers],
    retro: bool,
) -> Result<u64, CountError> {
    let expanded = expand_set(set, frontier, resolution, groups, retro)?;
    if expanded.excludes_public {
        return Ok(0);
    }
    if expanded.public {
        return Err(CountError::PublicAdmission);
    }
    let mut count = 0u64;
    for author in &expanded.authors {
        if !expanded.excluded_authors.contains(author) {
            count = checked_add_count(count, 1)?;
        }
    }
    Ok(count)
}

fn add_entries(
    expanded: &mut ExpandedWriters,
    entries: &[Entry],
    frontier: &[Hash],
    resolution: &Hash,
    groups: &[GroupMembers],
    history_only: bool,
    exclusion: bool,
) -> Result<(), ProjectionError> {
    for entry in entries {
        if history_only && !entry.include_history() {
            continue;
        }
        match entry {
            Entry::Key { author, .. } => {
                if exclusion {
                    expanded.excluded_authors.insert(*author);
                } else {
                    expanded.authors.insert(*author);
                }
            }
            Entry::Group { id, role_min, .. } => {
                let members = groups
                    .iter()
                    .find(|snapshot| {
                        snapshot.group == *id
                            && snapshot.frontier == frontier
                            && snapshot.resolution == *resolution
                    })
                    .ok_or(ProjectionError::MissingGroupMembers {
                        group: *id,
                        resolution: *resolution,
                    })?;
                for (author, role) in &members.members {
                    if role_at_least(*role, *role_min) {
                        if exclusion {
                            expanded.excluded_authors.insert(*author);
                        } else {
                            expanded.authors.insert(*author);
                        }
                    }
                }
            }
            Entry::Public { .. } => {
                if exclusion {
                    expanded.excludes_public = true;
                } else {
                    expanded.public = true;
                }
            }
            Entry::View { view_id, .. } => {
                return Err(ProjectionError::MissingView(*view_id));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::idset::{Entry, Excludes, WriterSet};

    fn author(n: u8) -> AuthorKey {
        [n; 32]
    }

    fn hash(n: u8) -> Hash {
        Hash::from([n; 32])
    }

    fn set(entries: Vec<Entry>, excludes: Vec<Entry>) -> WriterSet {
        WriterSet {
            set_id: hash(90),
            version: 3,
            owner: author(1),
            scope: Some("test".to_owned()),
            entries,
            excludes: Excludes(excludes),
        }
    }

    #[test]
    fn test_retro_expansion_uses_only_history_marked_entries_and_exclusions_win() {
        let group = hash(10);
        let frontier = vec![hash(11)];
        let resolution = hash(12);
        let members = GroupMembers::new(
            group,
            frontier.clone(),
            resolution,
            BTreeMap::from([(author(2), Role::Read), (author(3), Role::Write)]),
        );
        let set = set(
            vec![
                Entry::Key {
                    author: author(2),
                    include_history: true,
                },
                Entry::Key {
                    author: author(4),
                    include_history: false,
                },
                Entry::Group {
                    id: group,
                    role_min: Role::Write,
                    include_history: true,
                },
            ],
            vec![Entry::Key {
                author: author(3),
                include_history: false,
            }],
        );

        let expanded = expand_set(&set, &frontier, &resolution, &[members], true).unwrap();

        assert!(expanded.contains(&author(2)));
        assert!(!expanded.contains(&author(3)));
        assert!(!expanded.contains(&author(4)));
    }

    #[test]
    fn unresolved_view_reference_is_not_silently_treated_as_empty() {
        let view_id = hash(13);
        let set = set(
            vec![Entry::View {
                view_id,
                mode: crate::idset::RefMode::Pinned,
                include_history: true,
            }],
            vec![],
        );

        assert_eq!(
            expand_set(&set, &[], &hash(12), &[], false),
            Err(ProjectionError::MissingView(view_id))
        );
    }

    #[test]
    fn test_public_exclusion_admits_nobody() {
        let set = set(
            vec![Entry::Public {
                include_history: true,
            }],
            vec![Entry::Public {
                include_history: false,
            }],
        );

        let expanded = expand_set(&set, &[], &hash(12), &[], false).unwrap();

        assert!(expanded.is_public());
        assert!(!expanded.contains(&author(2)));
    }

    #[test]
    fn resolved_writer_algebra_preserves_candidate_bounds_and_exclusions() {
        let resolution = hash(12);
        let group = hash(10);
        let key = |n| Entry::Key {
            author: author(n),
            include_history: true,
        };
        let left = expand_set(
            &set(
                vec![Entry::Public {
                    include_history: true,
                }],
                vec![key(2)],
            ),
            &[],
            &resolution,
            &[],
            false,
        )
        .unwrap();
        let group_members = GroupMembers::new(
            group,
            vec![],
            resolution,
            BTreeMap::from([
                (author(1), Role::Write),
                (author(2), Role::Write),
                (author(3), Role::Write),
                (author(9), Role::Write),
            ]),
        );
        let right = expand_set(
            &set(
                vec![Entry::Group {
                    id: group,
                    role_min: Role::Write,
                    include_history: true,
                }],
                vec![key(3)],
            ),
            &[],
            &resolution,
            &[group_members],
            false,
        )
        .unwrap();
        let candidates = BTreeSet::from([author(1), author(2), author(3), author(4)]);
        let outer = BTreeSet::from([author(4)]);
        for (op, expected) in [
            (
                WriterSetOp::Union,
                BTreeSet::from([author(1), author(2), author(3)]),
            ),
            (WriterSetOp::Intersection, BTreeSet::from([author(1)])),
            (WriterSetOp::Difference, BTreeSet::from([author(3)])),
        ] {
            assert_eq!(
                evaluate_writer_set_candidates(op, &left, &right, &candidates, &outer),
                expected
            );
        }
        assert!(
            evaluate_writer_set_candidates(
                WriterSetOp::Union,
                &left,
                &right,
                &BTreeSet::new(),
                &outer
            )
            .is_empty()
        );
    }

    #[test]
    fn test_count_empty_set_is_zero() {
        let set = set(vec![], vec![]);

        let count = count_set(&set, &[], &hash(12), &[], false).unwrap();

        assert_eq!(count, 0);
    }

    #[test]
    fn test_count_singleton_key_entry() {
        let set = set(
            vec![Entry::Key {
                author: author(2),
                include_history: false,
            }],
            vec![],
        );

        let count = count_set(&set, &[], &hash(12), &[], false).unwrap();

        assert_eq!(count, 1);
    }

    #[test]
    fn test_count_overlap_between_key_and_group_entries_counts_once() {
        let group = hash(10);
        let frontier = vec![hash(11)];
        let resolution = hash(12);
        let members = GroupMembers::new(
            group,
            frontier.clone(),
            resolution,
            BTreeMap::from([(author(2), Role::Read), (author(3), Role::Write)]),
        );
        let set = set(
            vec![
                Entry::Key {
                    author: author(2),
                    include_history: false,
                },
                Entry::Group {
                    id: group,
                    role_min: Role::Read,
                    include_history: false,
                },
            ],
            vec![],
        );

        let count = count_set(&set, &frontier, &resolution, &[members], false).unwrap();

        assert_eq!(count, 2);
    }

    #[test]
    fn test_count_exclusions_win_over_key_and_group_admissions() {
        let group = hash(10);
        let frontier = vec![hash(11)];
        let resolution = hash(12);
        let members = GroupMembers::new(
            group,
            frontier.clone(),
            resolution,
            BTreeMap::from([(author(2), Role::Read), (author(3), Role::Write)]),
        );
        let set = set(
            vec![Entry::Group {
                id: group,
                role_min: Role::Read,
                include_history: false,
            }],
            vec![Entry::Key {
                author: author(3),
                include_history: false,
            }],
        );

        let count = count_set(&set, &frontier, &resolution, &[members], false).unwrap();

        assert_eq!(count, 1);
    }

    #[test]
    fn test_count_public_admission_is_refused() {
        let set = set(
            vec![Entry::Public {
                include_history: false,
            }],
            vec![],
        );

        let count = count_set(&set, &[], &hash(12), &[], false);

        assert_eq!(count, Err(CountError::PublicAdmission));
    }

    #[test]
    fn test_count_public_exclusion_counts_exactly_zero() {
        let set = set(
            vec![
                Entry::Public {
                    include_history: true,
                },
                Entry::Key {
                    author: author(2),
                    include_history: false,
                },
            ],
            vec![Entry::Public {
                include_history: false,
            }],
        );

        let count = count_set(&set, &[], &hash(12), &[], false).unwrap();

        assert_eq!(count, 0);
    }

    #[test]
    fn test_count_retro_counts_only_history_entries() {
        let set = set(
            vec![
                Entry::Key {
                    author: author(2),
                    include_history: true,
                },
                Entry::Key {
                    author: author(4),
                    include_history: false,
                },
            ],
            vec![],
        );

        let retro = count_set(&set, &[], &hash(12), &[], true).unwrap();
        let full = count_set(&set, &[], &hash(12), &[], false).unwrap();

        assert_eq!(retro, 1);
        assert_eq!(full, 2);
    }

    #[test]
    fn test_count_missing_group_snapshot_is_a_projection_error() {
        let set = set(
            vec![Entry::Group {
                id: hash(10),
                role_min: Role::Read,
                include_history: false,
            }],
            vec![],
        );

        let count = count_set(&set, &[hash(11)], &hash(12), &[], false);

        assert!(matches!(count, Err(CountError::Projection(_))));
    }

    #[test]
    fn test_checked_add_count_refuses_overflow() {
        assert_eq!(checked_add_count(u64::MAX, 0), Ok(u64::MAX));
        assert_eq!(checked_add_count(41, 1), Ok(42));
        assert_eq!(checked_add_count(u64::MAX, 1), Err(CountError::Overflow));
    }

    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// Oracle: `expand_set` materialisation. For every generated set
        /// over a small author universe (key entries, one group entry,
        /// key exclusions, either narrowing), the exact count equals the
        /// number of explicit authors the expansion admits — the
        /// IDEA-0307 governing invariant, count(s) == len(expand(s)).
        #[test]
        fn prop_count_agrees_with_expansion(
            key_entries in prop::collection::vec((0u8..6, any::<bool>()), 0..6),
            group_present in any::<bool>(),
            group_role_min in 0u8..5,
            group_history in any::<bool>(),
            member_roles in prop::collection::vec((0u8..6, 0u8..5), 0..6),
            key_excludes in prop::collection::vec(0u8..6, 0..4),
            retro in any::<bool>(),
        ) {
            fn role(n: u8) -> Role {
                match n {
                    0 => Role::Pull,
                    1 => Role::Read,
                    2 => Role::Write,
                    3 => Role::Manage,
                    _ => Role::Admin,
                }
            }

            let group = hash(10);
            let frontier = vec![hash(11)];
            let resolution = hash(12);
            let members: BTreeMap<AuthorKey, Role> = member_roles
                .into_iter()
                .map(|(a, r)| (author(a), role(r)))
                .collect();
            let snapshot = GroupMembers::new(
                group,
                frontier.clone(),
                resolution,
                members,
            );

            let mut entries: Vec<Entry> = key_entries
                .iter()
                .map(|(a, h)| Entry::Key {
                    author: author(*a),
                    include_history: *h,
                })
                .collect();
            if group_present {
                entries.push(Entry::Group {
                    id: group,
                    role_min: role(group_role_min),
                    include_history: group_history,
                });
            }
            let excludes: Vec<Entry> = key_excludes
                .iter()
                .map(|a| Entry::Key {
                    author: author(*a),
                    include_history: false,
                })
                .collect();
            let set = set(entries, excludes);

            let expanded =
                expand_set(&set, &frontier, &resolution, &[snapshot.clone()], retro)
                    .unwrap();
            let expected = expanded
                .explicit_authors()
                .iter()
                .filter(|a| expanded.contains(*a))
                .count() as u64;

            let count =
                count_set(&set, &frontier, &resolution, &[snapshot], retro).unwrap();

            prop_assert_eq!(count, expected);
        }
    }
}
