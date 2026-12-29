# Research Supplement: OpenTelemetry Collector -- `bearertokenauthextension`

- Track / Cells: Track G (G451-G453)
- Batch: 21513-b341 (`offset-producer-seat`)
- Refs: #21513, #18437, #20785
- Primary Source: [Bearer Token Authenticator Extension (opentelemetry-collector-contrib)](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/extension/bearertokenauthextension/README.md)

## Component Role

`bearertokenauthextension` (extension type `bearertokenauth`) implements both `configauth.ServerAuthenticator` and `configauth.ClientAuthenticator`. It integrates into HTTP and gRPC exporters and receivers via their `auth.authenticator` settings to attach or validate per-RPC bearer authorization headers/metadata.

## Configuration Surface

- **`scheme`** (optional, default `"Bearer"`): Authorization scheme prefix sent or validated in the `Authorization` header/metadata.
- **`token`**: Single static authorization token (commonly sourced via environment variable substitution such as `${env:OTLP_HTTP_BEARER_TOKEN}` so plaintext credentials never enter checked-in config files).
- **`tokens`**: List of static authorization tokens (supporting multi-token validation or rotation).
- **`filename`**: Path to a file containing authorization tokens, parsed line by line. On each line, the first whitespace-delimited string is extracted as the token, and any trailing text after whitespace is ignored (allowing inline comments such as `token-value # comment` or `token-value // comment`).

## Startup Resilience for Mounted Secret Files

When credentials are injected asynchronously (for example, via Kubernetes projected volumes or sidecar secret agents), `bearertokenauthextension` provides startup retry controls scoped to `filename`:

- **`retry_on_failure.enabled`** (default `false`): Waits for the token file to appear instead of failing startup immediately.
- **`retry_on_failure.max_retries`** (default `0`): Maximum retry attempts before failing (`0` retries indefinitely until the file appears).
- **`retry_on_failure.interval`** (default `0s`): Delay between retry attempts (e.g., `500ms`, `1s`).
- **`wait_for_token_file`** (default `false`): Requires both `retry_on_failure.enabled: true` and `filename`. When `true`, collector `Start` blocks synchronously until the token file is read within the retry budget (failing startup if exhausted) rather than retrying in the background.

## Operational Considerations

- Store secret values in environment variables or mounted files referenced by name only; never commit raw bearer token values into repository manifests or logs.
- Pair `wait_for_token_file: true` with bounded `max_retries` and `interval` when fail-fast readiness probes are preferred over silent unauthenticated startup.

## Producer Audit Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Static verification checks: strict ASCII, zero forbidden tokens, clean `git apply --check` against base `a2a2cd7dbc279ba991d9318d1f9cb096dccc3100`.
