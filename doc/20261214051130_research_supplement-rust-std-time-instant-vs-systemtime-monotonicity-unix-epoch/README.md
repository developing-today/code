# Research Supplement: Rust `std::time::Instant` vs. `SystemTime` -- Monotonicity, `UNIX_EPOCH` & Clock Skew

- **Batch**: `21513-b143` (`code-producer-seat`)
- **Track / Cells**: Track D (`D187`-`D189`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the semantic split between Rust's `std::time::Instant` (monotonic elapsed intervals) and `std::time::SystemTime` (non-monotonic wall-clock timestamps), including saturation vs. checked subtraction and `SystemTimeError` handling, from the official [Rust `std::time::Instant` documentation](https://doc.rust-lang.org/std/time/struct.Instant.html) and [Rust `std::time::SystemTime` documentation](https://doc.rust-lang.org/std/time/struct.SystemTime.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `Instant` Monotonicity & Subtraction Behavior

- **Monotonic Elapsed Measurement**: `Instant` represents a measurement of a monotonically non-decreasing clock intended for measuring elapsed durations and deadlines inside a single process (opaque; cannot be converted directly to a calendar timestamp).
- **Saturating vs. Checked Subtraction**: To tolerate OS/platform clock bugs on systems lacking strictly monotonic clocks, `Instant::duration_since`, `Instant::elapsed`, and `Sub` saturate to `Duration::ZERO` when the second instant is earlier than the first (whereas older Rust versions panicked). Because saturation can mask programming bugs where earlier and later instants are swapped (and future Rust versions may reintroduce panics), use **`checked_duration_since`** when inversion must be detected, or **`saturating_duration_since`** when zero-clamping is explicitly intended.

### 2.2 `SystemTime` Wall Clock, `UNIX_EPOCH` & Leap Seconds

- **Non-Monotonic Wall Clock**: `SystemTime` measures the OS wall clock for external interoperability (filesystems, logs, wire timestamps). Because NTP steps or admin adjustments can move the wall clock backwards, an operation occurring later in real time can record an earlier `SystemTime`.
- **Fallible Duration API (`SystemTimeError`)**: Comparing two `SystemTime` values (`duration_since`, `elapsed`) returns `Result<Duration, SystemTimeError>` rather than an infallible `Duration`, forcing callers to handle backwards clock jumps explicitly.
- **`UNIX_EPOCH` Anchor & Leap Seconds**: `SystemTime` is opaque; converting it to a human-readable or serialized timestamp computes `duration_since(UNIX_EPOCH)`. `SystemTime` does **not** count leap seconds; behavior near a leap second (slow, fast, stop, or jump) follows the host OS wall clock and must not be assumed uniform across platforms.

## 3. Architecture & Operational Guardrails

| Hazard                                                         | Root Cause                                                                                         | Guardrail                                                                                                                                             |
| -------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| Timeout/TTL loop stalls or expires prematurely during NTP step | Measuring elapsed durations or retry backoffs with `SystemTime::now()` instead of `Instant::now()` | Always use `Instant` for in-process timeouts, rate limiters, and latency histograms; reserve `SystemTime` strictly for external wall-clock timestamps |
| Silent zero-duration bug from swapped `Instant` operands       | Relying on implicit saturation in `a.duration_since(b)` or `a - b`                                 | Use `checked_duration_since` in invariants/tests and `saturating_duration_since` only where zero clamping is intentional                              |
| Unhandled panic on backwards clock jump                        | Calling `.duration_since(UNIX_EPOCH).unwrap()` or `start.elapsed().unwrap()` on `SystemTime`       | Handle `Err(SystemTimeError)` gracefully (e.g., clamp or log skew) whenever subtracting `SystemTime` values                                           |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Instant in `std::time` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/time/struct.Instant.html)
- [SystemTime in `std::time` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/time/struct.SystemTime.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent zero-duration bug from swapped `Instant` operands | Relying on implicit saturation in `a.duration_since(b)` or `a - b` | Use `checked_duration_since` in invariants/tests and `saturating_duration_since` only where zero clamping is intentional |
  | Unhandled panic on backwards clock jump | Calling `.duration_since(UNIX_EPOCH).unwrap()` or `start.elapsed().unwrap()` on `SystemTime` | Handle `Err(SystemTimeError)` gracefully (e.g., clamp or log skew) whenever subtracting `SystemTime` values |
