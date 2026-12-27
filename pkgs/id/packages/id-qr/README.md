# id-qr

Encode QR payloads and decode a QR module matrix in Roc. The decoder expects identified, square, row-major modules, not a camera image or PNG. The caller owns scanning, presentation and any network use.

- `Qr`: produce a matrix from supported data, encode portable D1 references, and decode a matrix to text. Compare the normalised text for D1 references; an alphanumeric object URI can be uppercased by the encoder.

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
