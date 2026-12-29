# Research Supplement: Rust `std::io::IoSlice`, `IoSliceMut` & Vectored Scatter-Gather I/O

- **Batch**: `21513-b134` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D175`-`D177`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes zero-copy scatter-gather I/O buffer wrappers and vectored read/write semantics from [Rust `std::io::IoSlice` Documentation](https://doc.rust-lang.org/std/io/struct.IoSlice.html) and [Rust `std::io::IoSliceMut` Documentation](https://doc.rust-lang.org/beta/std/io/struct.IoSliceMut.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Platform ABI Compatibility (`iovec` / `WSABUF`)

- **Zero-Allocation Scatter-Gather Buffers**: `IoSlice<'a>` (wrapping `&'a [u8]`) and `IoSliceMut<'a>` (wrapping `&'a mut [u8]`), stabilized in Rust 1.36.0, are guaranteed by `std::io` to be **ABI-compatible** with `iovec` on Unix platforms and `WSABUF` on Windows. Passing `&[IoSlice]` to `Write::write_vectored` or `&mut [IoSliceMut]` to `Read::read_vectored` maps directly to `writev`/`readv` (or Windows vectored equivalents) without copying disjoint headers and payloads into a contiguous staging buffer.
- **Trait Surface & Safety**: `IoSliceMut` implements `Deref`, `DerefMut`, `Send`, and `Sync` (while being `!UnwindSafe` due to mutable references), allowing safe slice inspection and mutation between syscalls without `unsafe` FFI casts.

### 2.2 Short Writes, Advancement & Partial Progress

- **Handling Short Vectored Operations**: Like `Read::read` and `Write::write`, `read_vectored` and `write_vectored` may transfer fewer total bytes than the sum of all buffer lengths (and default trait implementations fall back to operating on the first non-empty slice). Callers looping to complete a full transfer must advance across consumed buffers (`IoSlice::advance` panics if asked to advance beyond the end of a single slice, so multi-slice loops must skip fully consumed slices before partially advancing the next).

## 3. Architecture & Operational Guardrails

| Hazard                                    | Root Cause                                                                                       | Guardrail                                                                                                                                    |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------- |
| Silent data truncation on framing writes  | Assuming a single `write_vectored` call flushes all `IoSlice` segments atomically                | Loop until all slices are drained, tracking total bytes written and advancing slice cursors across short writes and `ErrorKind::Interrupted` |
| Panic in custom advancement loops         | Calling `IoSlice::advance(n)` with `n > slice.len()` across slice boundaries                     | Consume full slices first (`n -= s.len()`) before calling `advance` on the remaining head slice                                              |
| Unnecessary intermediate `Vec<u8>` copies | Concatenating protocol frames (length prefix + header + payload) before writing to sockets/files | Assemble `&[IoSlice::new(hdr), IoSlice::new(body)]` and dispatch via `write_vectored` when the underlying writer supports vectored I/O       |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`std::io::IoSlice` -- Rust Documentation](https://doc.rust-lang.org/std/io/struct.IoSlice.html)
- [`std::io::IoSliceMut` -- Rust Documentation](https://doc.rust-lang.org/beta/std/io/struct.IoSliceMut.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent data truncation on framing writes | Assuming a single `write_vectored` call flushes all `IoSlice` segments atomically | Loop until all slices are drained, tracking total bytes written and advancing slice cursors across short writes and `ErrorKind::Interrupted` |
  | Panic in custom advancement loops | Calling `IoSlice::advance(n)` with `n > slice.len()` across slice boundaries | Consume full slices first (`n -= s.len()`) before calling `advance` on the remaining head slice |
  | Unnecessary intermediate `Vec<u8>` copies | Concatenating protocol frames (length prefix + header + payload) before writing to sockets/files | Assemble `&[IoSlice::new(hdr), IoSlice::new(body)]` and dispatch via `write_vectored` when the underlying writer supports vectored I/O |
