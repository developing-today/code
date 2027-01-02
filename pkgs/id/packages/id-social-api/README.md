# `id-social-api`

Unified pure-Roc cross-app contract for social apps: `forums` (legacy `phpbb`), `microblog` (legacy `twitter`), `irc`, and `photo-feed` (legacy `instagram`).

## Exported module

- `SocialApi`:
  - Types: `Surface`, `SocialRef`
  - `surface_app_id`, `parse_surface`: canonical surface mapping
  - `ref_uri`, `thread_uri`, `post_uri`, `channel_uri`, `photo_uri`, `make_ref`: canonical URI formatting and constructors
  - `parse_social_ref`, `parse_shorthand_ref`: canonical, legacy-alias, and shorthand ref parsing
  - `to_graph_record`: emit newline-delimited ID-graph triples for a social ref
  - `to_hint`: build an `AutoHints.Hint` item

## Test

```sh
roc test --no-cache pkgs/id/packages/id-social-api/package.roc
roc test --no-cache pkgs/id/packages/id-social-api/tests/package.roc
```
