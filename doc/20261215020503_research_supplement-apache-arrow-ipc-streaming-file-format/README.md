# Research Supplement: Apache Arrow IPC -- Streaming & File Format Framing

- **Batch**: `21513-b185` (`code-producer-seat`)
- **Track / Cells**: Track C (`C244`-`C246`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the [Apache Arrow Columnar Format Specification (v26.0.1)](https://arrow.apache.org/docs/format/Columnar.html) and the Rust `arrow_ipc` implementation ([`arrow_ipc/reader.rs`](https://arrow.apache.org/rust/src/arrow_ipc/reader.rs.html)), detailing the wire framing shared by the Arrow IPC Streaming Format and IPC File Format.

## 2. Encapsulated Message & Stream Framing (`C244`)

- **Zero-copy columnar exchange**: Arrow IPC serializes `Schema`, `DictionaryBatch`, and `RecordBatch` messages as self-describing encapsulated frames pairing Flatbuffers metadata with aligned raw memory buffers so readers can map buffers directly without row-wise deserialization.
- **Continuation marker and EOS sentinel**: Each encapsulated message begins with the 4-byte continuation token `0xFFFFFFFF` followed by a 32-bit little-endian metadata length. An end-of-stream (EOS) marker is encoded as the 8-byte sequence `0xFFFFFFFF 0x00000000` (continuation token followed by zero metadata length).

## 3. Streaming Format vs Random-Access File Format (`C245`)

- **IPC Streaming Format**: Consists of a `Schema` message, optional `DictionaryBatch` messages, a sequence of `RecordBatch` messages (`<RECORD BATCH 0> ... <RECORD BATCH n - 1>`), and an optional EOS sentinel (`0xFFFFFFFF 0x00000000`). Readers process batches sequentially without needing upfront batch counts.
- **IPC File Format (Feather v2)**: Wraps an embedded IPC stream between a magic header and a trailing Flatbuffers `Footer` that indexes the byte offsets and lengths of every `RecordBatch` and `DictionaryBatch`, enabling O(1) random-access seeking. A streaming reader can also read Arrow data directly from the embedded IPC stream while ignoring the IPC file footer.

## 4. Interoperability & Reader Edge Cases (`C246`)

- **Optional EOS tolerance**: Because the trailing `0xFFFFFFFF 0x00000000` EOS marker is optional at EOF in the IPC Streaming Format, stream readers must handle clean EOF immediately after the last `RecordBatch` as well as explicit EOS termination (which is essential when multiplexing multiple Arrow streams over a single byte transport).

## 5. Actionable Engineering Takeaways

1. **Always emit the `0xFFFFFFFF 0x00000000` EOS marker on multiplexed transports**: Allows downstream readers on persistent TCP sockets or gRPC streams to detect logical stream boundaries without closing the underlying connection.
2. **Use IPC File Format when random batch access is required, Streaming Format for pipelines**: Both share identical `RecordBatch` payloads, keeping memory layout zero-copy across disk and network stages.
3. **Validate Flatbuffers metadata lengths before allocating or slicing body buffers**: Prevents malformed or truncated IPC frames from triggering out-of-bounds reads.

## 6. References

- [Apache Arrow Columnar Format Specification (IPC Streaming & File Formats)](https://arrow.apache.org/docs/format/Columnar.html)
- [Apache Arrow Rust `arrow_ipc::reader` Source Documentation](https://arrow.apache.org/rust/src/arrow_ipc/reader.rs.html)
