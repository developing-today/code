# Stair Stringer Calculator

Enter `calc` followed by the total rise in millimetres, the step count and the going in millimetres. For example, `calc 2600 13 250` plans a staircase with a 2,600 mm total rise over 13 steps: each step rises 200 mm, the total run is 250 × 12 = 3,000 mm (the top step is the landing), the stringer length is √(2600² + 3000²) ≈ 3,970 mm, and the comfort value 2R + G is 650 mm — the top of the usual 600 to 650 mm comfort range.

The total rise must divide evenly by the step count so every step is identical. Total rise 100 to 10,000 mm, steps 2 to 100, going 100 to 600 mm. Commands are single-line and capped at 300 UTF-8 bytes; invalid entries leave the previous plan intact.

## Manifest and capabilities

Declared in `app.toml`:

- `id`: `"stair-stringer"`, `route`: `"/stair-stringer"`, `mode`: `"adapter"`
- `supported`: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- `default_surface`: `"semantic"`, `line_mode`: `true`, `wasm_bundle`: `"web/stair-stringer-web.wasm"`
- `purity`: `"pure"`, `permissions`: `[]` (`wants` returns `"{}"`)

## State and records

- Commands: `calc <rise_mm> <steps> <going_mm>`, `example`, `reset`, and `help`.
- `snapshot` emits the space-joined command words (`calc ...`, or `""` when uninitialized); `restore` replays inputs starting with `"calc "` via `update(init(0), 1, text)` and falls back to `init(0)` otherwise.
- `records` delegates to `Panel.records` (`app_id`, `title`, `lines`, `message`, `ok`).

## Hosts and checks

Each host uses the same pure Roc program (`core/App.roc`, 8 inline `expect` tests) and requests no permissions. From the repository root in the pinned ID build environment:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/stair-stringer/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/stair-stringer/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/stair-stringer/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/stair-stringer/stdio/build.sh
```

Build outputs: `program/stair-stringer.wasm`, `web/stair-stringer-web.wasm`, and `stdio/stair-stringer-stdio`.
