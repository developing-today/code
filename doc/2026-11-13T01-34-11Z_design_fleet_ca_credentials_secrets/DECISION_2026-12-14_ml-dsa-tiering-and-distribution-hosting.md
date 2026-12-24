# Decision record — 2026-12-14: ML-DSA tiering + distribution hosting classification

**Program epic:** #9155 · **Domain starters touched:** #9163 (roots, cross-signing), #9164 (issuers, AIA/CDP/CRL/OCSP, publication)
**Decided by:** Drew, 2026-12-14 ("yes to your call" on the tiering recommendation; hosting question asked and answered the same night)
**Precedence:** per this folder's intake note, Drew's current instructions outrank the v0.3 spec baseline and the intake binding constraints. This record is the ADR + acceptance trace for the departure below; nothing here authorizes production root generation, escrow, DNS changes, or live deployment — the #9155 gates are unchanged.

## 1. ML-DSA tiering (supersedes the flat ML-DSA-44 baseline for CA tiers)

The intake binding constraint "ML-DSA-44 is the baseline signature scheme" is amended for the CA hierarchy:

| Tier                    | Parameter set | NIST category |
| ----------------------- | ------------- | ------------- |
| Root                    | **ML-DSA-87** | 5             |
| Issuers / intermediates | **ML-DSA-65** | 3             |
| Leaves                  | **ML-DSA-44** | 2             |

ML-DSA-44 remains the floor (leaf tier, and the minimum anywhere ML-DSA appears). Rationale, in brief: the root is offline, signs rarely, lives 20 years, and is the most expensive tier to replace (rebuilding the cross-sign web and redistributing anchors); margin is cheapest exactly there. Forging a leaf requires breaking its issuer (Category 3), which is proportionate for 5-year issuers. Mixing parameter sets in one chain is permitted (FIPS 204 / X.509 impose no same-set rule).

Consequences:

- **The other roots stay roots.** Ed25519, P-256, RSA-4096, and the adopted IdP P-384 (#13658) remain self-signed trust anchors. Tiering runs vertically inside each family (P-384 root → P-256 issuers; RSA-4096 root → RSA-3072/2048 issuers; Ed25519 is single-parameter-set, flat). Nothing is demoted to intermediate.
- **Cross-signing is unchanged**: root level only, 9 cross-certs among the four design roots (13 root-level certs), P-384 backing-in per #13658/#9163. A cross-cert is path material, not an anchor; it does not change the subject root's status.
- **Sizes**: the cross-signed root web totals ≈30 KB as a bundle with an 87 root (≈20 KB with 44). A presented ML-DSA chain (leaf + issuer) is ≈12 KB. Distribution cost is one-time; verifiers follow one path.
- **Naming/slugs**: spec §5.1 examples and §4.1 path slugs that say `ml-dsa-44` for the root become `ml-dsa-87` (root), `ml-dsa-65` (issuers). This must land before any issuance: AIA/CDP URLs are immutable for the life of the containing certificate (§4.1), so the slug decision cannot be retrofitted.

## 2. Distribution URLs — verified present in the plan

Checked against `sources/fleet_architecture_spec_v0_3.md` §§4, 24.7–24.9 on 2026-12-14: the triple-mirror profile (primary `http://pki.developing.today`, secondary `http://pki.developing-today.com`, internal `http://pki.developing-today.internal`), the full path layout (`certs/roots|…`, `certs/cross/…`, `certs/issuers/…`, `certs/chains/…`, `crl/roots|…`, `crl/issuers/…`, `/ocsp`), the AIA-names-the-issuer construction rules, CDP-per-issuer rules (cross-cert serials tracked in the signer's CRL), MIME types, immutability, the real-signed-CRL-before-CDP rule, and the gated-OCSP rule are all specified. The hostname remains _proposed_ (spec §4.1, §43 table): DNS target, hosting, and CDN are operator-confirmed at provisioning time, behind the same gate as the roots.

## 3. Static vs dynamic, and hosting (GitHub Pages assessment)

**Classification:** everything under `/certs/…` and `/crl/…` is a **static, immutable file** — DER certificates, CRLs, certs-only CMS (`.p7c`), PEM chain bundles, trust bundles, and the human index. Publication is a batch file drop (spec §4.4 publish plan), so static hosting suffices for all AIA/CDP content. The **only dynamic element is OCSP** (`/ocsp`): a live responder signing status responses. OCSP is optional and gated (never embedded until a real authorized multi-issuer responder exists, §4.3/§24.7), so it is excluded from static hosting and, if ever deployed, runs as a separate service.

**GitHub Pages can host the two public mirrors' static content**, with these recorded caveats:

- **Enforce HTTPS must stay off** for the Pages site. With a custom domain, Pages serves plain HTTP when enforcement is disabled; the spec forbids redirecting AIA/CDP/OCSP retrieval paths to HTTPS (§4.1, §24.7). (The `*.github.io` address itself is HTTPS-only — the custom domain is the service address.)
- **Content types are not operator-configurable on Pages** (fixed extension map). `.crl`/`.p7c` map to the PKIX types in the standard MIME registry; `.crt` commonly maps to `application/x-x509-ca-cert` rather than the spec's `application/pkix-cert`. Most path-validation clients ignore MIME, but §4.1/§24.7 mandate content-type checks — Pages conformance must be verified at provisioning, and this is the most likely failure point. No custom cache-control either.
- Sizes are far inside Pages limits (whole root web ≈30 KB; 1 GB site / 100 MB per-file ceilings). Publishing by git push matches the §4.4 publish-plan/atomicity model, and the org must verify the domain in GitHub settings against takeover.
- **The `.internal` mirror cannot be Pages** (private-use DNS, §24.7) — it is hosted on internal infrastructure. If exact MIME control becomes a hard gate, static alternatives with header control (e.g. Cloudflare Pages `_headers`, or an R2/Workers static site) are drop-in replacements; the URL plan does not change.

**Status:** design/plan only. No DNS, hosting, or issuance action is taken or authorized by this record.

## 4. Amendment — 2026-12-14 (later): public mirrors split across providers

**Decided by:** Drew, 2026-12-14 (chose "Cloudflare for one mirror, GitHub Pages for the other"). The two public mirrors are hosted on **different providers**, so no single provider outage, policy change, or account problem takes down both public copies:

- **Primary — `pki.developing.today` → Cloudflare R2.** R2 over Pages for the primary because the publisher is a program (`fleet cert publish`, §4.4): content type is set per object at upload, so the spec's content-type checks (§4.1/§24.7, incl. `application/pkix-cert` for `.crt`) can be met exactly; cache-control is settable per object; a CRL refresh is an overwrite at a stable key. DNS route: delegate just the `pki.developing.today` subdomain as its own Cloudflare zone from Porkbun (smallest blast radius; a whole-zone move remains a separate option). Cloudflare's Always Use HTTPS must be scoped **off** for this host by configuration rule — retrieval paths stay plain HTTP and are never redirected (§4.1).
- **Secondary — `pki.developing-today.com` → GitHub Pages**, with the §3 caveats accepted for this mirror: Enforce HTTPS stays off, the org verifies the domain in GitHub settings against takeover, and the fixed Pages MIME map stands (`.crt` likely served as `application/x-x509-ca-cert` rather than `application/pkix-cert` — a known conformance risk carried by the secondary mirror only; clients that ignore MIME are unaffected). If content-type conformance ever becomes a hard gate on the secondary too, it moves to R2/Workers unchanged — the URL plan does not move.
- **Internal mirror — `pki.developing-today.internal`** is unchanged: internal infrastructure only, never public hosting.
- **OCSP (still gated, §3 unchanged):** the route recorded from the 2026-12-14 discussion for when OCSP is ungated is **pre-signed responses** — the issuer signs response batches in its own sessions and the edge holds no keys (algorithm-agnostic, incl. ML-DSA) — served by a Cloudflare Worker on the primary host alongside R2 (Worker route for `/ocsp`; R2 serves `/certs` and `/crl` on the same host). Live edge signing with a delegated responder key is the fallback only: WebCrypto covers ECDSA/RSA but not ML-DSA, so live signing cannot serve PQ issuers.

**Status:** design/plan only, same as §3. No DNS, hosting, or issuance action is taken or authorized by this amendment; provisioning remains operator-confirmed behind the #9155 gates.

## 5. Amendment — 2026-12-14 (later still): redirect carve-outs, single publish source, internal stance, OCSP placement

**Decided by:** Drew, 2026-12-14 ("amend the record with all of it"), following the §4 split.

- **Redirect carve-out (verified firsthand 2026-12-14):** the `developing.today` → `developing-today.com` redirect is a **wildcard** — it covers subdomains and preserves the path (`http://pki.developing.today/certs/` answered 307 to `developing-today.com/certs/`, and the `.com` apex in turn 307s to `news.developing-today.com`). Retrieval paths must never redirect (§4.1), and many AIA clients will not follow a redirect at all, so a pki host left under this wildcard would serve nothing. Both pki hosts escape the wildcard by having DNS of their own — the Cloudflare delegation (§4) for `pki.developing.today`, the Pages record for `pki.developing-today.com`. **Provisioning checklist item:** before any certificate embeds these URLs, verify firsthand that no redirect answers on either pki host for `/certs/…` and `/crl/…` paths.
- **Single publish source:** one dedicated artifacts repo is the publish target for `fleet cert publish` (§4.4). GitHub Pages serves that repo directly (the secondary mirror); a sync step on push mirrors the same tree into R2 with per-file content types (the primary mirror). One pipeline, one source of truth, two independent serving fronts — no hand-maintained copies on either side.
- **Internal mirror stance:** `pki.developing-today.internal` is **assumed dark/absent for now**; it does not block issuance or the public mirrors (certificates also carry the public mirrors). Later it is either stood up on internal infrastructure or given a DNS-level alias to a public mirror — an alias, never an HTTP redirect, so retrieval semantics stay per spec.
- **OCSP placement:** certificates name the **primary host's** `/ocsp` (`pki.developing.today/ocsp`) in AIA regardless of which mirror served the certificate — the URL is embedded in the certificate and both mirrors serve identical bytes, so the Pages mirror needs no dynamic element. If `/ocsp` must also answer on the secondary host, Cloudflare may front Pages for that subdomain with a Worker route taking only `/ocsp*` and passing every other path through to GitHub Pages.

**Status:** design/plan only, same as §§3–4. No DNS, hosting, repo creation, or issuance action is taken or authorized by this amendment.
