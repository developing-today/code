# `id-vault-api`

Public pure-Roc contract for `vault` (notes, wikilinks, embeds, and legacy `obsidian` URI aliases).

## Exported module

- `VaultApi`:
  - Types: `NoteRef`, `NoteLink`
  - `note_uri`, `wikilink`, `embed_link`: canonical formatting helpers
  - `parse_note_ref`: parses canonical `id.vault/v1:note:...`, legacy `id.obsidian/v1:note:...`, or `note:...`
  - `to_hint`: build an `AutoHints.Hint` item

## Test

```sh
roc test --no-cache pkgs/id/packages/id-vault-api/tests/package.roc
```
