# id-qr

Encode QR payloads and decode a QR module matrix in Roc. The decoder expects identified, square, row-major modules, not a camera image or PNG. The caller owns scanning, presentation and any network use.

- [Qr](Qr.roc): ISO/IEC 18004 Versions 1–10 (`21x21`..`57x57`, `Qr.max_version == 10`, `Qr.quiet_zone == 4`) encoder, renderer, and matrix decoder.
  - **Types**: `EcLevel` (`L`, `M`, `Q`, `H`), `Mode` (`Auto`, `Alphanumeric`, `Byte`), `QrMatrix` (`{ version, size, ec, mask, mode, modules }`), and `QrError` (`DataTooLong`, `InvalidAlphanumeric`, `NonPortableUri`, `InvalidMatrixSize`, `InvalidFormatInfo`, `ReedSolomonError`, `UnsupportedMode`, `InvalidPayload`).
  - **Encoding**: `Qr.encode(text, ec)` (automatic `Alphanumeric`/`Byte` selection), `Qr.encode_with_mode(text, ec, mode)`, and `Qr.encode_d1_uri(uri)` (strips `?query` and `#fragment`, requires `id://any/graph/v2/`, encodes at `EcLevel` `M`, uppercasing when alphanumeric-safe so callers should compare normalised text).
  - **Inspection & rendering**: `Qr.to_matrix`, `Qr.module_at(qr, x, y)`, `Qr.version_size(version)` (`17 + 4 * version`), `Qr.module_count(qr)`, `Qr.dark_module_count(qr)`, `Qr.total_size_with_quiet(qr)` (`qr.size + 2 * Qr.quiet_zone`), `Qr.is_alphanumeric_text(text)` (non-empty ISO/IEC 18004 45-character set check), `Qr.renderable_shape(qr)`, `Qr.to_svg(qr)` (matching `id-core/src/qr.rs` with 4-module quiet zone), `Qr.to_halfblock(qr)` (Unicode half-blocks, 4-module quiet zone, no ANSI escapes), `Qr.to_halfblock_with_quiet(qr, qz)` (custom quiet zone), and `Qr.to_ascii(qr)` (`##`/`  ` with 4-module quiet zone); all three standard renderers return `""` if `renderable_shape` is false.
  - **Decoding**: `Qr.decode_matrix(modules, size)` validates size (`21..=57`), decodes 15-bit BCH format info (Hamming distance `<= 3`), unmasks and de-interleaves blocks, verifies GF(256) Reed-Solomon syndromes, and decodes `Alphanumeric`/`Byte` payloads.
  - **Error correction & format/version bits**: `Qr.gf_mul(a, b)` (GF(256) multiply mod `0x11D`), `Qr.rs_generator(ec_len)` (Reed-Solomon generator polynomial of degree `ec_len`), `Qr.poly_mul_linear(poly, root)`, `Qr.rs_remainder(data, gen, ec_len)`, `Qr.rs_verify_block(codewords, ec_len)` (verifies all Reed-Solomon syndromes are zero), `Qr.compute_format_bits(ec, mask)` (15-bit BCH(15,5) format word XOR `0x5412`), and `Qr.compute_version_bits(version)` (18-bit BCH(18,6) version word mod `0x1F25`, no XOR).

The [manifest](package.roc) declares no package dependencies; this code performs no host effects.

## Consumer example

Use `qr` as the alias in your package manifest (see [test manifest](tests/package.roc)). These excerpts are from the compiled [external consumer](tests/Consumer.roc).

```roc
import qr.Qr
```

```roc
expect {
    digest = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f"
    object = "id://any/graph/v2/obj/raw-blake3-256.${digest}"
    set_uri = "id://any/graph/v2/set/head/raw-blake3-256.${digest}/verbs=nest,reply/dir=in/count=4096"
    upper = "ID://ANY/GRAPH/V2/OBJ/RAW-BLAKE3-256.000102030405060708090A0B0C0D0E0F101112131415161718191A1B1C1D1E1F"
    match (Qr.encode_d1_uri(object), Qr.encode_d1_uri(set_uri)) {
        (Ok(small), Ok(large)) =>
            small.version == 5.U8 and small.size == 37 and
            large.version == 8.U8 and large.size == 49 and
            List.len(small.modules) == small.size * small.size and
            List.len(large.modules) == large.size * large.size and
            Qr.decode_matrix(small.modules, small.size) == Ok(upper) and
            Qr.decode_matrix(large.modules, large.size) == Ok(set_uri)
        _ => Bool.False
    }
}
```

## Testing

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-qr/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-qr/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-qr/tests/package.roc
```

The [test manifest](tests/package.roc) aliases `qr: "../package.roc"` and runs
[Consumer](tests/Consumer.roc) (5 `expect` assertions covering encoding,
rendering, and matrix decoding round-trips), alongside 19 inline `expect`
assertions in [Qr.roc](Qr.roc) (24 total). Reference vector generation and
cross-checking helpers live in [tests/reference_vectors.py](tests/reference_vectors.py).

## Host ABI & Platform Contract

- **Pure Roc library package:** [`package.roc`](./package.roc) declares `package [Qr] {}` with zero package dependencies, no `app.toml` manifest, and no direct host effects.
- **Host ABI boundary:** Runtime host entrypoints and memory/ABI contracts are owned by embedding apps and platforms documented in [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Capability & wants protocol:** Any runtime capability requests (`wants`) are negotiated by host applications under [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), never directly by this pure package.

## Scheduled CI & Fleet Registry

Automated checks and scheduled runs covering `pkgs/id` packages are tracked in
the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — `id`, scheduled daily at `08:41 UTC` (`41 8 * * *`), plus `workflow_dispatch` (`5`–`60` minute per-job timeouts).
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — `id roc game`, scheduled daily at `07:17 UTC` (`17 7 * * *`), plus `workflow_dispatch` (`5`–`180` minute per-job timeouts).
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.
