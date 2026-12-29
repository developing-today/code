# Research Supplement: Rust `std::io::BufReader` & `BufWriter` -- Buffering, `flush` & `Drop` Semantics

- **Batch**: `21513-b118` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D154`-`D156`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes buffered I/O mechanics, `BufRead` abstractions, buffer-discard hazards, and `Drop`-time error handling from the Rust Standard Library documentation for [`std::io::BufReader`](https://doc.rust-lang.org/std/io/struct.BufReader.html), [`std::io::BufWriter`](https://doc.rust-lang.org/std/io/struct.BufWriter.html), and [`std::io::BufRead`](https://doc.rust-lang.org/std/io/trait.BufRead.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `BufReader<R>` & `BufRead`

- **Syscall Amortization**: `BufReader<R>` wraps any `Read` implementor (such as `File` or `TcpStream`) with an in-memory buffer (currently **8 KiB** default via `BufReader::new`, customizable via `with_capacity`), performing large, infrequent reads to amortize system-call overhead for small repeated reads. It provides no benefit when reading large blocks at once or reading from an already in-memory source like `Vec<u8>`.
- **`BufRead` Primitives**: Implementing `BufRead` exposes `fill_buf`/`consume`, `read_line`, `read_until`, `split`, and `lines`.
- **Buffer-Discard Data Loss**: Dropping a `BufReader<R>` discards any unread bytes sitting in its internal buffer. Creating multiple `BufReader` instances over the same underlying stream, or calling `BufReader::into_inner()` and then reading directly from the underlying reader without accounting for buffered bytes, causes silent data loss.

### 2.2 `BufWriter<W>`: `flush()`, `into_inner()`, `into_parts()` & `Drop`

- **Batched Writes**: `BufWriter<W>` buffers small writes in memory (currently **8 KiB** default) and flushes to the underlying `Write` when the buffer fills, when `flush()` is called, or when the `BufWriter` is dropped. (For newline-delimited interactive output, `std::io::LineWriter` flushes whenever `0x0a` / `\n` is written.)
- **Silent Error Swallowing on `Drop`**: Although `BufWriter`'s `Drop` implementation attempts to flush remaining buffered bytes, `Drop::drop` cannot return a `Result` -- any I/O error (such as `ENOSPC` or broken pipe) occurring during drop is **silently ignored**.
- **Explicit Error Propagation (`flush()` / `into_inner()`)**: Callers MUST call `writer.flush()?` or `writer.into_inner()?` before dropping a `BufWriter<W>` whenever write durability matters. `into_inner(self)` flushes the buffer and returns `Result<W, IntoInnerError<BufWriter<W>>>`, allowing recovery of both the error and the writer; `into_parts(self)` disassembles the writer into `(W, Result<Vec<u8>, WriterPanicked>)` without flushing.

## 3. Architecture & Operational Guardrails

| Hazard                                        | Root Cause                                                                                        | Guardrail                                                                                                         |
| --------------------------------------------- | ------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| Silent truncated file or lost socket payload  | Letting `BufWriter<W>` go out of scope without calling `flush()?` or `into_inner()?`              | Always call `writer.flush()?` (or `writer.into_inner()?`) before returning from any fallible write path           |
| Missing bytes after unwrapping `BufReader<R>` | Calling `BufReader::into_inner()` when unread bytes are still buffered in memory                  | Keep a single `BufReader` for the stream's lifetime, or drain `reader.buffer()` before unwrapping                 |
| Redundant double-buffering overhead           | Wrapping an in-memory `Cursor`/`Vec<u8>` or an already-buffered stream in `BufReader`/`BufWriter` | Only wrap unbuffered syscall-backed `Read`/`Write` types (`File`, `TcpStream`, pipes) when making small I/O calls |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`std::io::BufReader` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/io/struct.BufReader.html)
- [`std::io::BufWriter` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/io/struct.BufWriter.html)
- [`std::io::BufRead` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/io/trait.BufRead.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent truncated file or lost socket payload | Letting `BufWriter<W>` go out of scope without calling `flush()?` or `into_inner()?` | Always call `writer.flush()?` (or `writer.into_inner()?`) before returning from any fallible write path |
  | Missing bytes after unwrapping `BufReader<R>` | Calling `BufReader::into_inner()` when unread bytes are still buffered in memory | Keep a single `BufReader` for the stream's lifetime, or drain `reader.buffer()` before unwrapping |
  | Redundant double-buffering overhead | Wrapping an in-memory `Cursor`/`Vec<u8>` or an already-buffered stream in `BufReader`/`BufWriter` | Only wrap unbuffered syscall-backed `Read`/`Write` types (`File`, `TcpStream`, pipes) when making small I/O calls |
