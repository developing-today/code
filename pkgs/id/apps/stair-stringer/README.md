# Stair Stringer Calculator

Enter `calc` followed by the total rise in millimetres, the step count and the going in millimetres. For example, `calc 2600 13 250` plans a staircase with a 2,600 mm total rise over 13 steps: each step rises 200 mm, the total run is 250 × 12 = 3,000 mm (the top step is the landing), the stringer length is √(2600² + 3000²) ≈ 3,970 mm, and the comfort value 2R + G is 650 mm — the top of the usual 600 to 650 mm comfort range.

The total rise must divide evenly by the step count so every step is identical. Total rise 100 to 10,000 mm, steps 2 to 100, going 100 to 600 mm. Invalid entries leave the previous plan intact.

## Workspace & ASCII Diagram

This `featured` utility includes `id-utility-kit` workspace support:

- Built-in stair presets: `templates`, `template <name>` (`deck`, `storey`, `compact`, `garden`, `attic`, `tall`)
- Saved presets: `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`
- History & undo/redo: `history`, `history clear`, `undo`, `redo`
- Pin & side-by-side compare: `pin a`, `pin b`, `pin a <seq>`, `pin b <seq>`, `pin clear`, `compare`
- Escape-free ASCII stair profile diagram (`<= 78` cols): `diagram` (alias `ascii`)
- Exports: `export csv`, `export md`, `export json`, `export graph`

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. Declared in `app.toml` (`id = "stair-stringer"`, `version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, route `/stair-stringer`, `wasm_bundle = "web/stair-stringer-web.wasm"`): `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `core/App.roc`; 25 inline `expect` checks). A host can save the canonical snapshot string, which restores strictly and falls back to the initial state on malformed input.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
