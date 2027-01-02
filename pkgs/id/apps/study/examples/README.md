# Practice SI prefixes

[si-prefixes.json](si-prefixes.json) is a v1 public deck (`{"v": 1, "cards": [...]}`) with 3 cards (`si-milli`, `si-micro`, `si-kilo`), each containing `id`, `front`, and `back`.

Enter `import ` followed by the full single line in [si-prefixes.json](si-prefixes.json). Enter `next`, answer the question aloud, and enter `show`. Grade your answer with `remember` or `miss`. After your first session, enter `day 1` and `next` to review again. The units in this example follow [NIST’s SI prefixes](https://www.nist.gov/pml/owm/metric-si-prefixes).

To send the cards to someone studying with Anki, run this from the repository root:

```sh
python3 pkgs/id/apps/study/tools/anki_text.py \
  < pkgs/id/apps/study/examples/si-prefixes.json > study-notes.txt
```

`anki_text.py` writes `#separator:Tab` and `#html:false` file headers followed by tab-delimited, `csv.QUOTE_ALL`-quoted `front`/`back` rows so Anki auto-detects the tab separator and plain-text mode. It strictly rejects stdin larger than 1 MiB (`1,048,576` bytes), top-level keys other than `{"v", "cards"}` or `v != 1`, empty `cards`, card keys other than `{"id", "front", "back"}` (preventing private or scheduling fields from leaking), blank `front`/`back` strings, and duplicate `front` prompts.

In Anki, import the UTF-8 file as **Basic**, mapping column 1 to Front and column 2 to Back. Two cards must have distinct prompts because Basic normally uses its first field to identify an imported note. The export contains only prompts and answers. To keep your ID review dates between hosts, transfer both your ID deck and its separate personal progress. [Anki text import](https://docs.ankiweb.net/manual/importing/text-files)

## Host ABI & Platform Contract

This example deck targets the parent [`study`](../README.md) app ([`app.toml`](../app.toml)):

- **Manifest identity & surface:** `id = "study"` (`Study Cards`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`), `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/study"`), `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, and `wasm_bundle = "web/study-web.wasm"`.
- **Purity & capability boundary:** [`../app.toml`](../app.toml) declares `purity = "pure"` and `permissions = []`, matching the pure guest `wants` contract (`"{}"`) governed by [`WANTS_PROTOCOL.md`](../../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../../examples/roc-world/ABI.md#capability-protocol). The JSON fixture [`si-prefixes.json`](si-prefixes.json) and offline exporter [`../tools/anki_text.py`](../tools/anki_text.py) require no host capabilities.
- **Host ABI targets:** The parent app binds [Plaza ABI v1](../../../examples/roc-world/ABI.md) (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1`, `plaza_state_codec_version() -> 1`), [`roc-web-wasm` ABI v1](../../../examples/roc-web-wasm/ABI.md) (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1`), and the native `x64musl` and `arm64musl` 3-callback [`roc-stdio`](../../../examples/roc-stdio/README.md) platform.

## Scheduled CI coverage

Scheduled validation for `pkgs/id/apps/study` and the `pkgs/id` workspace is tracked in the [Fleet Schedule Registry](../../../../../doc/fleet-schedule-registry.md) and runs via:

- [`.github/workflows/id-roc-game.yml`](../../../../../.github/workflows/id-roc-game.yml) (`id roc game`, daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`, with `5`–`180` minute per-job timeouts)
- [`.github/workflows/id-check.yml`](../../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts)
