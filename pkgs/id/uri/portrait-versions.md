# Keeping a favorite ID portrait across releases

## Launchpad 0.9 implementation

A profile has one public avatar selection. Anyone viewing the profile can also open **ID presets** to see both generated pictures and names, even if the owner chose a photo or alias. Clients derive both presets locally for every public ID, regardless of account age.

| Stored avatar | Display | Behavior on upgrade |
| --- | --- | --- |
| Empty string | Follow latest, currently v2 | May change when the default edition changes |
| `p1` | Original mirrored seven-row ID mark | Keeps the v1 pattern |
| `p2:` and eight digits | Pinned preset or customized v2 portrait | Keeps all eight v2 choices |
| Allowed symbol or 32 × 32 RGB picture | Owner’s chosen image | Independent of portrait generation |

For a favorite dolphin wizard, choose **Keep my v2 preset** and save. To try different costumes, lock **Animal** and **Headwear**, reroll, then save the combination you like. Locks apply during the editing session. Saving persists the resulting choices, including unlocked ones. The roll and the lock checkboxes are transient. **Revert** restores the last saved selection while editing.

A pin fixes the art and palette family. The profile’s chosen hue and the viewer’s color preferences can still change how that art looks.

## Reproducing v2

Use the complete public ID, `u-` followed by 64 lowercase hexadecimal digits with a nonzero value. The canonical seed is zero. Rerolls use a nonzero random unsigned 32-bit integer. Compute each channel independently using ASCII, unsigned right shifts and multiplication modulo 2³².

```text
mix(id, seed, channel):
    input = "portrait/2/" + id + "/" + decimal(seed) + "/" + channel
    h = 2166136261
    for byte in input:
        h = u32((h XOR byte) * 16777619)
    h = u32((h XOR (h >> 16)) * 0x7feb352d)
    h = u32((h XOR (h >> 15)) * 0x846ca68b)
    return h XOR (h >> 16)

digit(channel) = lowercase_base36(mix(id, seed, channel) mod size(channel))
```

Append one zero-based digit per channel after `p2:`, following the frozen [v2 catalog](../../id-explorer/community/portraits.mjs).

| Channel | base | hat | outfit | gear | pose | effect | background | palette |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Size | 36 | 16 | 12 | 12 | 8 | 8 | 10 | 16 |

For example, `p2:11000000` selects Dolphin, Wizard and the first option in each remaining slot. Require exactly eight ASCII digits from `0-9a-z`. Reject out-of-range indices, extra characters, uppercase digits and unknown editions on write. Unassigned values remain reserved. Never reduce an incoming index modulo the catalog size. Modulo applies only during generation. The [compatibility tests](../../id-explorer/test/portraits.test.mjs) include an independent arithmetic oracle and boundary examples.

## Names and color

The [identity module](../../id-explorer/player/club/identity.mjs) reads the last six hex digits as a number N. The true hue is N modulo 360. The generated name retains the old mapping through 649999. Higher values select a modifier and stem using floor(N / 10000) − 65. The decimal suffix is N modulo 10000. A private nickname takes precedence for its viewer, then a public alias, then the generated name. **Use name** copies a preset into the alias field for the owner to save separately.

The primary hue follows the profile unless the viewer requires true colors. The secondary and three accents use the palette family and full-ID `tone` channel at seed zero. Similar colors and repeated names remain possible. Keep the short ID visible and compare full IDs for identity checks.

## Proposed v3 migration

Keep each old generator, ordered catalog and renderer available on demand. A client can compute v1 or v2 without a server round trip. A future server could answer explicit edition requests using the same test vectors.

Offer three upgrade previews.

- **Keep** preserves the original code and renderer.
- **Inherit** starts with the new edition’s preset and overlays selected traits from the current portrait. Preserve all compatible traits by default, including the animal and hat. Map by stable semantic keys such as `animal.dolphin`, never by translated labels or old slot positions. If a selected item has no match, keep the previous portrait until the owner explicitly chooses a replacement.
- **Start fresh** uses the entire new catalog. The owner can reroll or lock individual choices before saving.

Save one complete target-edition recipe after confirmation. Each later migration reads that recipe once. A v2 → v3 → v4 history therefore needs no separate generators for every combination of editions. Define a wider encoding for larger catalogs under a new prefix. Deploy readers before writers. Older clients should preserve unfamiliar codes when editing unrelated fields and display a clearly labeled fallback.
