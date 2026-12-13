//! Pure identity and verification for one deterministic runtime memo.
//! A caller must supply a trusted visibility scope and trustworthy execution
//! receipts. This module does not run code, store data, or authorize reuse.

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
}
