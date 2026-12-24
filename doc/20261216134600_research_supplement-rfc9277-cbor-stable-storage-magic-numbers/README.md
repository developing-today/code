# RFC 9277: On Stable Storage for Items in CBOR

- **Batch**: `21513-b253` (`Track C`, cells `C334`-`C336`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - M. Richardson, C. Bormann, "On Stable Storage for Items in Concise Binary Object Representation (CBOR)", RFC 9277 (Informational, August 2022): https://www.rfc-editor.org/info/rfc9277/
  - IANA CBOR Tags Registry: https://www.iana.org/assignments/cbor-tags

## 1. Problem: Identifying CBOR Files on Disk Without External Metadata

When CBOR data items travel over HTTP or CoAP, `Content-Type` / `Content-Format` headers identify the payload schema. When the same items are saved to stable storage (files on disk, archives, object stores), out-of-band media-type metadata is often lost. Generic CBOR has no mandatory file header, so OS inspection tools (such as `file(1)`) and generic parsers cannot distinguish a raw CBOR file -- or its application-specific format -- from arbitrary binary data.

RFC 9277 defines a structured way to place a **magic number** at the start of a CBOR file using CBOR tags so the file remains valid CBOR (or cleanly labeled non-CBOR) while exposing a deterministic leading byte prefix.

## 2. Core Envelope Tags (`55799`, `55800`, `55801`)

| CBOR Tag                       | Name                         | Purpose                                                                                                                                                    |
| ------------------------------ | ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`55799`** (`0xd9 0xd9 0xf7`) | Self-Described CBOR          | Wraps a single CBOR data item so tools recognize the file as CBOR; an inner application-specific tag identifies the exact document format.                 |
| **`55800`** (`0xd9 0xd9 0xf8`) | Self-Described CBOR Sequence | Marks a stored CBOR Sequence (RFC 8742) rather than a single root item.                                                                                    |
| **`55801`** (`0xd9 0xd9 0xf9`) | CBOR-Labeled Non-CBOR Data   | Outer tag wrapping an inner format tag and non-CBOR payload bytes so legacy or binary formats can reuse the same CBOR magic-number registration framework. |

## 3. Nested Format Tags & 4-Byte Tag Allocation

- **Outer + Inner Tagging**: A stored document typically encloses an application-specific tag inside Tag `55799` (Self-Described CBOR), yielding a fixed leading byte sequence that identifies both "this is CBOR" and "this is schema X" without breaking standard CBOR decoders.
- **IANA Registration & 4-Byte Tags**: RFC 9277 establishes guidance for registering 4-byte CBOR tags (and referencing RFC 9277 in the IANA CBOR Tags registration template) when formats want human-readable or distinct magic prefixes while staying compliant with CBOR's tag space.

## 4. Implementation Guidance

1. **Always check for Tag `55799` on file ingest**: Decoders reading CBOR from disk should accept and strip an outer Tag `55799` transparently, then dispatch on the inner format tag if present.
2. **Use Tag `55800` for appendable logs**: When storing streams of concatenated CBOR items (CBOR sequences), use Tag `55800` instead of wrapping the entire log in a single CBOR array so readers can stream incrementally without buffering the whole file.
