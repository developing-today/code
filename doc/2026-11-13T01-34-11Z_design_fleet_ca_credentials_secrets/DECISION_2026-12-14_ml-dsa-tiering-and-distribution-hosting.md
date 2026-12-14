# Decision record — 2026-12-14: ML-DSA tiering + distribution hosting classification

**Program epic:** #9155 · **Domain starters touched:** #9163 (roots, cross-signing), #9164 (issuers, AIA/CDP/CRL/OCSP, publication)
**Decided by:** Drew, 2026-12-14 ("yes to your call" on the tiering recommendation; hosting question asked and answered the same night)
**Precedence:** per this folder's intake note, Drew's current instructions outrank the v0.3 spec baseline and the intake binding constraints. This record is the ADR + acceptance trace for the departure below; nothing here authorizes production root generation, escrow, DNS changes, or live deployment — the #9155 gates are unchanged.

## 1. ML-DSA tiering (supersedes the flat ML-DSA-44 baseline for CA tiers)

The intake binding constraint "ML-DSA-44 is the baseline signature scheme" is amended for the CA hierarchy:

| Tier | Parameter set | NIST category |
| --- | --- | --- |
| Root | **ML-DSA-87** | 5 |
| Issuers / intermediates | **ML-DSA-65** | 3 |
| Leaves | **ML-DSA-44** | 2 |

ML-DSA-44 remains the floor (leaf tier, and the minimum anywhere ML-DSA appears). Rationale, in brief: the root is offline, signs rarely, lives 20 years, and is the most expensive tier to replace (rebuilding the cross-sign web and redistributing anchors); margin is cheapest exactly there. Forging a leaf requires breaking its issuer (Category 3), which is proportionate for 5-year issuers. Mixing parameter sets in one chain is permitted (FIPS 204 / X.509 impose no same-set rule).

Consequences:

- **The other roots stay roots.** Ed25519, P-256, RSA-4096, and the adopted IdP P-384 (#13658) remain self-signed trust anchors. Tiering runs vertically inside each family (P-384 root → P-256 issuers; RSA-4096 root → RSA-3072/2048 issuers; Ed25519 is single-parameter-set, flat). Nothing is demoted to intermediate.
- **Cross-signing is unchanged**: root level only, 9 cross-certs among the four design roots (13 root-level certs), P-384 backing-in per #13658/#9163. A cross-cert is path material, not an anchor; it does not change the subject root's status.
- **Sizes**: the cross-signed root web totals ≈30 KB as a bundle with an 87 root (≈20 KB with 44). A presented ML-DSA chain (leaf + issuer) is ≈12 KB. Distribution cost is one-time; verifiers follow one path.
- **Naming/slugs**: spec §5.1 examples and §4.1 path slugs that say `ml-dsa-44` for the root become `ml-dsa-87` (root), `ml-dsa-65` (issuers). This must land before any issuance: AIA/CDP URLs are immutable for the life of the containing certificate (§4.1), so the slug decision cannot be retrofitted.

## 2. Distribution URLs — verified present in the plan

Checked against `sources/fleet_architecture_spec_v0_3.md` §§4, 24.7–24.9 on 2026-12-14: the triple-mirror profile (primary `http://pki.developing.today`, secondary `http://pki.developing-today.com`, internal `http://pki.developing-today.internal`), the full path layout (`certs/roots|…`, `certs/cross/…`, `certs/issuers/…`, `certs/chains/…`, `crl/roots|…`, `crl/issuers/…`, `/ocsp`), the AIA-names-the-issuer construction rules, CDP-per-issuer rules (cross-cert serials tracked in the signer's CRL), MIME types, immutability, the real-signed-CRL-before-CDP rule, and the gated-OCSP rule are all specified. The hostname remains *proposed* (spec §4.1, §43 table): DNS target, hosting, and CDN are operator-confirmed at provisioning time, behind the same gate as the roots.

## 3. Static vs dynamic, and hosting (GitHub Pages assessment)

**Classification:** everything under `/certs/…` and `/crl/…` is a **static, immutable file** — DER certificates, CRLs, certs-only CMS (`.p7c`), PEM chain bundles, trust bundles, and the human index. Publication is a batch file drop (spec §4.4 publish plan), so static hosting suffices for all AIA/CDP content. The **only dynamic element is OCSP** (`/ocsp`): a live responder signing status responses. OCSP is optional and gated (never embedded until a real authorized multi-issuer responder exists, §4.3/§24.7), so it is excluded from static hosting and, if ever deployed, runs as a separate service.

**GitHub Pages can host the two public mirrors' static content**, with these recorded caveats:

- **Enforce HTTPS must stay off** for the Pages site. With a custom domain, Pages serves plain HTTP when enforcement is disabled; the spec forbids redirecting AIA/CDP/OCSP retrieval paths to HTTPS (§4.1, §24.7). (The `*.github.io` address itself is HTTPS-only — the custom domain is the service address.)
- **Content types are not operator-configurable on Pages** (fixed extension map). `.crl`/`.p7c` map to the PKIX types in the standard MIME registry; `.crt` commonly maps to `application/x-x509-ca-cert` rather than the spec's `application/pkix-cert`. Most path-validation clients ignore MIME, but §4.1/§24.7 mandate content-type checks — Pages conformance must be verified at provisioning, and this is the most likely failure point. No custom cache-control either.
- Sizes are far inside Pages limits (whole root web ≈30 KB; 1 GB site / 100 MB per-file ceilings). Publishing by git push matches the §4.4 publish-plan/atomicity model, and the org must verify the domain in GitHub settings against takeover.
- **The `.internal` mirror cannot be Pages** (private-use DNS, §24.7) — it is hosted on internal infrastructure. If exact MIME control becomes a hard gate, static alternatives with header control (e.g. Cloudflare Pages `_headers`, or an R2/Workers static site) are drop-in replacements; the URL plan does not change.

**Status:** design/plan only. No DNS, hosting, or issuance action is taken or authorized by this record.
