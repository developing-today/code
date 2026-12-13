//! Pure identity and verification for one deterministic runtime memo.
//! A caller must supply a trusted visibility scope and trustworthy execution
//! receipts. This module does not run code, persist results, or authorize reuse.

const CALL_DOMAIN: &[u8] = b"id.runtime-memo.private-call.v1\0";
const RESULT_DOMAIN: &[u8] = b"id.runtime-memo.result.v1\0";
const MAX_ENTRYPOINT_BYTES: usize = 64;

/// Fixed digests supplied by the trusted host for a deterministic call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeMemoInput {
    /// Caller-selected authorized scope. This is not an authorization token.
    pub visibility_scope: [u8; 32],
    /// Exact guest program bytes.
    pub program: [u8; 32],
    /// Interpreter/engine profile and ABI identity.
    pub runtime_profile: [u8; 32],
    /// Exact state presented to the call.
    pub state: [u8; 32],
    /// Canonical input, including any explicit seed.
    pub input: [u8; 32],
}

/// Domain-separated identity for one scoped call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeMemoKey([u8; 32]);

/// Refusal for a malformed call or incompatible result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeMemoError {
    /// The entrypoint is empty, too long, or not a portable ASCII name.
    InvalidEntrypoint,
    /// The expected call identity is different.
    WrongCall,
    /// Actual spent fuel was greater than the caller's required ceiling.
    FuelCeiling,
    /// Candidate bytes do not match the memo's result digest.
    ResultMismatch,
}

impl RuntimeMemoKey {
    /// Derive a key without looking up or executing the call.
    ///
    /// # Errors
    /// Refuses an invalid entrypoint name.
    pub fn derive(input: RuntimeMemoInput, entrypoint: &str) -> Result<Self, RuntimeMemoError> {
        if entrypoint.is_empty()
            || entrypoint.len() > MAX_ENTRYPOINT_BYTES
            || !entrypoint.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-:/".contains(&b))
        {
            return Err(RuntimeMemoError::InvalidEntrypoint);
        }
        let mut hasher = blake3::Hasher::new();
        hasher.update(CALL_DOMAIN);
        for digest in [input.visibility_scope, input.program, input.runtime_profile, input.state, input.input] {
            hasher.update(&digest);
        }
        hasher.update(&(entrypoint.len() as u64).to_be_bytes());
        hasher.update(entrypoint.as_bytes());
        Ok(Self(*hasher.finalize().as_bytes()))
    }

    /// The fixed-length key, for use by a future memo store.
    #[must_use]
    pub const fn bytes(self) -> [u8; 32] {
        self.0
    }
}

/// Expected result metadata from a trusted execution. This does not prove
/// who ran the call or make an unverified receipt trustworthy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeMemoRecord {
    call: RuntimeMemoKey,
    fuel_spent: u64,
    result: [u8; 32],
}

impl RuntimeMemoRecord {
    /// Record bytes and fuel already verified by the execution host.
    #[must_use]
    pub fn from_execution(call: RuntimeMemoKey, fuel_spent: u64, result: &[u8]) -> Self {
        Self { call, fuel_spent, result: result_hash(result) }
    }

    /// Check a candidate result against the trusted record before reuse.
    ///
    /// # Errors
    /// Refuses the wrong call, exceeded fuel ceiling, or mismatched bytes.
    pub fn verify(
        &self,
        expected_call: RuntimeMemoKey,
        caller_fuel_ceiling: u64,
        candidate: &[u8],
    ) -> Result<(), RuntimeMemoError> {
        if self.call != expected_call {
            return Err(RuntimeMemoError::WrongCall);
        }
        if self.fuel_spent > caller_fuel_ceiling {
            return Err(RuntimeMemoError::FuelCeiling);
        }
        if self.result != result_hash(candidate) {
            return Err(RuntimeMemoError::ResultMismatch);
        }
        Ok(())
    }
}

/// Refusal from the caller-owned, in-memory memo slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeMemoSlotError {
    /// The call is outside the scope supplied when opening the slot.
    WrongScope,
    /// The result would exceed the configured payload limit.
    ResultTooLarge,
    /// The entrypoint or the stored execution record was refused.
    Memo(RuntimeMemoError),
}

/// Optional volatile storage for one trusted result. The host chooses the
/// scope and supplies execution metadata; the slot does not grant authority.
pub struct RuntimeMemoSlot {
    scope: [u8; 32],
    max_result_bytes: usize,
    entry: Option<(RuntimeMemoRecord, Box<[u8]>)>,
}

impl RuntimeMemoSlot {
    /// Open an empty slot scoped to a single caller-selected domain.
    #[must_use]
    pub const fn new(scope: [u8; 32], max_result_bytes: usize) -> Self {
        Self { scope, max_result_bytes, entry: None }
    }

    fn key(
        &self,
        input: RuntimeMemoInput,
        entrypoint: &str,
    ) -> Result<RuntimeMemoKey, RuntimeMemoSlotError> {
        if input.visibility_scope != self.scope {
            return Err(RuntimeMemoSlotError::WrongScope);
        }
        RuntimeMemoKey::derive(input, entrypoint).map_err(RuntimeMemoSlotError::Memo)
    }

    /// Store a trusted result and replace the old entry only on success.
    ///
    /// # Errors
    /// Refuses a different scope, invalid entrypoint, or excessive payload.
    pub fn store_execution(
        &mut self,
        input: RuntimeMemoInput,
        entrypoint: &str,
        fuel_spent: u64,
        bytes: &[u8],
    ) -> Result<(), RuntimeMemoSlotError> {
        let key = self.key(input, entrypoint)?;
        if bytes.len() > self.max_result_bytes {
            return Err(RuntimeMemoSlotError::ResultTooLarge);
        }
        self.entry = Some((RuntimeMemoRecord::from_execution(key, fuel_spent, bytes), bytes.into()));
        Ok(())
    }

    /// Borrow the exact recorded result. A different call within this scope
    /// is a cache miss, not eligibility to read the current entry.
    ///
    /// # Errors
    /// Refuses a different scope or invalid entrypoint, incompatible fuel
    /// ceilings, and bytes that fail record verification.
    pub fn lookup(
        &self,
        input: RuntimeMemoInput,
        entrypoint: &str,
        fuel_ceiling: u64,
    ) -> Result<Option<&[u8]>, RuntimeMemoSlotError> {
        let key = self.key(input, entrypoint)?;
        let Some((record, bytes)) = self.entry.as_ref().filter(|(record, _)| record.call == key) else {
            return Ok(None);
        };
        record.verify(key, fuel_ceiling, bytes).map_err(RuntimeMemoSlotError::Memo)?;
        Ok(Some(bytes.as_ref()))
    }

    /// Forget the remembered result without changing the slot's scope.
    pub fn clear(&mut self) {
        self.entry = None;
    }
}

fn result_hash(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(RESULT_DOMAIN);
    hasher.update(bytes);
    *hasher.finalize().as_bytes()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const INPUT: RuntimeMemoInput = RuntimeMemoInput {
        visibility_scope: [1; 32],
        program: [2; 32],
        runtime_profile: [3; 32],
        state: [4; 32],
        input: [5; 32],
    };

    #[test]
    fn every_bound_call_component_changes_the_key() {
        let key = RuntimeMemoKey::derive(INPUT, "view").unwrap();
        assert_eq!(key.bytes(), RuntimeMemoKey::derive(INPUT, "view").unwrap().bytes());
        assert_ne!(key, RuntimeMemoKey::derive(INPUT, "step").unwrap());
        for changed in [
            RuntimeMemoInput { visibility_scope: [6; 32], ..INPUT },
            RuntimeMemoInput { program: [6; 32], ..INPUT },
            RuntimeMemoInput { runtime_profile: [6; 32], ..INPUT },
            RuntimeMemoInput { state: [6; 32], ..INPUT },
            RuntimeMemoInput { input: [6; 32], ..INPUT },
        ] {
            assert_ne!(key, RuntimeMemoKey::derive(changed, "view").unwrap());
        }
    }

    #[test]
    fn entrypoint_limit_refuses_empty_and_nonportable_names() {
        assert!(RuntimeMemoKey::derive(INPUT, &"x".repeat(64)).is_ok());
        for invalid in ["", "two words", "activité", &"x".repeat(65)] {
            assert_eq!(RuntimeMemoKey::derive(INPUT, invalid), Err(RuntimeMemoError::InvalidEntrypoint));
        }
    }

    #[test]
    fn memo_refuses_wrong_scope_fuel_overrun_and_changed_bytes() {
        let call = RuntimeMemoKey::derive(INPUT, "view").unwrap();
        let memo = RuntimeMemoRecord::from_execution(call, 12, b"result");
        assert_eq!(memo.verify(call, 12, b"result"), Ok(()));
        assert_eq!(memo.verify(call, 150, b"result"), Ok(()));
        assert_eq!(memo.verify(call, 11, b"result"), Err(RuntimeMemoError::FuelCeiling));
        assert_eq!(memo.verify(call, 12, b"Result"), Err(RuntimeMemoError::ResultMismatch));
        let other = RuntimeMemoKey::derive(
            RuntimeMemoInput { visibility_scope: [8; 32], ..INPUT }, "view",
        ).unwrap();
        assert_eq!(memo.verify(other, 150, b"result"), Err(RuntimeMemoError::WrongCall));
    }

    #[test]
    fn private_slot_checks_scope_exact_call_and_fuel() {
        let mut slot = RuntimeMemoSlot::new(INPUT.visibility_scope, 16);
        assert_eq!(slot.lookup(INPUT, "view", 10), Ok(None));
        slot.store_execution(INPUT, "view", 10, b"original").unwrap();
        assert_eq!(slot.lookup(INPUT, "view", 10), Ok(Some(&b"original"[..])));
        assert_eq!(slot.lookup(INPUT, "step", 10), Ok(None));
        assert_eq!(slot.lookup(INPUT, "view", 9), Err(RuntimeMemoSlotError::Memo(RuntimeMemoError::FuelCeiling)));
        let other = RuntimeMemoInput { visibility_scope: [8; 32], ..INPUT };
        assert_eq!(slot.lookup(other, "view", 10), Err(RuntimeMemoSlotError::WrongScope));
        assert_eq!(slot.store_execution(other, "view", 10, b"other"), Err(RuntimeMemoSlotError::WrongScope));
        assert_eq!(slot.lookup(INPUT, "view", 10), Ok(Some(&b"original"[..])));
    }

    #[test]
    fn private_slot_preserves_old_result_on_oversize_then_replaces_and_clears() {
        let mut slot = RuntimeMemoSlot::new(INPUT.visibility_scope, 4);
        slot.store_execution(INPUT, "view", 1, b"1234").unwrap();
        assert_eq!(slot.store_execution(INPUT, "view", 1, b"12345"), Err(RuntimeMemoSlotError::ResultTooLarge));
        assert_eq!(slot.lookup(INPUT, "view", 1), Ok(Some(&b"1234"[..])));
        slot.store_execution(INPUT, "step", 1, b"next").unwrap();
        assert_eq!(slot.lookup(INPUT, "view", 1), Ok(None));
        assert_eq!(slot.lookup(INPUT, "step", 1), Ok(Some(&b"next"[..])));
        slot.clear();
        assert_eq!(slot.lookup(INPUT, "step", 1), Ok(None));
    }
}
