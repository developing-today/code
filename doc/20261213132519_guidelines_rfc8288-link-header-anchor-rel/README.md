# Guidelines — RFC 8288 Link header parsing, anchor handling, and relation types (#25029)

- Created: 2026-12-13 (UTC) · Kind: guidelines record · Issue: developing-today/code#25029
- Source supplement: `doc/20261213123100_research_supplement-rfc8288-web-linking-link-header-anchor-rel/README.md`
- Normative reference: RFC 8288 (Web Linking), with header-field combination per RFC 9110 §5.3.
- Scope: every fleet HTTP surface that emits or consumes `Link` headers — pagination
  (`rel=next/prev`), resource hints (`preload`, `preconnect`), and API navigation links.

## 1. Grammar first: a Link header is a list of link-values, not a comma list

ABNF (RFC 8288 §3):

```
Link        = #link-value
link-value  = "<" URI-Reference ">" *( OWS ";" OWS link-param )
link-param  = token BWS "=" BWS ( token / quoted-string )
```

The list rule (`#link-value`) means commas separate link-values, **but a comma is a
separator only when it appears outside both the `<...>` URI delimiters and any
quoted-string parameter value**. A parser that splits the header on every comma is
broken; two fleet-relevant counterexamples:

- URI with a comma in the query: `Link: <http://example.com/items?ids=1,2,3>; rel="next"` —
  one link-value, not two.
- Quoted title with a comma: `Link: </items?page=2>; rel="next"; title="Page 2, of 9"` —
  the comma inside the quoted-string is data.

### Parsing rules (normative for fleet parsers)

1. Scan character by character with three states: normal, inside `<...>`, inside
   quoted-string. Inside a quoted-string, a backslash quoted-pair (`\"`, `\\`, `\,`)
   escapes the next character and never ends the string or splits the list.
2. Split link-values only on commas seen in the normal state. Split parameters only
   on `;` seen in the normal state (a `;` inside `<...>` is legal URI data, e.g. matrix
   parameters: `<http://example.com/a;b>; rel="alternate"`).
3. Unquote quoted-string parameter values, resolving quoted-pairs, before comparing
   or storing them. Never compare raw (still-quoted) parameter text.
4. Multiple `Link` header fields in one response are equivalent to a single field
   with all values combined in order (RFC 9110 §5.3 list combination). Consumers
   must merge all instances before parsing; producers may emit either form.
5. Malformed link-values (unterminated `<`, unterminated quote) are skipped, never
   fatal: one bad link must not discard the remaining well-formed links in the field.

## 2. Context and anchor: the anchor parameter overrides the context IRI

Every link has a **context IRI** (the subject of the link) and a **target IRI**
(the `<...>` value).

- Default context: the IRI of the resource that returned the header (the effective
  request URI, after redirects), unless the enclosing representation states another
  base (e.g. an HTML `base` element for in-document links).
- The `anchor` parameter, when present, **overrides** the context: the link is then
  a statement about the anchor IRI, not about the responding resource.
  `Link: </style.css>; rel="stylesheet"; anchor="/pages/2"` asserts the stylesheet
  relation for `/pages/2`, even when the header arrived on another response.
- Both the target IRI and the `anchor` value are URI-References: resolve each
  against the **context determination base** — resolve the anchor against the
  default context first, then resolve the target against the resulting context.
  Resolving the target against the raw request URI when an anchor is present is a
  conformance bug.
- Consumers that only follow navigation relations (`next`, `prev`, `self`) may
  ignore links whose anchor names a different resource than the one they asked
  about; they must not silently re-attribute such a link to the responding resource.

## 3. Relation types: registered names vs extension URIs

The `rel` parameter value is a space-separated list of relation types; each entry
is independently either:

- **Registered**: a short ASCII token from the IANA Link Relation Types registry
  (e.g. `next`, `prev`, `self`, `stylesheet`, `preload`). Registered names contain
  no colon. They are case-insensitive and serialised in lowercase; consumers must
  compare them after ASCII case-folding (`rel="Next"` is the `next` relation).
- **Extension**: an absolute URI (which necessarily contains a colon, e.g.
  `rel="http://example.com/rels/parent"`). Extension types are compared as URIs —
  character-for-character after URI normalisation rules, **not** case-folded as
  tokens. A consumer must never mistake an extension URI for a registered name or
  truncate it at the first colon or slash.

Rules:

1. Split `rel` on spaces only after unquoting; test each token independently.
2. A link matches a query for relation R if **any** token in its `rel` list equals R
   under that token's own comparison rule.
3. Producers use a registered name whenever one exists; extension URIs are for
   relations with no registered equivalent, and should be dereferenceable.
4. Unknown relation types (registered-looking or URI) are ignored by consumers,
   never an error — the registry grows over time.

## 4. Target attributes

- Recognised hint attributes (`hreflang`, `media`, `type`, `title`, `title*`) are
  advisory. `title*` (RFC 8187 encoding) overrides `title` when both are present.
- Unrecognised parameters are extension attributes: preserve-or-drop is a local
  choice, but they must never change how `rel`, `anchor`, or the target are read.
- The historical `rev` parameter is deprecated (RFC 8288 §3.1): producers must not
  emit it; consumers ignore it.

## 5. Verification checklist (the three checks issue #25029 names)

| #   | Check                                   | Pass condition                                                                                                                          |
| --- | --------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Commas inside `<URI>` or quoted `title` | Parser returns one link-value for each counterexample in §1; no phantom links, no truncated URIs/titles                                 |
| 2   | Anchor context override                 | Link with `anchor` is attributed to the anchor IRI; target resolution uses the anchor as base (§2)                                      |
| 3   | Registered vs full-URI rel types        | `rel="Next"` matches `next`; `rel="http://example.com/rels/parent"` matches only that exact URI relation and is not folded or truncated |

Minimum test vectors for any fleet Link parser:

```
Link: <http://example.com/items?ids=1,2,3>; rel="next"; title="Page 2, of 9"
  -> 1 link, target http://example.com/items?ids=1,2,3, rel {next}, title "Page 2, of 9"
Link: </a;b>; rel="alternate", <http://example.com/rels/parent>; rel="http://example.com/rels/parent"
  -> 2 links; second link's rel is the extension URI, not a registered name
Link: </style.css>; rel="stylesheet"; anchor="/pages/2"   (response for /pages/1)
  -> context /pages/2, target resolved against /pages/2
```

## 6. Fleet application

- Pagination consumers (API clients, journal/world browsers) implement §1 and §5
  before following `next`/`prev`; a comma-bearing cursor URL is the motivating case.
- Resource-hint emitters use registered names only (`preload`, `preconnect`,
  `dns-prefetch`) and emit one link-value per hint rather than comma-joining by hand.
- Any new hand-rolled Link parser is a defect: extend the shared parser and add the
  §5 vectors to its tests instead.

Author: Archer lane 0707-L (charlie ADVANCE 2026-12-13), for code#25029.
