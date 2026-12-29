# RFC 9970: Connected Identity for Secure Telephone Identity Revisited (STIR)

- **RFC:** [RFC 9970](https://www.rfc-editor.org/info/rfc9970/)
- **DOI:** `10.17487/RFC9970`
- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** STIR WG / Applications and Real-Time Area (ART)
- **Published:** June 2026
- **Authors:** J. Peterson (TransUnion), C. Wendt (Somos)
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Overview

RFC 9970 adapts the SIP "connected identity" model ([RFC 4916](https://www.rfc-editor.org/info/rfc4916)) to the **Secure Telephone Identity Revisited (STIR)** framework ([RFC 8224](https://www.rfc-editor.org/info/rfc8224), [RFC 8225](https://www.rfc-editor.org/info/rfc8225)). While base STIR authenticates the calling party (`orig`), RFC 9970 enables terminating parties to cryptographically assert the **called party's identity (`dest`)** in SIP responses and backwards mid-dialog/dialog-terminating requests.

Key security objectives:

- Detect route hijacking / unauthorized retargeting (critical for financial, healthcare, government, emergency, and 2FA calls).
- Prevent forged mid-dialog (`re-INVITE`, `UPDATE`) or dialog-terminating (`BYE`) requests (e.g., "call stretching" billing fraud and DoS teardowns).
- Support media-key binding in SIPBRANDY ([RFC 8862](https://www.rfc-editor.org/info/rfc8862)) for two-party dialogs (multiparty conferencing is out of scope).

## 2. The `"rsp"` PASSporT Type (Sections 4, 9, 11)

RFC 9970 defines a new PASSporT extension type **`"rsp"`** registered in the IANA _Personal Assertion Token (PASSporT) Extensions_ registry:

- **Header:** `"typ": "passport"`, `"ppt": "rsp"`, `"alg": "ES256"`, `"x5u": "..."`.
- **Payload:** Uses the standard PASSporT claims (`orig`, `dest`, `iat`, plus optional extension claims), but **signing semantics target `dest` rather than `orig`** (analogous to `"div"` in RFC 8946).
- **Strict Response-Only Scope:** `"rsp"` PASSporTs are permitted in provisional and final dialog-forming SIP responses (`100`, `180`, `183`, `200`) and **MUST NOT** appear in SIP requests. Any `"rsp"` PASSporT received in a SIP request **MUST** be ignored. Failure (`4XX`, `5XX`, `6XX`) and redirect (`3XX`) responses are out of scope.
- **Credential Requirement:** A terminating side lacking a valid credential to sign for `dest` **MUST NOT** sign or send an `"rsp"` PASSporT.
- **Response Verification Failure:** Because SIP responses cannot be rejected with an error response, the calling party's protocol recourse on an invalid or unexpected `"rsp"` PASSporT is to tear down the dialog via `CANCEL` (provisional) or `BYE` (established) according to local authorization policy (Section 7).

## 3. Connected Identity with Diversion (Section 5)

When a call is legitimately retargeted so the reached party differs from the original `dest`:

- The UAS MAY reflect received `"div"` PASSporTs ([RFC 8946](https://www.rfc-editor.org/info/rfc8946)) in `Identity` headers of the SIP response alongside its `"rsp"` PASSporT.
- The `"rsp"` PASSporT signs the **reached party's** AoR in `dest`.
- **Mandatory `"div"` Accompaniment:** An `"rsp"` PASSporT signing a different `dest` than the dialog-forming `INVITE`'s PASSporT **MUST** be accompanied by at least one `"div"` PASSporT. If no `"div"` PASSporTs were received on a retargeted `INVITE`, `"rsp"` PASSporTs **MUST NOT** be sent.
- Relying parties trusting such an `"rsp"` PASSporT **MUST** validate the `"div"` chain back to the `"rsp"` PASSporT per RFC 8946.
- Altering the SIP `From` header field is not required (unlike RFC 4916 `from-change`, which RFC 9970 neither deprecates nor updates -- Section 10).

## 4. Mid-Dialog Requests and Pre-Association (Sections 6, 8)

- **Mid-Dialog & Teardown Signing (Section 6):** Once connected identity is established, subsequent `re-INVITE`, `UPDATE`, and `BYE` requests in either direction SHOULD carry `Identity` headers with valid PASSporTs. The certificate that signed the initial `"rsp"` PASSporT is treated as authoritative for backwards-direction mid-dialog requests, and `dest` in backwards messages MUST match the first PASSporT-bearing response (unless `from-change` is used). `CANCEL` is NOT expected to carry a PASSporT because stateful forking proxies can originate `CANCEL`.
- **Media-Less Pre-Association Probe (Section 8):** A UAC may probe destination identity before establishing media by sending an `INVITE` with an `Identity` header, **no SDP**, and `Require: 100rel` (RFC 3262). A STIR-aware UAS SHOULD reply with a provisional response carrying an `"rsp"` PASSporT so the caller can verify the destination before placing/completing the call.

## 5. Privacy and Security Considerations (Sections 12-13)

- **Privacy (Section 12):** Returning connected identity (especially Rich Call Data / RCD) can expose called-party information; sharing called-party identity/RCD MUST be opt-in and avoided when the called party does not wish to be identified. Reflecting `"div"` PASSporTs may also reveal terminating service/forwarding logic; operators may suppress `"rsp"` by policy.
- **Amplification Mitigation (Section 13):** Although PASSporTs enlarge SIP responses, `"rsp"` PASSporTs are only sent in responses to requests carrying authenticated PASSporTs, allowing terminating sides to drop spoofed requests before responding.

## 6. Conformance Checklist

- [ ] Register and parse `"ppt": "rsp"` only in dialog-forming SIP responses (`100`, `180`, `183`, `200`); ignore any `"rsp"` PASSporT in SIP requests.
- [ ] Verify the signing certificate is authorized for `dest` (not `orig`).
- [ ] Reject or refuse to emit `"rsp"` with a changed `dest` unless at least one valid `"div"` PASSporT chain accompanies it.
- [ ] Sign and verify mid-dialog `re-INVITE`, `UPDATE`, and `BYE` requests once connected identity is active; do not require PASSporTs on `CANCEL`.
- [ ] Support media-less `INVITE` (no SDP + `Require: 100rel`) provisional `"rsp"` responses for destination pre-association.
