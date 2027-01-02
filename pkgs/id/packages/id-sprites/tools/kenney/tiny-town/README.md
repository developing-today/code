# Tiny Town 1.1

[Kenney](https://kenney.nl/assets/tiny-town) released this pack under
[CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/). The original
[License.txt](License.txt) accompanies the sheet.

The [pinned ZIP mirror](https://raw.githubusercontent.com/bill2432/kenney-2d-mirror/0bad91b963b136b84068c03b000397c38b8c9390/packs/tiny-town.zip)
provided these two files. The ZIP SHA-256 is
`9768692dccff1d706408a5aedd6ca4f6cd1409506cbc84cb2f862919764be977`.

| Original file              | Local file  | Bytes | SHA-256                                                            |
| -------------------------- | ----------- | ----: | ------------------------------------------------------------------ |
| Tilemap/tilemap_packed.png | town.png    | 5,042 | `3a54d99ecde790d4fdea207a3644cf130fc56fa838f1beb1507c185a95b8e902` |
| License.txt                | License.txt |   567 | `c483c167cc3bdfe17c15f957ff847d409f64d81b410b28783636cf3b2b7814c5` |

The 192 × 176 PNG contains 132 tiles arranged in 12 columns and 11 rows.
Each tile is 16 × 16 pixels. The packed sheet has no gutter or margin.
Number tiles from 0 in reading order. Tile 37 starts at pixel (16, 48).

## Host ABI & Platform Contract

- **Static CC0 asset fixture:** This directory holds only the pinned raster sheet (`town.png`, `192 × 176`, `5,042` bytes) and `License.txt` (`567` bytes) consumed by the [`kenney`](../README.md) asset importers and the pure zero-dependency [`id-sprites`](../../../package.roc) Roc package (`package [Sprites, Gallery] {}`).
- **Distinct from host-bound app contracts:** Contains no executable guest module, exports no [Plaza ABI v1](../../../../../examples/roc-world/ABI.md) (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, paired startup profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`), [`roc-web-wasm` ABI v1](../../../../../examples/roc-web-wasm/ABI.md) (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), or native `x64musl` and `arm64musl` 3-callback [`roc-stdio`](../../../../../examples/roc-stdio/platform.roc) (`roc_init`, `roc_update`, `roc_view`; see [`roc-stdio/README.md`](../../../../../examples/roc-stdio/README.md)) callbacks, and declares no guest `wants` capabilities ([`WANTS_PROTOCOL.md`](../../../../../crates/id-caps/WANTS_PROTOCOL.md)).

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../../../../doc/fleet-schedule-registry.md) and runs via:

- [`.github/workflows/id-check.yml`](../../../../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts)
- [`.github/workflows/id-roc-game.yml`](../../../../../../../.github/workflows/id-roc-game.yml) (`id roc game`, daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`)
- [`doc/living/patch-series-exchange.md`](../../../../../../../doc/living/patch-series-exchange.md) (flat `r3` Drive patch-series exchange contract)
