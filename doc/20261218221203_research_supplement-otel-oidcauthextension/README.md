# Research Supplement: OpenTelemetry Collector `oidcauthextension`

- **Batch**: `21513-b366` (`code-producer-seat`)
- **Track / Cells**: Track G (`G484`-`G486`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Contrib, _OIDC Authenticator Extension (`oidcauthextension`)_ -- https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/extension/oidcauthextension/README.md

## 1. Multi-Provider Architecture and JWT Verification (G484)

`oidcauthextension` is a server-side OpenTelemetry Collector `auth.Server` extension that validates incoming Bearer JWTs on HTTP/gRPC receivers (such as `otlp`) against one or more OpenID Connect providers:

- **Provider Dispatch (`providers` list)**: Incoming tokens are decoded to inspect the `iss` claim and matched against configured entries in `providers[].issuer_url`. If no configured provider matches `iss`, authentication fails with a no-provider-configured error. (Top-level `issuer_url` is deprecated in favor of `providers`.)
- **Key Discovery vs. Static Keys**:
  - Default mode performs OIDC discovery against `issuer_url` (with `http_timeout`, default `5s`, and optional `issuer_ca_path` for custom TLS roots).
  - `jwks_url` overrides the JWKS endpoint directly; `public_keys_file` loads a local JWK Set JSON file and disables remote discovery. `jwks_url` and `public_keys_file` are **mutually exclusive**.
- **Supported JWS Signing Algorithms**: `RS256`, `RS384`, `RS512`, `PS256`, `PS384`, `PS512`, `ES256`, `ES384`, `ES512`, and `EdDSA`.

## 2. Claims Validation, Context Propagation, and Overrides (G485)

- **Audience & Identity Claims**: Each provider validates the expected `audience` and extracts identity metadata via configurable `username_claim` (e.g., `email`) and group claims.
- **Downstream Pipeline Propagation**: Verified OIDC claims are attached to the request context under `auth.claims.*`, enabling downstream processors (such as `resourceprocessor` with `from_context: auth.claims.<key>`) to stamp authenticated tenant or subject attributes onto telemetry.
- **`ignore_issuer` Guardrail**: Setting `ignore_issuer: true` disables `iss` claim matching, but is **only permitted when exactly one provider is configured** (preventing ambiguous multi-provider key selection).

## 3. Spec-Gen Invariants and Test Targets (G486)

- **OIDC Authenticator Extension Test Targets**:
  1. Verify config validation rejects simultaneous `jwks_url` and `public_keys_file` on a provider and rejects `ignore_issuer: true` when `len(providers) > 1`.
  2. Verify multi-provider routing selects the provider matching the JWT `iss` claim and rejects tokens with an unknown `iss` or mismatched `audience`.
  3. Verify tokens signed with unsupported algorithms (including `none` or symmetric `HS256`) are rejected even if the payload claims match.
  4. Verify authenticated requests populate `auth.claims.*` in the Go `context.Context` for downstream attribute/resource processors without leaking raw Bearer tokens.
- **Primary Source**: OpenTelemetry Collector Contrib, _OIDC Authenticator Extension (`oidcauthextension`)_ -- https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/extension/oidcauthextension/README.md
