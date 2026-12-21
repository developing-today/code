# QR Code & D1 URI App (`qr`)

Pure multi-platform Roc app for ISO/IEC 18004 QR encoding/decoding (`id-qr`) and canonical D1 portable URI validation.

## Capabilities & Invariants

- **Pure**: `purity = "pure"`, `permissions = []`, `wants = "{}"`.
- **ISO/IEC 18004 QR Engine**: Uses `packages/id-qr` (`Qr.encode`, `Qr.encode_d1_uri`, `Qr.decode_matrix`, `Qr.to_svg`, `Qr.to_halfblock`, `Qr.to_ascii`).
- **D1 Canonical URI Validation**: Enforces lowercase `id://`, valid lowercase resolver hints, canonical decimals (no leading zeros), uppercase valid-UTF-8 percent escapes, `via=` query allowlist (max 8 hints), portable identity requirement (`id://any/...`) for QR transport, and v10-M carrier capacity bounds.
- **Resolution Collapse**: Unauthorized and lapsed resolutions collapse byte-identically to `unavailable`.
- **Integrity**: Matrix corruption is rejected with `ReedSolomonError`.

## Commands

- `encode <text>` — Encode arbitrary text into QR (EC level M).
- `encode_d1 <uri>` — Validate canonical D1 URI, require portable `id://any/...`, encode uppercase Alphanumeric (v5-M 101c obj, v8-M 185c head) or Byte mode.
- `validate_d1 <uri>` — Validate canonical D1 URI syntax and portability.
- `decode_roundtrip` — Decode current QR matrix back via `Qr.decode_matrix`.
- `corrupt_decode` — Flip a data module bit and verify `ReedSolomonError`.
- `format <svg|halfblock|ascii>` — Switch display format.
- `resolve <uri> <auth> <lapsed>` — Resolve D1 URI with indistinguishable `unavailable` collapse.
- `quit` — End session.

## Build & Test

```bash
roc test pkgs/id/apps/qr/core/main.roc
bash pkgs/id/apps/qr/program/build.sh
bash pkgs/id/apps/qr/web/build.sh
bash pkgs/id/apps/qr/stdio/build.sh
```
