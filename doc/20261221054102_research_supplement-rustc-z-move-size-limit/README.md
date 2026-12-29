# Research Supplement: `rustc -Z move-size-limit`

- **Batch**: `21513-b477` (`offset-producer-seat`, Track I: `I631-I633`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - `rustc_session::options` (`move_size_limit` CLI definition): https://doc.rust-lang.org/beta/nightly-rustc/src/rustc_session/options.rs.html
  - `rustc_session::Limits` (`move_size_limit` field): https://doc.rust-lang.org/beta/nightly-rustc/rustc_session/struct.Limits.html

## Overview

`-Z move-size-limit=<bytes>` is an unstable nightly `rustc` compiler flag (default: `None`, tracked in compiler session options and stored in `rustc_session::Limits`) that configures the byte-size threshold at which the `large_assignments` lint begins warning about oversized value moves and assignments.

## Mechanism and Compiler Integration

1. **Threshold Override**: Parsed via `parse_opt_number` into `Option<usize>` in `rustc_session::options`, overriding the crate-level `#![move_size_limit = "..."]` attribute when supplied on the compiler command line.
2. **Diagnostic Target**: Works with the `large_assignments` lint to surface stack-heavy `memcpy` moves (for example, returning or assigning large structs, arrays, or unboxed `async` state machines by value).
3. **Session Limits Grouping**: Lives in `rustc_session::Limits` alongside `recursion_limit`, `type_length_limit`, and `pattern_complexity_limit`, making it part of the tracked compiler session configuration.

## Relevance to `developing-today/code`

- **Stack-Frame Hygiene in Async Rust**: Running nightly checks with `-Z move-size-limit` flags oversized future or enum moves before they trigger stack overflows in deep async call graphs or worker threads with constrained stack sizes.
- **Targeted Boxing**: Identifying concrete move sites above a chosen byte budget lets developers selectively wrap hot large variants in `Box<T>` without blanket heap allocations.
