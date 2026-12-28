# Research Supplement: HTTP API Lifecycle Signaling -- `Deprecation` (`RFC 9745`) & `Sunset` (`RFC 8594`)

- **Batch**: `21513-b104` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C136`-`C138`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes standardized HTTP runtime lifecycle headers for deprecating and retiring API resources from [RFC 9745: The Deprecation HTTP Response Header Field](https://www.rfc-editor.org/info/rfc9745/) (March 2025, Standards Track), [RFC 8594: The Sunset HTTP Header Field](https://www.rfc-editor.org/info/rfc8594/) (May 2019, Informational), and [Deprecation and Sunset Headers Explained](https://safeguard.sh/resources/blog/api-deprecation-and-sunset-headers-explained).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `Deprecation` (`RFC 9745`) vs. `Sunset` (`RFC 8594`)

Both headers are **non-behavior-altering runtime hints** that communicate resource lifecycle state without changing response semantics:

- **`Deprecation` (`RFC 9745`)**: Signals that a resource **has been or will be deprecated**, discouraging new dependencies and prompting migration. Its value uses **HTTP Structured Field Date syntax (`RFC 9651`)** -- an `@`-prefixed Unix timestamp (e.g., `Deprecation: @1688169599`) -- which may be in the **past or the future**.
- **`Sunset` (`RFC 8594`)**: Signals the specific future date/time when a resource is expected to **become unresponsive** (returning `4xx`/`3xx` or being decommissioned). Its value is a single **HTTP-date** (IMF-fixdate) and should be in the future.
- **Companion `Link` Relations**: Both specifications pair with the HTTP `Link` header (`rel="deprecation"` and `rel="sunset"`) pointing clients to human- or machine-readable migration guides and replacement endpoints.

### 2.2 Resource Granularity & Operational Caveats

- **URI-Level Scope**: Both headers apply at the granularity of the HTTP resource URI rather than individual JSON payload fields (field-level deprecation requires separate schema/manifest signaling).
- **Information Disclosure**: Publishing `Sunset` timelines can expose internal decommission schedules; protect `Sunset` metadata under the same access controls as the underlying resource, and keep security controls active on deprecated versions until actual shutdown.

## 3. Architecture & Operational Guardrails

| Hazard                                                 | Root Cause                                                                                                  | Guardrail                                                                                                                                |
| ------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| Clients fail to parse `Deprecation` header             | Emitting an RFC 8594 HTTP-date string or legacy boolean `true` instead of an RFC 9651 Structured Field Date | Serialize `Deprecation` strictly as an `@<unix-seconds>` Structured Field Date per RFC 9745, and `Sunset` as an HTTP-date per RFC 8594   |
| Deprecated endpoint lingers indefinitely as shadow API | Emitting `Deprecation` without a firm `Sunset` date or caller telemetry                                     | Pair `Deprecation` + `Link; rel="deprecation"` with traffic-by-caller logging, then attach `Sunset` once a firm decommission date is set |
| Security regressions on deprecated endpoints           | Dropping auth/rate-limit updates on old API versions prior to sunset                                        | Keep full security middleware active on deprecated routes until traffic drains and routes are removed                                    |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9745: The Deprecation HTTP Response Header Field -- RFC Editor](https://www.rfc-editor.org/info/rfc9745/)
- [RFC 8594: The Sunset HTTP Header Field -- RFC Editor](https://www.rfc-editor.org/info/rfc8594/)
- [What are the Deprecation and Sunset headers for retiring APIs? -- Safeguard.sh](https://safeguard.sh/resources/blog/api-deprecation-and-sunset-headers-explained)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Clients fail to parse `Deprecation` header | Emitting an RFC 8594 HTTP-date string or legacy boolean `true` instead of an RFC 9651 Structured Field Date | Serialize `Deprecation` strictly as an `@<unix-seconds>` Structured Field Date per RFC 9745, and `Sunset` as an HTTP-date per RFC 8594 |
  | Deprecated endpoint lingers indefinitely as shadow API | Emitting `Deprecation` without a firm `Sunset` date or caller telemetry | Pair `Deprecation` + `Link; rel="deprecation"` with traffic-by-caller logging, then attach `Sunset` once a firm decommission date is set |
  | Security regressions on deprecated endpoints | Dropping auth/rate-limit updates on old API versions prior to sunset | Keep full security middleware active on deprecated routes until traffic drains and routes are removed |
