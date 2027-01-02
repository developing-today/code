# Keeping a favorite ID portrait across releases

## Launchpad 0.11 implementation

A profile has one public avatar selection. Anyone viewing the profile can also open **ID presets** to see all three generated pictures and names, even if the owner chose a photo or alias. Clients derive all presets locally for every public ID, regardless of account age.

| Stored avatar                                                                                                                                                                     | Display                                 | Behavior on upgrade                            |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------- | ---------------------------------------------- |
| Empty string                                                                                                                                                                      | Follow latest, currently v2             | May change when the default edition changes    |
| `p1`                                                                                                                                                                              | Original mirrored seven-row ID mark     | Keeps the v1 pattern                           |
| `p2:` and eight digits                                                                                                                                                            | Pinned preset or customized v2 portrait | Keeps all eight v2 choices                     |
| `p3:` and ten digits                                                                                                                                                              | Pinned v3 portrait                      | Keeps eight shared traits plus frame and crest |
| One of 12 allowed symbols (`🌱`, `🦊`, `🐙`, `🦉`, `🐝`, `🐢`, `🌻`, `🪐`, `🌙`, `🌊`, `🍄`, `🦋`) or a 4,096-char Base64 (`[A-Za-z0-9+/]`) 32 × 32 raw RGB picture (3,072 bytes) | Owner’s chosen image                    | Independent of portrait generation             |

For a favorite dolphin wizard, choose **Keep my v2 preset** and save. To try different costumes, lock **Animal** and **Headwear**, reroll, then save the combination you like. Locks apply during the editing session. Saving persists the resulting choices, including unlocked ones. The roll and the lock checkboxes are transient. **Revert** restores the last saved selection while editing.

A pin fixes the art and palette family. The profile’s chosen hue and the viewer’s color preferences can still change how that art looks.

## Reproducing v2

Use the complete public ID, `u-` followed by 64 lowercase hexadecimal digits with a nonzero value. The canonical seed is zero. Rerolls use a nonzero random unsigned 32-bit integer. Compute each channel independently using ASCII, unsigned right shifts and multiplication modulo 2³².

```text
mix(id, channel, seed, edition = 2):
    input = "portrait/" + decimal(edition) + "/" + id + "/" + decimal(seed) + "/" + channel
    h = 2166136261
    for byte in input:
        h = u32((h XOR byte) * 16777619)
    h = u32((h XOR (h >> 16)) * 0x7feb352d)
    h = u32((h XOR (h >> 15)) * 0x846ca68b)
    return h XOR (h >> 16)

digit(channel) = lowercase_base36(mix(id, channel, seed) mod size(channel))
```

Append one zero-based digit per channel after `p2:`, following the frozen [v2 catalog](../../id-explorer/community/portraits.mjs).

| Channel | base | hat | outfit | gear | pose | effect | background | palette |
| ------- | ---- | --- | ------ | ---- | ---- | ------ | ---------- | ------- |
| Size    | 36   | 16  | 12     | 12   | 8    | 8      | 10         | 16      |

For example, `p2:11000000` selects Dolphin, Wizard and the first option in each remaining slot. Require exactly eight ASCII digits from `0-9a-z`. Reject out-of-range indices, extra characters, uppercase digits and unknown editions on write. Unassigned values remain reserved. Never reduce an incoming index modulo the catalog size. Modulo applies only during generation. The [compatibility tests](../../id-explorer/test/portraits.test.mjs) include an independent arithmetic oracle and boundary examples.

## Names and color

The [identity module](../../id-explorer/player/club/identity.mjs) reads the last six hex digits as a number N. The true hue is N modulo 360. Through 649999, `legacyAlias(N)` uses `names[N mod 8]` for `N < 10000` and `names[floor(N / 10000) mod 64]` for `10000..649999` (64 stems). Higher values pair 26 modifiers (`floor(index / 64)`) and 64 stems (`index mod 64`) where `index = floor(N / 10000) − 65`. The decimal suffix is N modulo 10000. A private nickname takes precedence for its viewer, then a public alias (`validName`: 1–20 chars matching `[\p{L}\p{N}][\p{L}\p{N} ._-]{0,19}`), then the generated name; `validAbout` caps bio text at 180 chars with no control, surrogate, bidi-control, or `U+2028`/`U+2029` characters. **Use name** copies a preset into the alias field for the owner to save separately.

The primary hue follows the profile unless the viewer requires true colors (`strict`). The secondary and three accents use the palette family and full-ID `tone` channel at seed zero (`portraitColors` supports `mode` values `"standard"` with `s = 78`, `"soft"` with `s = 52` and `+8` lightness, and `"bold"` with `s = 94`, over base lightness `58 + ((tone >>> 9) mod 9)`; `colorCSS` uses `[75, 65]`, `[54, 76]`, and `[94, 58]` with up to `+12` lightness lift around hue `240`). Similar colors and repeated names remain possible. Keep the short ID visible and compare full IDs for identity checks.

## Opt-in v3 migration

Follow latest stays on v2 during this rollout. V3 uses the same mixing function with domain `portrait/3/`. Append frame (six choices) and crest (eight choices) after palette in the frozen v2 order. The color tone still uses v2. V3 renderers add a border and badge to the original artwork.

- **Keep all in v3** preserves the eight current choices. The public ID supplies the new slots.
- **Keep locked in v3** starts with the v3 preset and overlays the selected v2 traits. The two catalogs share frozen keys and values. An unknown value stops inheritance.
- **My v3 preset** selects the independent v3 result. Choose **Customize portrait · v2** to drop the two new slots while preserving shared choices.
- **Revert** restores the saved avatar before saving. Saving replaces the previous custom recipe. Generated presets always remain available.

A later migration reads one complete recipe. Preserve old catalogs and renderers. Clients released before 0.11 may display a fallback for v3.

## Host ABI & Capability Boundary

Guest apps rendering or migrating versioned ID portrait recipes target three living Roc host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../examples/roc-world/ABI.md), [`host.zig`](../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../examples/roc-web-wasm/ABI.md) and [`host.zig`](../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../examples/roc-world/ABI.md#capability-protocol).
