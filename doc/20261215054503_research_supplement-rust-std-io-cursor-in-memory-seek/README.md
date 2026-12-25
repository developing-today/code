# Rust `std::io::Cursor<T>`: In-Memory `Read`, `Write`, `Seek`, and `BufRead`

- **Track / Cells**: Track D (`D253`, `D254`, `D255`)
- **Batch**: `21513-b192` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Trait Coverage

`std::io::Cursor<T>` wraps an in-memory byte buffer `T` together with a `u64` byte offset so generic I/O code expecting `Read`, `BufRead`, `Write`, or `Seek` (such as binary parsers, serializers, or unit tests for `std::fs::File` consumers) can operate directly on memory without OS syscalls.

- **`Read`, `BufRead`, and `Seek`**: Implemented for any `Cursor<T>` where `T: AsRef<[u8]>` (including `&[u8]`, `Vec<u8>`, `Box<[u8]>`, and `[u8; N]`).
- **`Write`**: Implemented specifically for mutable targets such as `Cursor<&mut [u8]>`, `Cursor<&mut Vec<u8>>`, `Cursor<Vec<u8>>`, and `Cursor<Box<[u8]>>`.

## 2. Position Semantics and Overwrite vs. Append Pitfall

- **Initial position is always `0`**: Calling `Cursor::new(vec)` starts at byte offset `0` even when `vec` is non-empty. Writing to `Cursor<Vec<u8>>` immediately **overwrites** existing bytes from index `0` rather than appending; callers that want to append must call `seek(SeekFrom::End(0))` or `set_position(vec.len() as u64)` first.
- **Seeking past the end**: `set_position(pos)` and `SeekFrom` allow positioning beyond the buffer's current length. Subsequent reads return `Ok(0)` (EOF), while writing to a growable `Cursor<Vec<u8>>` zero-fills the gap up to `pos` before appending the new bytes.
- **Fixed-capacity writes (`Cursor<&mut [u8]>`)**: Writes never allocate; if the remaining slice capacity is smaller than the input buffer, `write()` performs a short write (or returns `Ok(0)` when full), causing `write_all()` to return `ErrorKind::WriteZero`.

## 3. Buffer Access and Ownership Lifecycle

- **`position(&self) -> u64` / `set_position(&mut self, pos: u64)`**: O(1) infallible offset inspection and repositioning (in contrast to `Seek::seek`, which returns `io::Result<u64>`).
- **`get_ref(&self) -> &T` / `get_mut(&mut self) -> &mut T`**: Borrow the underlying buffer without consuming the cursor. Mutating the buffer's length through `get_mut()` does not automatically adjust the cursor's stored position.
- **`into_inner(self) -> T`**: Consumes the `Cursor<T>` and returns the owned buffer (for example retrieving the completed `Vec<u8>` after serialization).

## 4. Primary Sources

- Rust Standard Library Documentation (`std::io::Cursor`): https://doc.rust-lang.org/std/io/struct.Cursor.html
