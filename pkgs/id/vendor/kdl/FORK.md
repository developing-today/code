# FORK.md — the developing-today fork of the `kdl` crate

**Origin.** `kdl-org/kdl-rs`, the `kdl` crate **v6.7.1**, taken from
the crates.io package (`kdl-6.7.1.crate`, sha256
`082ddf81b2acd76fe04412655d17befedfff1837db772f8e74c38050d25ed670`).
License Apache-2.0 (`LICENSE`, `NOTICE` retained). Selected as the
fork base by developing-today/code#5753 §3; design record
`doc/2026-11-16_decision_id5753_kdl_fork_section5.md`.

**Why a fork.** The KDL spec allows at most one type annotation, only
on node names and values. ID needs annotations on every part —
property keys and children blocks included (upstream Discussions
kdl-org/kdl#344 and #362, not adopted) — and several per part. The
change is a contained AST generalization in this crate and a
rebuild-everything proposition anywhere else (#5753 §3).

**Tracking upstream.** The fork keeps the upstream package name
(`kdl`), version (6.7.1), file layout, and test suite so upstream
releases diff cleanly against this tree. To update: download the new
release's `.crate`, diff it against this directory, and reapply the
fork changes below. The changes are deliberately concentrated: the
AST fields and accessors in `src/node.rs` / `src/entry.rs`, the
annotation-run parser (`tys`) and its three call sites in
`src/v2_parser.rs`, and the additive `src/kdlx.rs` module.

## Fork changes (Packet A, #5753)

Scaffolding:

- Vendored at `pkgs/id/vendor/kdl`, outside the id workspace
  (`[workspace] exclude` in `pkgs/id/Cargo.toml`), following the
  convention in `../README.md`. `publish = false`.
- `Cargo.toml` rewritten from upstream's `Cargo.toml.orig` with the
  workspace-inherited `miette` dependency resolved inline; the
  `[workspace]` and `[profile.dist]` sections and upstream's release
  tooling (`.github/`, `cliff.toml`, `Makefile.toml`,
  `dist-workspace.toml`, `README.tpl`, `Cargo.lock`) are not carried.
- No member of the id workspace depends on this crate yet; wiring it
  into the #5688 pipeline is Packet B.

AST (`src/node.rs`, `src/entry.rs`):

- `KdlNode.ty: Option<KdlIdentifier>` →
  `KdlNode.annotations: Vec<KdlIdentifier>`; same change for
  `KdlEntry`. Empty vec is the spec case.
- `KdlEntry` gains `key_annotations: Vec<KdlIdentifier>` (property
  keys had no annotation slot in the spec AST).
- `KdlNode` gains `children_annotations: Vec<KdlIdentifier>` beside
  `children` (children blocks had no annotation slot either).
- The upstream accessors keep working: `ty()` / `ty_mut()` address
  the first annotation, `set_ty()` replaces the list with a single
  annotation. New accessors: `annotations()` / `annotations_mut()` /
  `set_annotations()`, `key_annotations()` + mut/set variants,
  `children_annotations()` + mut/set variants.
- Serde (`de.rs` / `se.rs`) and the document API are unchanged in
  behavior: they read through `ty()`, i.e. the first annotation. The
  list-shaped serde surface is Packet B (design record Q3).

Parser (`src/v2_parser.rs`):

- New `tys` parser: a run of annotations wherever upstream parsed a
  single optional one (node name, values via `value()`, and the
  entry head in `node_entry()`). A run in front of a property key
  becomes its key annotations; a run in front of a value merges into
  the value's annotations.
- Children-block annotations: after a node's entries, an annotation
  run directly before `{` becomes the node's
  `children_annotations`.
- Annotation payloads stay exactly the spec's slot — one identifier
  inside the parens (design record Q1). Parameterized payloads from
  `pkgs/mappy/migrations/limit.kdl` (`object#book#author:BrianGriffin`)
  are quoted identifiers under KDL 2.0 rules, since `#` is not a bare
  identifier character; decomposition into triples is the conversion
  layer's job (Packet B), never parser grammar.

`kdlx` declaration (`src/kdlx.rs`, design record Q2):

- `KdlDocument::kdlx_declaration()` parses a first-node
  `kdlx version=1 extensions="…"` declaration; `KdlDocument::lint_kdlx()`
  warns (never errors) on extension use without a declaration, use
  beyond the declared tokens, and unknown declared tokens. Extension
  tokens: `multi-annotation`, `prop-key-annotation`,
  `children-annotation`.

Tests: upstream's suite is carried unmodified except for struct
literals updated to the new AST fields (`src/v2_parser.rs`,
`src/entry.rs`, `src/node.rs` unit tests). Fork behavior is covered
by `tests/fork_extensions.rs` and the unit tests in `src/kdlx.rs`.
The official KDL test-suite cases under `tests/test_cases/` run via
`tests/compliance.rs` (v2 parse, as upstream ships the harness);
v1 parsing is covered by the conversion tests in
`tests/fork_extensions.rs` and upstream's unit tests under the `v1`
feature. Note the one intentional divergence the harness does not
flag: `type_before_prop_key_fail.kdl` asserts the spec rejects an
annotation before a property key — the fork accepts it, as the
prop-key extension it exists to provide. (Upstream's harness only
checks cases that carry an `expected_kdl` file, so the case passes
vacuously; the divergence is recorded here rather than hidden by
removing the case.)

## Fork changes (Packet B, #5753): canonical JSON

`src/canonical.rs` (additive) converts between KDL 2.0 text and the
canonical JSON fixed by the #5906 contract
(`doc/2026-11-08_decision_id5906_kdl_json_contract.md`):
`kdl_to_canonical_json`, `canonical_json_to_kdl`, `canonicalize_json`,
and `KdlDocument::to_canonical_json` / `from_canonical_json`.

- Envelope `{"kdl":2,"nodes":[...]}`; nodes `{name, type|types, args,
  props, propTypes, children, childrenType|childrenTypes}` with empty
  parts omitted; values plain where JSON is exact, `{"$int":"…"}` past
  ±(2^53−1), `{"$float":"…"}` for `-0`, `inf`, `-inf`, `nan`; an
  annotated value is `{"type"|"types":…, "value":…}`.
- Canonical bytes per #5906 §3.6: compact, keys sorted by code point,
  minimal string escaping (`"`, `\`, controls as `\u00XX`), integral
  floats keep `.0`, one trailing newline. No serde_json dependency: a
  small strict JSON reader and writer live in the module.
- A leading `kdlx` declaration becomes `"$kdlx"` (#5753 decision
  record Q2) and is written back as the first node. A document that
  uses extensions without declaring them gets a synthesized
  `"$kdlx"` (#5906 I11), so its KDL rendering gains the declaration
  the lint asks for; that is the one structural normalisation.
- Refusals, each a `CanonicalError`: KDL parse errors, malformed JSON
  (including a repeated object key), any key or shape outside the
  contract, `"kdl"` other than 2, a repeated property key, an
  annotated empty children block, and a first node named `kdlx` that
  is not a plain declaration.
- Spelling choice: the property-key sidecar is #5906's `"propTypes"`.
  The #5753 decision record (Q3) names `"@key-annotations"` for the
  same slot in the document rendering; #5906 is the canonical JSON
  contract, so its name is used. Renaming is a one-line change if the
  records are reconciled the other way.

`src/value.rs` fix: the string writer now escapes the code points the
v2 grammar forbids literally (`U+0000–0008`, `U+000E–001F`, bidi
controls, `U+FEFF`) and the newlines a single-line string cannot hold
(`U+000B`, `U+0085`, `U+2028`, `U+2029`) as `\u{…}`. Upstream wrote
them raw, producing text its own parser rejects.

`src/v2_parser.rs` fixes: signed integers (decimal, hex, octal,
binary) put the sign into the digit string before conversion, so the
whole range parses; upstream parsed the magnitude then negated it, so
`i128::MIN`, which the writer emits, did not read back. Floats check
their digit runs as text instead of building an `i128`, so a mantissa,
fraction or exponent longer than 39 digits is no longer refused.

Tests: `tests/fork_canonical.rs` runs the #5906 §6 corpus in
`tests/canonical/` (`round_trip/` with golden JSON, `normalise/`,
`reject/` named by the expected error), the in-tree KDL files, and
property tests over 1,500 seeded generated documents (fixed point,
idempotence, Tier A facts through JSON and through KDL text, the
extension marker).

## Fork changes (Packet B, #5753): XML export

`src/xml.rs` adds `kdl_to_xml` and `KdlDocument::to_xml`, the one-way
export #5906 §4.1 specifies. The module docs give the mapping. Choices
the contract left open:

- Namespace `urn:x-developing-today:kdl-xml:1` (`KDL_XML_NAMESPACE`),
  root `<kdl:document kdl:version="2">`.
- Name escaping: each character that may not stand where it is becomes
  `_xHHHH_` (`_xHHHHHH_` past `U+FFFF`); a `_` followed by `x` is
  escaped too, so every `_x` begins an escape; names starting `xml`
  have their first character escaped; the empty name is `_x_`.
  `unescape_xml_name` reverses it.
- A property is an attribute `kdl:prop-<key>` only when its value is an
  unannotated string and its key is an XML name; otherwise it is a
  `<kdl:prop name="…">` element carrying `kdl:value-type`, `kdl:type`
  and `kdl:key-type`. Attributes cannot carry a type.
- The annotation separator is `,`; an annotation containing it is
  refused rather than exported ambiguously.
- Strings holding a character XML 1.0 cannot carry are refused.

`tests/fork_xml.rs` checks the output is well-formed (with `roxmltree`,
a dev-dependency), that it carries exactly the document's Tier A facts
for the round-trip corpus and the in-tree files, and each known lossy
edge.

## Fork changes (Packet B, #5753): YAML through canonical JSON

`src/yaml.rs`, behind the `yaml` feature (it adds the `yaml-rust2`
dependency for reading), implements #5906 §4.2: `kdl_to_yaml`,
`canonical_json_to_yaml`, `yaml_to_canonical_json`, `yaml_to_kdl`,
`KdlDocument::to_yaml` and `KdlDocument::from_yaml`. YAML is only a
serialiser swap over the canonical JSON, so the `$int`/`$float`
wrappers carry over unchanged.

- The emitter writes YAML 1.2 core schema in block style, with no
  anchors, aliases, merge keys or tags. A string is written plain only
  when it starts with an ASCII letter or `_`, holds only ASCII letters,
  digits, `_`, `-` and `.`, and is not one of `y n yes no on off true
  false null` in any case; every other string is double-quoted, so
  YAML 1.1 readers keep it a string too (the Norway problem).
- The reader resolves plain scalars by the 1.2 core schema and refuses
  anchors, aliases, merge keys, tags outside the core schema, core tags
  on values they do not describe, non-scalar keys, repeated keys, an
  empty stream and more than one document. `!!binary` becomes a
  `(base64)`-annotated string with whitespace removed.

`tests/fork_yaml.rs` (run with `--features yaml`) round-trips the
corpus and the in-tree files through YAML, and tests the risky
strings, the number wrappers, hand-written YAML and every refusal.

## Fork changes (Packet B, #5753): annotation payloads and triples

`src/payload.rs` implements the decision record's Q1.2–Q1.3 and the Q2
document metadata. `AnnotationPayload::parse` (also
`KdlIdentifier::payload`) reads an annotation by the convention
`path ( "#" segment )*`, where the path splits on `:` (empty segments
kept) and a segment is `key:value` or a positional value. It never
fails, and `render` gives the raw text back exactly.
`annotation_triples` emits, for the annotations on one statement
part: `annotation`, `position`, `name`, one `namespace` per path
segment before the name, the parameters, and always `payload` with the
raw text. `declaration_triples` gives `kdlx-version` and one
`extension` per token. The caller mints node identifiers; statement
identity is #5907's, not the fork's.

The record leaves "`param-position` on a per-parameter node" loose.
The reading here: one positional parameter is `(A, param, value)`;
with several, each is a node `P` with `(A, param, P)`,
`(P, param-position, i)` and `(P, value, value)`. Keyed parameters are
`(A, param:<key>, value)`.

## Known Packet B limits

- **KDL 2 only.** `"kdl":1` is refused and KDL input is parsed as
  2.0; `pkgs/mappy/migrations/limit.kdl` predates 2.0 and is reported
  as skipped by the in-tree test.
- **Not yet here:** the triple stream (#5907) is a later slice.

## Known Packet A limits

- **v1 surface is spec-only.** v1 documents parse through the
  upstream `kdlv1` crate (the `kdl` 4.7.0 package) and convert into
  this AST with zero-or-one annotations; the extension grammar is a
  v2 surface in Packet A. (The v1 grammar Drew's `limit.kdl`
  predates is not the fork's extension target; the record's examples
  are all 2.0-shaped.)
- **Format fidelity is first-annotation-exact.** The upstream format
  structs keep one annotation's inner whitespace
  (`before_ty_name` / `after_ty_name` / `after_ty` describe the first
  annotation). Additional annotations render canonically as `(name)`
  with no inner whitespace, and whitespace *between* annotations, and
  between a children annotation and its `{`, is normalized on
  render. AST round-trips are exact; byte round-trips are exact for
  all spec documents and for extension documents in canonical form.
- **Dead upstream files are carried as-is.** `src/v1_parser.rs`,
  `src/nom_compat.rs`, `src/query.rs`, and `src/query_parser.rs` are
  shipped in the crate but commented out of `src/lib.rs` upstream;
  they do not compile into the fork either and still mention the old
  AST. They are kept so upstream diffs stay clean.
