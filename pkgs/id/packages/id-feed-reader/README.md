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

Run the public-package consumer with the pinned Roc compiler:

```sh
cd pkgs/id && roc test packages/id-feed-reader/tests/package.roc
```

The legacy `main.roc` entry still works for existing test commands.

Use `parse_feed_with_limit(xml, max_bytes)` to reject oversized source before
markup processing. The cap includes ignored comments and trailing bytes;
it does not limit network downloads, which are outside this package.
