# RFC 9896: SVG in RFCs

- **RFC:** 9896 (Informational, Editorial Stream -- RFC Series Working Group / RSAB)
- **Published:** January 2026
- **Authors:** A. Rossi, N. Brownlee, J. Mahoney, M. Thomson
- **Obsoletes:** RFC 7996
- **DOI:** `10.17487/RFC9896`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9896/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Architectural Shift

RFC 9896 defines the policy for including Scalable Vector Graphics (SVG) diagrams in definitive RFCs and publication formats (as framed by RFC 9720). It carries forward the high-level editorial and accessibility goals of RFC 7996 while intentionally removing the requirement to conform to a fixed, static "SVG 1.2 RFC" profile or to embed specific profile-validation code inside an RFC.

Instead, RFC 9896 delegates operational authority for SVG vocabulary, tooling, validation rules, and rendering implementation to the **RFC Production Center (RPC)**. This decouples long-lived editorial policy from evolving web graphics standards and drawing-tool output.

## 2. Normative Policy Requirements (Section 2)

Every SVG included in an RFC MUST satisfy the following editorial and technical policy constraints:

1. **Textual Completeness and Consistency:** SVGs exist to clarify concepts and MUST NOT be the sole representation of normative or technical information. All concepts depicted in an SVG MUST be fully described in the accompanying prose, and the diagram MUST remain consistent with that text.
2. **No Animation or Interactive Features:** Diagrams MUST NOT contain animations or interactive controls. Limited reactive presentation adjustments (such as viewport scaling or dark/light mode adaptation) are permitted only when they do not alter the semantic meaning of the diagram.
3. **Self-Contained and Non-Executable:** SVGs MUST NOT contain pointers to external resources (such as external stylesheets, fonts, or linked images) and MUST NOT include executable scripts (such as embedded JavaScript or event handlers).
4. **Accessibility:** Diagrams SHOULD follow W3C Web Accessibility Initiative (WAI) guidelines so that content remains usable across color-vision differences, zoom/scaling and font-size adjustments, and assistive technologies such as screen readers (including meaningful text alternatives and structural semantics).
5. **Multiple Diagram Versions in RFCXML:** Authors MAY provide multiple versions of a diagram within RFCXML (per RFC 9720) to support different rendering targets (for example, SVG alongside an ASCII-art fallback).
6. **Vocabulary Evolution:** The acceptable SVG vocabulary and RPC implementation MAY evolve over time without strict backwards compatibility with earlier profile snapshots.
7. **Transparent Documentation and Communication:** The RPC documents acceptable SVG usage publicly and communicates policy or tooling changes to the community through established mailing lists.

## 3. RPC Implementation Guidance (Section 3)

When defining and maintaining concrete SVG validation and rendering rules, the RPC follows four operational principles:

- **Community Input:** Solicit feedback from RFC authors, tooling maintainers, and readers before adopting major SVG rule changes.
- **Public Rationale:** Explain the reasoning behind accepted and rejected SVG constructs publicly so authors understand failure modes.
- **Broad Tool Compatibility:** Aim to accept SVG output produced by widely used diagramming and vector-drawing tools with minimal manual rewriting.
- **Disallow-List Preference:** Prefer specifying what SVG features are **disallowed** (for example, scripts, animations, external references, unsafe constructs) rather than attempting to enumerate an exhaustive allow-list of every permitted element and attribute.

## 4. Security and IANA Considerations (Sections 4-5)

- **Security Considerations (Section 4):** RFC 9896 introduces no new security considerations beyond the policy prohibition on executable scripts and external resource references (which directly mitigates active-content and external-fetch risks in rendered RFCs).
- **IANA Considerations (Section 5):** No IANA actions are requested or required.

## 5. Verification Checklist for Tooling and Consumers

- [ ] SVG validator rejects `<script>`, inline event handler attributes (`on*`), SMIL/CSS animations, and external `href`/`xlink:href` references.
- [ ] Reactive styling (e.g., `prefers-color-scheme` or responsive `viewBox` scaling) preserves semantic equivalence without hiding labels or inverting meaning.
- [ ] Every RFCXML `<artwork type="svg">` block has corresponding descriptive prose and accessible `<title>`/`<desc>` metadata.
- [ ] Validation ruleset is maintained externally by the RPC as a disallow-oriented policy rather than hardcoded to RFC 7996's obsoleted SVG 1.2 RFC schema.
