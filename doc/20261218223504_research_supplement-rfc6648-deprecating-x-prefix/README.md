# Research Supplement: RFC 6648 (BCP 178) -- Deprecating the `X-` Prefix in Application Protocols

- **Batch**: `21513-b367` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C487`-`C489`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: P. Saint-Andre, D. Crocker, and M. Nottingham, _Deprecating the "X-" Prefix and Similar Constructs in Application Protocols_, RFC 6648 / BCP 178 (June 2012) -- https://www.rfc-editor.org/info/rfc6648/

## 1. Why the `X-` Experimental Namespace Convention Failed (C487)

Historically (starting with FTP in RFC 775 and email headers in RFC 822), application protocols reserved `X-` prefixed names for experimental or private parameters. RFC 6648 (BCP 178) formally deprecates this convention across HTTP headers, media types, URI schemes, and other application protocol parameters:

- **Standardization Friction**: Successful `X-` headers (e.g., `X-Forwarded-For`, `X-Frame-Options`) become widely deployed before standardization. Renaming them to drop `X-` forces years of dual-parsing, dual-emission, and security inconsistency (e.g., proxies inspecting one name while origins act on the other).
- **No Migration Mandate for Legacy Names**: RFC 6648 explicitly makes **no recommendation** to rename already-deployed `X-` parameters; existing deployments decide independently whether to retain or migrate.

## 2. Normative Guidance for Parameter Creators and Protocol Designers (C488)

- **Creators of New Parameters (Section 3)**:
  1. SHOULD assume any new parameter might eventually become standardized, public, or widely deployed.
  2. SHOULD choose meaningful, currently unused names and SHOULD NOT prefix them with `X-` or similar constructs (if organizational scoping is needed, embed the organization or domain name rather than `X-`).
- **Protocol Designers (Section 4)**:
  1. SHOULD establish lightweight, potentially unlimited registries (with provisional and permanent tiers where appropriate).
  2. SHOULD NOT prohibit registering parameters that already begin with `X-`.
  3. **MUST NOT** stipulate that an `X-` prefix implies unstandardized status, and **MUST NOT** stipulate that the absence of `X-` implies standardized status.

## 3. Spec-Gen Invariants and Test Targets (C489)

- **HTTP / Protocol Header Governance Test Targets**:
  1. Verify header-name linters flag newly authored custom protocol headers starting with `X-` while allowing an explicit allowlist of legacy third-party headers.
  2. Verify HTTP parser/router implementations treat `X-` and non-`X-` header names identically (case-insensitive RFC 9110 field names) without applying special trust or strip rules solely based on the `X-` prefix.
  3. Verify dual-header compatibility bridges (when migrating a legacy `X-` header to a standardized successor) define deterministic precedence and prevent header-smuggling splits between proxy and origin.
  4. Verify protocol registry validators accept legacy `X-` names when explicitly registered rather than rejecting them syntactically.
- **Primary Source**: P. Saint-Andre, D. Crocker, and M. Nottingham, _Deprecating the "X-" Prefix and Similar Constructs in Application Protocols_, RFC 6648 / BCP 178 (June 2012) -- https://www.rfc-editor.org/info/rfc6648/
