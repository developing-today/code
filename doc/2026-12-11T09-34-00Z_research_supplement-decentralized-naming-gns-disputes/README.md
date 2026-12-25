# Supplement — Decentralized Naming, Anti-Squatting, and Homoglyph Defense for `id.ns.*/v1` (RFC 9498 GNS, DNSSEC, ENS, and UTS #39)

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track B record, §7.3–7.5 (`IDEA-0009`, `IDEA-0019`, `#9117`, `#9121`) — [`doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md`](../2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md)
- **Cells covered:** `B10`–`B12` (batch `21513-b10`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or official documentation URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track B §7 designs ID's human-readable namespace layer (`id.ns.*/v1`, `IDEA-0009`, `IDEA-0019`) around Zooko's Triangle, petnames, and Jini-leased name records without a global ICANN chokepoint. A term census of the frozen Track B record (`2026-12-11`) identifies three major gaps against deployed naming standards: `RFC 9498` / `GNU Name System` (`GNS`) appears **0** times, `DNSSEC` appears **0** times, and Unicode `TR39` (UTS #39 confusable security mechanisms) appears **0** times (despite 7 mentions of `confusable` and 4 of `squatting`).

## 2. RFC 9498 (The GNU Name System) — the IETF-standardized petname namespace

### History and mechanism

**RFC 9498 (The GNU Name System, November 2023, source S1)** is the only IETF-published specification that operationalizes Zooko's Triangle via local petname zones + transitive cryptographic delegation:

- Every user maintains a local root zone mapping memorable labels (petnames) to public keys (zone keys).
- Delegating a label (`PKEY` record) allows a user to resolve `chess.alice` by looking up `alice`'s zone key in their local store and then querying `chess` inside `alice`'s signed, encrypted DHT zone — preserving query privacy via **key blinding** so DHT relays cannot tell which name is being resolved (source S1).
- **Direct fit for `id.ns.*/v1`:** RFC 9498's separation of _local root petname_ from _delegated signed zone records_ is isomorphic to Track B §7.3's graph-native namespace records, and its **blinded-key lookup** solves a privacy leak Track B §7.4 does not address (a community hub seeing every plaintext world name a user looks up).

## 3. DNSSEC (RFC 9364) and ENS — key-rollover and squatting failure modes

### Learnings and failure modes

- **DNSSEC (RFC 9364, source S2)** proves that cryptographic name resolution rarely breaks on signature math — it breaks on **key rollover timing and expired `RRSIG` windows**. Whenever an operator rotates a zone signing key without overlapping old/new keys across the maximum TTL, cached resolvers hard-fail resolution globally. `id.ns.*/v1` must mandate dual-signed overlap windows (`>= 2 * max_ttl`) for namespace-authority key rotation.
- **Ethereum Name Service (ENS, source S3)** demonstrates what happens when a global flat namespace relies on auction/renewal fees alone: early speculators immediately squatted short dictionary words and brand names, pricing out ordinary communities and turning human names into financialized assets. Even with Jini leasing (Track B §7.5), any _global_ first-come-first-served namespace invites squatting; keeping human names **scoped to local petnames and community-curated directories** (like RFC 9498 zones) eliminates global squatting incentives by construction.

## 4. Homoglyph and confusable defense — Unicode UTS #39

### Failure mode and concrete rule

Track B §7 mentions `confusable` 7 times without specifying the normalization algorithm. Visual spoofing attacks (mixing Cyrillic `а` U+0430 with Latin `a` U+0061, zero-width joiners, or bidirectional override characters) let an attacker register a world name visually identical to a trusted petname.

- **Concrete rule for `id.ns.*/v1`:** Compute the **Unicode UTS #39 (`TR39`, source S4) `skeleton(X)`** canonical confusable key for every namespace label at registration and display time. Reject mixed-script confusables and invisible format controls at admission, and highlight visual-skeleton collisions in client UI whenever a delegated name collides with an existing local petname.

## 5. Annotations on the frozen Track B record

- **Annotation B10 (Track B §7.3–7.4 — Missing RFC 9498 GNS precedent):** `RFC 9498` / `GNS` appears **0** times in Track B. Adopting RFC 9498's blinded-key zone lookups and explicit `PKEY`-style delegation gives `id.ns.*/v1` a battle-reviewed IETF baseline for privacy-preserving petname resolution.
- **Annotation B11 (Track B §7.5 — Missing DNSSEC key-rollover overlap and ENS squatting lessons):** `DNSSEC` appears **0** times in Track B. Namespace-authority rotation requires dual-signed overlap windows (`>= 2 * max_ttl`), and anti-squatting must rely primarily on scoped local/community namespaces rather than global fee auctions.
- **Annotation B12 (Track B §7.3 — Missing normative UTS #39 `skeleton()` algorithm):** `TR39` appears **0** times in Track B despite 7 mentions of `confusable`. Pinning Unicode UTS #39 confusable-skeleton checking at admission and UI display makes homoglyph defense deterministic across all shells.

## 6. Verified sources (checked HTTP 200 on 2026-12-11)

- **S1.** IETF RFC 9498 — The GNU Name System (GNS): <https://www.rfc-editor.org/info/rfc9498/>
- **S2.** IETF RFC 9364 — DNS Security Extensions (DNSSEC): <https://www.rfc-editor.org/info/rfc9364/>
- **S3.** Ethereum Name Service (ENS) documentation (global registration and renewal mechanics): <https://docs.ens.domains/>
- **S4.** Unicode Technical Standard #39 (UTS #39) — Unicode Security Mechanisms (`skeleton` confusable detection): <https://www.unicode.org/reports/tr39/>
- **Repo primary:** `doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md` (§7.3–7.5).
- **Direct fit for `id.ns.*/v1`:** RFC 9498's separation of *local root petname* from *delegated signed zone records* is isomorphic to Track B §7.3's graph-native namespace records, and its **blinded-key lookup** solves a privacy leak Track B §7.4 does not address (a community hub seeing every plaintext world name a user looks up).
- **Ethereum Name Service (ENS, source S3)** demonstrates what happens when a global flat namespace relies on auction/renewal fees alone: early speculators immediately squatted short dictionary words and brand names, pricing out ordinary communities and turning human names into financialized assets. Even with Jini leasing (Track B §7.5), any *global* first-come-first-served namespace invites squatting; keeping human names **scoped to local petnames and community-curated directories** (like RFC 9498 zones) eliminates global squatting incentives by construction.
