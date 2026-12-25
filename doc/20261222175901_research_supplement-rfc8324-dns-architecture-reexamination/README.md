# Research Supplement: RFC 8324 -- DNS Privacy, Authorization, Special Uses, Encoding, Characters, Matching, and Root Structure

- **Programme**: `developing-today/code #20785` / `#21513` (`Refs #18437`)
- **Track / Items**: Track E (`E724-E726`)
- **Batch**: `21513-b546` (`offset-producer-seat`)
- **Primary Source**:
  - J. Klensin (February 2018), _DNS Privacy, Authorization, Special Uses, Encoding, Characters, Matching, and Root Structure: Time for Another Look?_, IETF RFC 8324 (Informational, Independent Stream): https://www.rfc-editor.org/info/rfc8324/

## 1. Scope and Architectural Framing (E724)

Published on the Independent Stream as an Informational architectural review, `RFC 8324` examines whether decades of incremental patches to the Domain Name System -- spanning privacy, authorization, special-use domain names, character encoding, matching rules, and root governance -- have strained the original 1980s DNS design assumptions to the point where structural rethinking is warranted.

Rather than proposing a single wire-level replacement, `RFC 8324` catalogs the recurring friction points that emerge whenever modern application protocols treat DNS simultaneously as a global directory, a human-facing identifier namespace, and an authorization substrate.

## 2. Three-Part Taxonomy of DNS Label Matching Anomalies (E725)

A core contribution of `RFC 8324` is decomposing DNS name-matching complexity into three distinct architectural layers:

1. **Part I -- Case Sensitivity and Basic Label Anomalies (Section 3.2)**:
   - DNS preserves ASCII case on output while performing case-insensitive matching for ASCII letters (`A-Z` / `a-z`), yet treats non-letter octets as exact binary matches. This hybrid behavior interacts subtly with compression, DNSSEC canonicalization, and non-ASCII encodings.
2. **Part II -- Non-ASCII ("Internationalized") Domain Name Labels (Section 3.3)**:
   - Layering Unicode onto an ASCII-centric protocol via client-side Punycode/IDNA transformations shifts normalization and validity checks out of the DNS protocol core and into heterogeneous application stacks.
3. **Part III -- Label Synonyms, Equivalent Names, and Variants (Section 3.4)**:
   - Human writing systems introduce script variants, visually confusable characters, and semantic synonyms that exact-label tree lookup cannot natively reconcile without external policy or zone-bundling conventions.

`RFC 8324` notes that earlier IETF work explored intermediate-layer resolution approaches (such as "Internet keywords" and IDN abstraction layers) to decouple user-facing naming semantics from raw DNS label matching.

## 3. Root Structure, Special Uses, Privacy, and Evolution (E726)

- **Single Hierarchy with a Centrally Controlled Root (Section 3.12)**: Tension arises between the operational coherence of a single global root and demand for local, private, or protocol-specific special-use namespaces (e.g., `.local`, `.onion`, internal enterprise roots) that do not fit cleanly into delegated global hierarchy.
- **Privacy and Authorization Pressures**: DNS was engineered for public, unencrypted, globally cacheable lookup; retrofitting query confidentiality, per-client authorization, and selective visibility conflicts with recursive caching and stateless UDP transport assumptions.
- **Newer Application Protocols and Evolution (Section 3.13)**: Modern applications increasingly overload DNS with service metadata, policy assertions, and discovery hints, expanding resolver attack surface and coupling application evolution to slow-moving DNS middleboxes.

## 4. Engineering Takeaways for Naming and Protocol Specifications

- **Separate Human Identifiers from Machine Lookup Keys**: Avoid overloading raw DNS labels with user-facing display or fuzzy-matching semantics; perform canonicalization and policy checks in an explicit upper layer.
- **Treat Special-Use Names Explicitly**: Specifications that carve out non-global or local-only suffixes must document resolver boundary behavior to prevent leakage toward the public root.
- **Account for Cache vs. Authorization Tension**: Any protocol relying on DNS for authorization or capability discovery must explicitly specify caching lifetime, DNSSEC/transport integrity, and failure-mode semantics.
