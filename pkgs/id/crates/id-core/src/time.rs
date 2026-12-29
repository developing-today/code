//! Small time helpers shared by the sync protocol and the world runtime.
//!
//! Kept in its own ungated module so the crate builds without the `world`
//! feature (`crate::log_sync` and `crate::envelope_net` both need it).

/// Milliseconds since the Unix epoch; 0 if the clock is before it.
pub fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        // Saturates instead of wrapping; u64 milliseconds cover the
        // next ~584 million years, so saturation is unreachable in
        // practice and identical to the old cast for every real clock.
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}
