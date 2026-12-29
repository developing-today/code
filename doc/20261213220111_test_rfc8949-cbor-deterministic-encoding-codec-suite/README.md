# CBOR Deterministic-Encoding Codec Test Suite (RFC 8949 Section 4.2)

Test-suite record for any CBOR codec used in this fleet: deterministic
encoding (RFC 8949 §4.2) is what makes encoded CBOR safe to hash, sign,
and compare byte-for-byte. A codec that encodes the same value two
different ways — or accepts non-deterministic input where deterministic
input is required — silently breaks every digest, signature, and
deduplication check built on top of it. This record defines the suite
that proves a codec's deterministic mode, case by case.

Filed for developing-today/code#25232 (batch 21513-b127, Track C
follow-up; refs #21513, #18437, #20785). Source supplement:
research-supplement-rfc8949-cbor-major-types-deterministic-encoding-tags-21513-b127-v1.

## 1. Scope and method

In scope: every CBOR encoder/decoder in the repo (direct dependencies
used in deterministic mode, and any hand-rolled encoder). For each
codec, the suite runs in two modes: (a) encode — a value is encoded in
deterministic mode and the bytes are compared against the expected
byte string, exactly; (b) decode-strict — a byte string is offered to
the deterministic decoder and the expected accept/reject verdict is
recorded. A codec with no deterministic mode is recorded as "no
deterministic mode — finding", which is a completed result, not a gap
in this record. Expected bytes below are stated once, from the RFC,
and never derived from the codec under test (the codec is never its
own oracle).

## 2. Preferred serialization of integers and floats (§4.2.1)

Deterministic encoding requires the shortest form that preserves the
value ("preferred serialization", §4.2.1):

- [ ] Unsigned integers use the shortest argument encoding: 0–23 in
      the initial byte itself, then 24/25/26/27 additional lengths
      only when the value does not fit the shorter form. Cases:
      `0 → 00`, `23 → 17`, `24 → 1818`, `256 → 190100`,
      `1000000 → 1a000f4240`, `1844674407370951616 → 1bffffffffffffffff`
      is a bignum case (§4.2.1 core deterministic requirement) and
      must not appear as a plain major-type-0 encoding.
- [ ] Negative integers follow the same shortest-form rule on the
      encoded magnitude (-1 − n): `-1 → 20`, `-24 → 37`,
      `-25 → 3818`, `-1000 → 3903e7`.
- [ ] Floating-point values are shortened where lossless: a float64
      whose value is exactly representable as float32 is emitted as
      float32, and one exactly representable as float16 as float16
      (`0.0 → f90000`, `1.0 → f93c00`, `1.1 → fb3ff199999999999a`
      stays float64, `100000.0 → fa47c35000`). NaN is the canonical
      `f97e00`; infinities are `f97c00` / `f9fc00`. A codec that
      emits the input width unchanged fails this section.
- [ ] Integers never encode as floats and floats never silently
      narrow with precision loss: a shortening that changes the value
      is a failure, not an optimization.

## 3. Map key ordering (§4.2.1)

In deterministic mode, map keys are sorted in bytewise lexicographic
order of their deterministic encodings — not by type, not by numeric
value, not by insertion order:

- [ ] The canonical §4.2.1 example set encodes in exactly this key
      order: `10 (0a)`, `100 (1864)`, `-1 (20)`, `"z" (617a)`,
      `"aa" (626161)`, `[100] (811864)`, `[-1] (8120)`,
      `false (f4)` — i.e. shorter encodings sort before longer ones
      with the same leading bytes, and the suite asserts the full
      encoded map byte-for-byte, not key-by-key.
- [ ] The same map built by inserting keys in three different orders
      encodes to identical bytes every time (insertion-order
      independence).
- [ ] Keys of mixed major types interleave purely by encoded bytes;
      a codec that groups keys by type before sorting fails.

## 4. Indefinite-length rejection under deterministic mode (§4.2.2 / §4.2)

Deterministic encoding forbids indefinite-length items outright:

- [ ] The deterministic decoder rejects indefinite-length byte
      strings (`5f … ff`), text strings (`7f … ff`), arrays
      (`9f … ff`), and maps (`bf … ff`) with an error — never by
      silently re-encoding them into definite form.
- [ ] The deterministic encoder has no code path that emits an
      indefinite-length initial byte (`1f`, `3f`, `5f`, `7f`, `9f`,
      `bf`, `ff` as a length marker); streaming APIs either buffer
      to a definite length or refuse deterministic mode.
- [ ] Non-deterministic mode, where offered, is a separate explicit
      setting: the suite asserts the two modes are not conflated by
      a shared default.

## 5. Duplicate map keys

- [ ] The deterministic decoder rejects a map whose encoded form
      contains the same key twice (after deterministic decoding of
      the keys), or — where the codec's documented policy is
      last-wins — the suite records that policy as a finding:
      deterministic comparison of two maps is unsound under
      last-wins, because the surviving pair depends on input order.
- [ ] Duplicate keys that differ in encoding but are equal as values
      (e.g. `0a` and `1a0000000a` for the key 10, the second already
      non-preferred) are rejected on the non-preferred-encoding
      ground alone; the suite carries both variants so one rejection
      path cannot mask the other.
- [ ] The encoder cannot be made to emit a duplicate key from any
      map representation the language offers (including maps built
      by merging).

## 6. Verdict recording

Each case records: codec + version, mode, input, expected bytes or
verdict, observed bytes or verdict, pass/fail. The suite is green
only when every case in §§2–5 passes for a codec; a codec failing
any case is recorded here by name with the failing case, and any
fleet use of that codec in deterministic mode is a finding until
the case passes. Non-goals: pretty-printing, diagnostic notation,
and tag semantics beyond the deterministic requirements of §4.2
(tags, where present, must themselves be deterministically encoded —
preferred-serialization arguments, no indefinite content).
