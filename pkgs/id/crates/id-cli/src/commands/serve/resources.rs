//! Advisory file-descriptor headroom check; never changes process limits.

const BASELINE_FDS: u64 = 128;
const FDS_PER_WORLD: u64 = 2; // FileJournal's journal and lock files.

fn estimated_fd_budget(worlds_enabled: bool, max_open_worlds: usize) -> u64 {
    let worlds = if worlds_enabled {
        u64::try_from(max_open_worlds).unwrap_or(u64::MAX)
    } else {
        0
    };
    BASELINE_FDS.saturating_add(worlds.saturating_mul(FDS_PER_WORLD))
}

fn is_below_budget(soft_limit: Option<u64>, budget: u64) -> bool {
    soft_limit.is_some_and(|limit| limit < budget)
}

/// Warn before opening stores/listeners if the inherited limit lacks estimated
/// headroom. This is an estimate, not a census or an admission-control policy.
pub(super) fn warn_if_low_nofile(worlds_enabled: bool, max_open_worlds: usize) {
    #[cfg(unix)]
    match soft_nofile_limit() {
        Ok(soft_limit) => {
            let budget = estimated_fd_budget(worlds_enabled, max_open_worlds);
            if is_below_budget(soft_limit, budget) {
                if let Some(limit) = soft_limit {
                    eprintln!(
                        "warning: RLIMIT_NOFILE soft limit {limit} is below estimated FD budget {budget}; \
                         raise the shell limit with ulimit -n or set systemd LimitNOFILE. \
                         This is advisory; startup will continue."
                    );
                    if worlds_enabled {
                        eprintln!(
                            "warning: FD estimate includes two descriptors per open world; \
                             reducing --world-max-open also reduces the estimate."
                        );
                    }
                }
            }
        }
        Err(error) => eprintln!(
            "warning: unable to read RLIMIT_NOFILE: {error}; \
             check ulimit -n or systemd LimitNOFILE for sufficient FD headroom."
        ),
    }
    #[cfg(not(unix))]
    let _ = (worlds_enabled, max_open_worlds);
}

#[cfg(unix)]
#[allow(unsafe_code)]
fn soft_nofile_limit() -> std::io::Result<Option<u64>> {
    let mut limit = std::mem::MaybeUninit::<libc::rlimit>::uninit();
    // SAFETY: getrlimit writes a complete rlimit to a valid, aligned pointer.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, limit.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: the successful getrlimit call initialized both fields.
    let limit = unsafe { limit.assume_init() };
    Ok((limit.rlim_cur != libc::RLIM_INFINITY).then_some(limit.rlim_cur as u64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// Oracle: infinity never warns; equality meets the estimate exactly.
    #[test]
    fn test_limit_boundaries() {
        assert!(!is_below_budget(None, u64::MAX));
        assert!(!is_below_budget(Some(128), 128));
        assert!(is_below_budget(Some(127), 128));
        assert!(!is_below_budget(Some(129), 128));
    }

    proptest! {
        /// Oracle: wider-integer reference calculation, clamped at u64::MAX,
        /// and the declared strict-comparison invariant for any finite limit.
        #[test]
        fn test_fd_budget_model(worlds in any::<usize>(), enabled in any::<bool>(), limit in any::<u64>()) {
            let reference = 128_u128 + if enabled { 2 * worlds as u128 } else { 0 };
            let expected = reference.min(u128::from(u64::MAX)) as u64;
            let budget = estimated_fd_budget(enabled, worlds);
            prop_assert_eq!(budget, expected);
            prop_assert_eq!(is_below_budget(Some(limit), budget), limit < expected);
        }
    }
}
