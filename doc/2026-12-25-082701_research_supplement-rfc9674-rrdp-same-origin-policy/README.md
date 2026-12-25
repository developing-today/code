# Research Supplement: RFC 9674 - Same-Origin Policy for RRDP

- **Batch / Track**: 21513-b670 / Track C (C886-C888)
- **Primary Source**: IETF RFC 9674, _Same-Origin Policy for the RPKI Repository Delta Protocol (RRDP)_, Proposed Standard, December 2024 (Updates RFC 8182)
- **Author / Area**: J. Snijders, SIDR Operations (SIDROPS) WG / Operations and Management Area (OPS)
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9674/ (DOI: 10.17487/RFC9674)
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9674 updates the RPKI Repository Delta Protocol (RFC 8182) to enforce a strict Same-Origin Policy (SOP, per RFC 6454) on both RRDP Repository Servers and Relying Party clients. The original RRDP specification did not prohibit cross-origin URI references from an Update Notification File to Snapshot or Delta files, nor did it constrain cross-origin HTTP redirects (RFC 9110). By requiring identical scheme, host, and port across notification manifests, referenced artifacts, and any HTTP redirects, RFC 9674 prevents a malicious or misconfigured repository from amplifying load or redirecting relying parties onto third-party infrastructure.

## 2. Normative Requirements & Deployability

### 2.1 RRDP Repository Server Requirements (Updates RFC 8182 Section 3.5.1.3)

- **Manifest URI Confinement**: Every `uri` attribute in `snapshot` and optional `delta` elements of an Update Notification File MUST share the exact origin (scheme, host, and port) of the Update Notification File URI specified in the referring RRDP SIA AccessDescription.
- **No Cross-Origin Redirects**: A Repository Server MUST NOT issue HTTP redirects targeting an origin different from the referring Update Notification File's origin.

### 2.2 Relying Party Client Requirements (Updates RFC 8182 Section 3.4.1)

- **Strict Manifest Verification**: Relying Parties MUST validate that all `uri` attributes inside an Update Notification File match the origin of the notification file itself; on mismatch, the file MUST be rejected and RRDP cannot be used for that session (with logging recommended via SHOULD).
- **Redirect Pinning**: Relying Parties MUST NOT follow HTTP redirects when fetching Update Notification, Snapshot, or Delta files if the redirect destination changes origin; on violation, the RRDP session MUST be rejected and logged.

### 2.3 Empirical Deployability & Future Protocol Note

- Analysis of `rpkiviews` archives (October 2021 through October 2024) found zero RRDP Repository Servers emitting cross-origin URIs in Update Notification Files and only one server (April-September 2024) using a same-origin HTTP redirect, confirming zero breakage for compliant operators.
- RFC 9674 notes that future RRDP versions could eliminate this class of vulnerability structurally by replacing absolute URIs with relative URIs.

## 3. Architectural Applicability to developing-today/code

- **Federated Manifest & Delta Sync (`id-sync`, `fleet`)**: Whenever a sync client fetches an index or notification manifest pointing to secondary snapshot/delta blobs, enforcing strict same-origin (scheme, host, port) validation on both manifest links and HTTP 3xx redirects prevents cross-tenant SSRF and amplification attacks.
- **Fail-Closed Rejection with Structured Logging**: Rejecting the entire sync session upon any cross-origin referral or redirect -- rather than silently skipping a single delta -- prevents partial-state tampering and surfaces misconfigurations immediately in audit logs.
- **Prefer Relative Paths in New Schemas**: Designing new snapshot/delta manifest formats around relative URIs avoids origin-confusion bugs by construction.

## 4. Verification & Handoff Notes

- Strictly additive documentation supplement; no runtime code, Cargo manifests, or build files modified.
- `compiled_by_producer: false`; integrator should verify clean `git am --3way` application and markdown hygiene.
