//! The ledger-u32 allocator (design sections 2.1 and 6).
//!
//! Rules, all structural rather than conventional:
//!
//! - **Monotonic.** The next candidate is one past the highest id
//!   ever allocated in the kind's range, so ids increase even when
//!   specific ids were reserved out of band.
//! - **Never recycled.** There is deliberately no release or free
//!   operation on this API, and the store refuses to insert an id
//!   that is already allocated. A spent u32 stays spent; exhaustion
//!   means a new cluster, not reuse (design section 6).
//! - **Non-zero.** Ledger 0 is invalid in `TigerBeetle`; both ranges
//!   start at or above 1, so 0 can never be handed out.
//! - **Range-split.** Currencies allocate from
//!   `0x00100000..=0xFFFFFFFF`; tenancy/system from
//!   `0x00000001..=0x000FFFFF` (ratified, decision 2 on issue #2317).

use std::fmt;

use crate::LedgerKind;
use crate::store::{Allocation, Store, StoreError};

/// An allocation failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AllocError {
    /// The kind's range has no unspent id left.
    Exhausted {
        /// The kind whose range is exhausted.
        kind: LedgerKind,
    },
    /// A specific-id reservation fell outside the kind's range.
    OutOfRange {
        /// The kind the reservation was requested for.
        kind: LedgerKind,
        /// The offending ledger id.
        ledger_id: u32,
    },
    /// The store rejected the allocation (e.g. already allocated).
    Store(StoreError),
}

impl fmt::Display for AllocError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exhausted { kind } => {
                write!(f, "ledger range for kind {} is exhausted", kind.as_str())
            }
            Self::OutOfRange { kind, ledger_id } => {
                write!(
                    f,
                    "ledger {ledger_id} is outside the {} range",
                    kind.as_str()
                )
            }
            Self::Store(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for AllocError {}

impl From<StoreError> for AllocError {
    fn from(err: StoreError) -> Self {
        Self::Store(err)
    }
}

/// The allocator, over any registry [`Store`].
///
/// In production the store is Postgres and `allocate_ledger`
/// (migration `0001`) is the same algorithm over sequences; this
/// type states the semantics the SQL implements and is what tests
/// exercise.
#[derive(Debug)]
pub struct Allocator<S: Store> {
    store: S,
}

impl<S: Store> Allocator<S> {
    /// Create an allocator over `store`.
    pub const fn new(store: S) -> Self {
        Self { store }
    }

    /// Access the underlying store.
    pub const fn store(&self) -> &S {
        &self.store
    }

    /// Mutably access the underlying store.
    pub const fn store_mut(&mut self) -> &mut S {
        &mut self.store
    }

    /// Consume the allocator and return the store.
    pub fn into_store(self) -> S {
        self.store
    }

    /// Peek the next monotonic ledger id that [`Self::allocate`]
    /// would issue for `kind`, or `None` if `kind`'s range is
    /// exhausted.
    #[must_use]
    pub fn next_candidate(&self, kind: LedgerKind) -> Option<u32> {
        let (start, end) = kind.range();
        let next = match self.store.highest_in_range(kind) {
            Some(highest) => highest.checked_add(1)?,
            None => start,
        };
        (next > 0 && next <= end).then_some(next)
    }

    /// Number of monotonic ledger ids still available in `kind`'s
    /// range before exhaustion.
    ///
    /// Because allocation is monotonic and never recycled, reserving
    /// a high id out of band immediately reduces the remaining
    /// capacity to `end - highest`.
    #[must_use]
    pub fn remaining_capacity(&self, kind: LedgerKind) -> u64 {
        let (start, end) = kind.range();
        match self.store.highest_in_range(kind) {
            Some(highest) => u64::from(end.saturating_sub(highest)),
            None => u64::from(end) - u64::from(start) + 1,
        }
    }

    /// Allocate the next ledger id for `kind`, recorded against
    /// `owner_ref`. Hands out non-zero ids monotonically inside the
    /// kind's range and never reissues an id.
    pub fn allocate(
        &mut self,
        kind: LedgerKind,
        owner_ref: impl Into<String>,
    ) -> Result<u32, AllocError> {
        let next = self
            .next_candidate(kind)
            .ok_or(AllocError::Exhausted { kind })?;
        self.store.insert_allocation(Allocation {
            ledger_id: next,
            kind,
            owner_ref: owner_ref.into(),
        })?;
        Ok(next)
    }

    /// Reserve a specific ledger id for `kind` — the up-front range
    /// reservation the design calls for (e.g. a tenancy block). The
    /// id must lie inside the kind's range and be unspent; reserving
    /// an allocated id fails rather than recycling it.
    pub fn reserve_specific(
        &mut self,
        kind: LedgerKind,
        ledger_id: u32,
        owner_ref: impl Into<String>,
    ) -> Result<(), AllocError> {
        if !kind.contains(ledger_id) {
            return Err(AllocError::OutOfRange { kind, ledger_id });
        }
        self.store.insert_allocation(Allocation {
            ledger_id,
            kind,
            owner_ref: owner_ref.into(),
        })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::InMemoryStore;
    use crate::{CURRENCY_RANGE_START, LEDGER_ID_MAX, SYSTEM_RANGE_END};

    #[test]
    fn empty_store_candidates_and_capacity() {
        let allocator = Allocator::new(InMemoryStore::new());
        assert_eq!(
            allocator.next_candidate(LedgerKind::Currency),
            Some(CURRENCY_RANGE_START)
        );
        assert_eq!(allocator.next_candidate(LedgerKind::System), Some(1));
        assert_eq!(allocator.next_candidate(LedgerKind::Tenancy), Some(1));
        assert_eq!(
            allocator.remaining_capacity(LedgerKind::System),
            u64::from(SYSTEM_RANGE_END)
        );
        assert_eq!(
            allocator.remaining_capacity(LedgerKind::Currency),
            u64::from(LEDGER_ID_MAX) - u64::from(CURRENCY_RANGE_START) + 1
        );
    }

    #[test]
    fn monotonic_allocation_advances_past_out_of_band_reservation() -> Result<(), AllocError> {
        let mut allocator = Allocator::new(InMemoryStore::new());
        let first = allocator.allocate(LedgerKind::Currency, "cur-1")?;
        assert_eq!(first, CURRENCY_RANGE_START);

        let reserved = CURRENCY_RANGE_START + 100;
        allocator.reserve_specific(LedgerKind::Currency, reserved, "cur-reserved")?;
        assert_eq!(
            allocator.next_candidate(LedgerKind::Currency),
            Some(reserved + 1)
        );
        assert_eq!(
            allocator.remaining_capacity(LedgerKind::Currency),
            u64::from(LEDGER_ID_MAX - reserved)
        );

        let second = allocator.allocate(LedgerKind::Currency, "cur-2")?;
        assert_eq!(second, reserved + 1);
        Ok(())
    }

    #[test]
    fn exhaustion_at_range_boundaries() -> Result<(), AllocError> {
        let mut allocator = Allocator::new(InMemoryStore::new());
        allocator.reserve_specific(LedgerKind::System, SYSTEM_RANGE_END, "sys-last")?;
        assert_eq!(allocator.next_candidate(LedgerKind::System), None);
        assert_eq!(allocator.remaining_capacity(LedgerKind::System), 0);
        assert_eq!(
            allocator.allocate(LedgerKind::System, "sys-overflow"),
            Err(AllocError::Exhausted {
                kind: LedgerKind::System
            })
        );

        allocator.reserve_specific(LedgerKind::Currency, LEDGER_ID_MAX, "cur-last")?;
        assert_eq!(allocator.next_candidate(LedgerKind::Currency), None);
        assert_eq!(allocator.remaining_capacity(LedgerKind::Currency), 0);
        assert_eq!(
            allocator.allocate(LedgerKind::Currency, "cur-overflow"),
            Err(AllocError::Exhausted {
                kind: LedgerKind::Currency
            })
        );
        Ok(())
    }

    #[test]
    fn reserve_specific_rejects_zero_out_of_range_and_duplicates() -> Result<(), AllocError> {
        let mut allocator = Allocator::new(InMemoryStore::new());
        assert_eq!(
            allocator.reserve_specific(LedgerKind::System, 0, "zero"),
            Err(AllocError::OutOfRange {
                kind: LedgerKind::System,
                ledger_id: 0,
            })
        );
        assert_eq!(
            allocator.reserve_specific(LedgerKind::Currency, SYSTEM_RANGE_END, "wrong-range"),
            Err(AllocError::OutOfRange {
                kind: LedgerKind::Currency,
                ledger_id: SYSTEM_RANGE_END,
            })
        );
        allocator.reserve_specific(LedgerKind::Tenancy, 42, "tenant-a")?;
        assert_eq!(
            allocator.reserve_specific(LedgerKind::Tenancy, 42, "tenant-b"),
            Err(AllocError::Store(StoreError::AlreadyAllocated(42)))
        );
        Ok(())
    }

    #[test]
    fn alloc_error_display_is_descriptive() {
        let exhausted = AllocError::Exhausted {
            kind: LedgerKind::Currency,
        };
        assert_eq!(
            exhausted.to_string(),
            "ledger range for kind currency is exhausted"
        );
        let oor = AllocError::OutOfRange {
            kind: LedgerKind::System,
            ledger_id: 0,
        };
        assert_eq!(oor.to_string(), "ledger 0 is outside the system range");
    }
}
