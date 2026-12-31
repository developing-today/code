# Feed Reader core

This pure Roc package normalizes a small RSS 2.0 and Atom subset: feed
and entry titles, links, identifiers, and summaries. It does not fetch
URLs, store reading state, or parse arbitrary XML. It accepts literal,
unprefixed entry tags, keeps complete entries before a truncated entry,
and caps output at 100 entries. RSS titles and entries are taken from the recognized channel only.
RSS image titles and [text-input submit labels](https://www.rssboard.org/rss-specification#lttextinputgtSubelementOfLtchannelgt) are not channel titles.
The feed title comes from the header before
the first entry; an untitled feed is not named after one of its entries.
The first nonempty Atom `link` with `rel="alternate"` or no `rel` supplies
the entry link ([RFC 4287 §4.2.7.2](https://www.rfc-editor.org/rfc/rfc4287#section-4.2.7.2)).
Relations such as `self` and `enclosure` are not treated as article links.
Metadata from an entry’s optional Atom `source` block does not supply its
article title, ID, or link.
Entry URLs decode `&amp;` once so query separators are preserved; other
references and percent escapes are unchanged. Links are not fetched or validated.

Alias `package.roc` as `feed` in a consumer manifest, then use
`import feed.App` and `App.parse_feed(xml)`.

Run the [public-package consumer suite](tests/package.roc) (exposing `Consumer`) with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-feed-reader/tests/package.roc
```

The legacy `main.roc` entry still works for existing test commands.

Use `App.parse_feed_with_limit(xml, max_bytes)` (`Str, U64 -> Try(Feed, [TooManySourceBytes])`)
to reject oversized source before markup processing. The cap counts raw UTF-8
bytes (`Str.count_utf8_bytes`) including ignored comments (`<!--...-->`),
processing instructions (`<?...?>`), multibyte UTF-8 text, and trailing bytes;
it does not limit network downloads, which are outside this package. Delimiters
inside CDATA sections are preserved verbatim.

## Public API (`App`)

- `Entry`: `{ title : Str, link : Str, id : Str, summary : Str }`.
- `Feed`: `{ title : Str, entries : List(Entry) }`.
- `App.parse_feed : Str -> Feed` — strips ignored comments and processing
  instructions, then normalizes up to 100 RSS 2.0 or Atom entries.
- `App.parse_feed_with_limit : Str, U64 -> Try(Feed, [TooManySourceBytes])` —
  rejects inputs where `Str.count_utf8_bytes(xml) > max_bytes` with
  `Err(TooManySourceBytes)` before calling `parse_feed`.

## Testing

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-feed-reader/package.roc
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-feed-reader/tests/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-feed-reader/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-feed-reader/tests/package.roc
```

- [package.roc](package.roc) exports `[App]` with `3` inline `expect` assertions in [App.roc](App.roc).
- [tests/package.roc](tests/package.roc) imports this package via the `feed` alias and runs [tests/Consumer.roc](tests/Consumer.roc) (`41` `expect` assertions; `44` total across package and consumer tests).

## Host ABI & Platform Contract

- **Pure Roc library boundary:** [`package.roc`](package.roc) declares `package [App] {}` with zero external package dependencies, zero host imports, and zero runtime capabilities.
- **Distinct from host-bound app contracts:** Unlike Wasm guests targeting [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (Plaza ABI v1) or [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (Web Wasm ABI v1), or native stdio apps targeting [`pkgs/id/examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md), this package exports no host entry points (`layout`, `records`, `snapshot`, `restore`) and declares no capability `wants` (see [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — `id roc game`, scheduled daily at `07:17 UTC` (`17 7 * * *`) and on `workflow_dispatch` (`5`–`180` minute per-job timeouts).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — `id`, scheduled daily at `08:41 UTC` (`41 8 * * *`) and on `workflow_dispatch` (`5`–`60` minute per-job timeouts).
- [Patch-Series Exchange Protocol](../../../../doc/living/patch-series-exchange.md) — governs producer/consumer patch bundles for `pkgs/id/` changes.
