# Research Supplement: OpenTelemetry Collector -- `oauth2clientauthextension`

- Track / Cells: Track G (G454-G456)
- Batch: 21513-b344 (`code-producer-seat`)
- Refs: #21513, #18437, #20785
- Primary Source: [OAuth2 Client Credentials Authenticator Extension (opentelemetry-collector-contrib)](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/extension/oauth2clientauthextension/README.md)

## Component Role

`oauth2clientauthextension` (authenticator type `oauth2client`) provides an OAuth 2.0 Client Credentials (2-legged RFC 6749 Section 4.4) client authenticator for HTTP and gRPC exporters (not receivers). It automatically fetches access tokens from the configured authorization server and refreshes them before expiration.

## Supported Grant Types and Credential Sources

- **`grant_type`**: Supports `"client_credentials"` (default) and `"urn:ietf:params:oauth:grant-type:jwt-bearer"` (RFC 7523).
- **`token_url`**: Token endpoint URL of the authorization server.
- **`client_id` / `client_id_file`**: Static client identifier or file path re-read on each token issuance to support dynamic credential rotation (`client_id_file` takes precedence over `client_id`).
- **`client_secret` / `client_secret_file`**: Required when `grant_type` is `"client_credentials"`; `client_secret_file` is re-read on token issuance and takes precedence over `client_secret`.
- **JWT Bearer (`urn:ietf:params:oauth:grant-type:jwt-bearer`)**: Uses `client_certificate_key` or `client_certificate_key_file` (takes precedence, supports rotation), optional `client_certificate_key_id` (`kid`), `signature_algorithm` (default `"RS256"`), `iss` (default `client_id`), `audience` (default `token_url`), and optional extra `claims`.

## Token Lifecycle and Request Controls

- **`scopes`**: Optional list of requested OAuth 2.0 scopes.
- **`endpoint_params`**: Optional extra form parameters sent to the token endpoint.
- **`timeout`**: Optional HTTP client timeout for initial and refresh token requests (no timeout if unset).
- **`expiry_buffer`** (default `5m`): Lead time before access token expiration at which the extension proactively refreshes the token to avoid mid-export auth failures.

## Operational Considerations

- Prefer `*_file` settings or environment-variable references by name only so client secrets and private signing keys never appear in checked-in Collector configs.
- Set an explicit `timeout` and calibrate `expiry_buffer` against your identity provider's token TTL (especially for short-lived tokens).

## Producer Audit Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Static verification checks: strict ASCII, zero forbidden tokens, clean `git apply --check` against base `c177cd0555ccf858bf90f8b4698625de82cf602d`.
