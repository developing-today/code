# Research Supplement: Hessian 2.0 Binary Serialization -- Chunking & Reference Maps

- **Batch**: `21513-b172` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C226`-`C228`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the [Hessian 2.0 Serialization Protocol Specification](http://hessian.caucho.com/doc/hessian-serialization.html) (and cross-language RPC context from [Apache `dubbo-go-hessian2`](https://github.com/apache/dubbo-go-hessian2)), covering Hessian 2.0's dynamically-typed single-pass wire design, 16-bit chunked binary/string framing, compact class-definition tables, and circular object-graph reference maps.

## 2. Primitive Types & Chunked Binary/String Framing (`C226`)

- **Self-describing primitive set**: Hessian 2.0 requires no external schema and defines 8 primitive types: raw binary data, `boolean`, 64-bit millisecond `date`, 64-bit `double`, 32-bit `int`, 64-bit `long`, `null`, and UTF-8 string.
- **Chunked binary (`b` / `B`) and strings (`R` / `S`)**:
  - Raw binary payloads are split into chunks with a 16-bit unsigned length (`256 * b1 + b0`), tagged with `0x62` (`'b'`) for non-final chunks and `0x42` (`'B'`) for the final chunk (with compact inline lengths `[0x20-0x2f]` for short binary blobs).
  - UTF-8 strings use `0x52` (`'R'`) for non-final chunks and `0x53` (`'S'`) for the final chunk, where the 16-bit chunk length counts **16-bit Unicode characters** (not raw UTF-8 bytes) and chunks MUST NOT split surrogate pairs.

## 3. Compact Class Definitions & Three Internal Reference Maps (`C227`)

- **Three reference maps**: Hessian 2.0 maintains three separate stream-scoped reference tables:
  1. **Object/list reference map** (maps, lists, and object instances, numbered from `0` in read order).
  2. **Class definition reference map** (compact object definitions storing the type string, field count, and field names once so subsequent instances serialize only their field values by integer definition index).
  3. **Type (class name) reference map** (reused by compact fixed-length typed lists).

## 4. Circular Graph References (`ref ::= 0x51 int`) (`C228`)

- **Supporting cyclic object graphs**: Writers `MAY` emit `ref` (`0x51` followed by an integer index) referencing an earlier map, list, or object, and parsers `MUST` recognize `ref` anywhere a map, list, or object is expected.
- **Pre-registration requirement**: Because `ref` can point to an _incompletely read_ ancestor (such as a circular linked list referencing its head before the tail finishes decoding), decoders must allocate and insert each map, list, or object into the object reference array _immediately upon reading its header_, before populating its elements or fields.

## 5. Actionable Engineering Takeaways

1. **Count 16-bit UTF-16 code units, not UTF-8 bytes, when framing Hessian string chunks**: Miscounting multi-byte characters or splitting surrogate pairs across `'R'`/`'S'` boundaries corrupts cross-language decoders.
2. **Pre-insert container shells into the reference table before recursing**: Required to decode cyclic graphs without infinite recursion or off-by-one reference indices.
3. **Cap reference-table growth and nesting depth on untrusted inputs**: Dynamic self-describing object graphs and class definitions require explicit decode-side resource limits.

## 6. References

- [Hessian 2.0 Serialization Protocol Specification (Caucho)](http://hessian.caucho.com/doc/hessian-serialization.html)
- [Apache `dubbo-go-hessian2` Repository](https://github.com/apache/dubbo-go-hessian2)
- **Pre-registration requirement**: Because `ref` can point to an *incompletely read* ancestor (such as a circular linked list referencing its head before the tail finishes decoding), decoders must allocate and insert each map, list, or object into the object reference array *immediately upon reading its header*, before populating its elements or fields.
