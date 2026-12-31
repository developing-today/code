# `id-social-api`

Unified pure-Roc cross-app contract for social apps: `forums` (legacy `phpbb`), `microblog` (legacy `twitter`), `irc`, and `photo-feed` (legacy `instagram`).

## Exported module

- `SocialApi`:
  - Types: `Surface`, `SocialRef`
  - `surface_app_id`, `parse_surface`: canonical surface mapping
  - `ref_uri`, `parse_social_ref`: canonical URI formatting and parsing
  - `to_hint`: build an `AutoHints.Hint` item

## Test

```sh
roc test --no-cache pkgs/id/packages/id-social-api/tests/package.roc
```
