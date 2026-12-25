# Research Supplement: OpenTelemetry Collector Contrib -- `basicauthextension`

- **Batch**: `21513-b364` (`code-producer-seat`)
- **Track / Cells**: Track G (`G481`-`G483`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Contrib, _Basic Auth Authenticator Extension (`extension/basicauthextension`)_ -- https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/extension/basicauthextension/README.md

## 1. Component Type (`basic_auth`), Dual Authenticator Role, and Precedence (G481)

`basicauthextension` (component type `basic_auth`; legacy alias `basicauth` deprecated) implements both `configauth.ServerAuthenticator` (for receivers) and `configauth.ClientAuthenticator` (for exporters) over HTTP/gRPC:

- **Single-Role Instance Rule**: Each configured `basic_auth` extension instance should be configured for either **server** authentication (`htpasswd`) OR **client** authentication (`client_auth`), not both simultaneously.
- **Server Mode (`htpasswd`)**:
  - Supports `htpasswd.file` (path to an htpasswd file), `htpasswd.inline` (inline htpasswd entries), or `htpasswd.secret_provider.id` (referencing an extension implementing `SecretProvider` returning htpasswd-formatted content).
  - If both `htpasswd.file` and `htpasswd.inline` are set, **`htpasswd.inline` takes precedence**.
  - On successful server authentication, `client.Info.Auth` exposes `username` (authenticated username) and `raw` (raw base64-encoded credentials).

## 2. Client Mode, Watched File Rotation, and Secret Provider Integration (G482)

- **Client Mode (`client_auth`)**:
  - Inline credentials: `client_auth.username` and `client_auth.password` (`configopaque.String`).
  - File-based credentials: `client_auth.username_file` and `client_auth.password_file`. When set, `username_file` takes precedence over `username`, and `password_file` takes precedence over `password`. Both files are **watched for changes**, enabling live credential rotation without restarting the collector.
  - External secret provider: `client_auth.secret_provider.id` referencing a `SecretProvider` extension whose secret value is a JSON object, paired with required `client_auth.secret_provider.username_key` and `client_auth.secret_provider.password_key`.
- **Shared Secret Provider Callbacks**: A single `SecretProvider` extension can be shared across multiple `basic_auth` instances and notifies every registered `OnChange` callback whenever the underlying secret rotates.

## 3. Spec-Gen Invariants and Test Targets (G483)

- **Auth Configuration & Precedence Test Targets**:
  1. Verify `Config.Validate()` rejects a `basic_auth` config that configures neither `htpasswd` nor `client_auth`, or configures `client_auth.secret_provider.id` without `username_key` / `password_key`.
  2. Verify `htpasswd.inline` overrides conflicting credentials in `htpasswd.file` for the same username.
  3. Verify `client_auth.username_file` / `password_file` override inline `username` / `password` and pick up updated credentials on file modification without collector restart.
  4. Verify successful server authentication populates `client.Info.Auth` with both `username` and `raw`, while invalid/missing `Authorization: Basic ...` headers are rejected.
- **Primary Source**: OpenTelemetry Collector Contrib, _Basic Auth Authenticator Extension (`extension/basicauthextension`)_ -- https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/extension/basicauthextension/README.md
