# RFC 9773: ACME Renewal Information (ARI) Extension

- **Batch**: `21513-b225` (`code-producer-seat`, Track B `B298`-`B300`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: A. Gable, IETF RFC 9773 (June 2025), _Automated Certificate Management Environment (ACME) Renewal Information (ARI) Extension_ (`https://www.rfc-editor.org/info/rfc9773/`)

## 1. Problem Statement

Traditional ACME (RFC 8555) clients trigger certificate renewals using fixed local heuristics (cron interval, fixed days before `notAfter`, or a percentage of validity elapsed). Those static schedules prevent Certificate Authorities (CAs) from proactively coordinating clients during two critical scenarios:

1. **Mass-revocation events**: A CA must revoke affected certificates within strict compliance deadlines (e.g., 24 hours) and needs clients to renew _before_ revocation occurs.
2. **Load smoothing**: A CA wants to spread out upcoming renewal spikes across a fleet rather than handling synchronized thundering herds.

RFC 9773 introduces the **`RenewalInfo`** ACME resource so servers can publish per-certificate `suggestedWindow` objects and clients can signal certificate replacement back to the CA.

## 2. Recommended Client Renewal Algorithm (Section 4.1)

Clients query the server's `renewalInfo` endpoint for a certificate and receive a `suggestedWindow` (`start`, `end` timestamps) plus an HTTP `Retry-After` header:

1. Validate the window: if `end <= start`, treat the response as invalid (as if no response were received) and fall back to local retry/renewal schedules.
2. Pick a **uniform random timestamp** inside `[start, end]`.
3. If the chosen timestamp is in the past, attempt renewal immediately.
4. If the client can schedule itself to wake at that exact time, schedule renewal then; otherwise, if the chosen time falls before the client's next normal wake-up, renew immediately.
5. Otherwise, sleep until `Retry-After` and re-query `RenewalInfo`.

## 3. Polling Discipline and `Retry-After` Bounds (Section 4.3)

- **Server sizing**: Servers compute `Retry-After` from their revocation SLA budget (e.g., splitting a 24-hour revocation window into investigation, client ARI polling, and renewal execution phases) while accounting for fleet load.
- **Client clamping**: Clients MUST re-fetch promptly after `Retry-After` (with error backoff taking priority) and MUST clamp extreme values to sensible bounds (for example, clamping values under 1 minute to 1 minute and values over 1 day to 1 day).
- **Stop conditions**: Clients MUST NOT continue polling `RenewalInfo` after a certificate has expired or after the client considers the certificate replaced.

## 4. Replacement Tracking and Operational Value

Clients can include replacement metadata in new ACME orders so the CA knows when an incident-affected certificate has been safely superseded and can be revoked promptly without causing client outages, and can tie renewals to External Account Binding (EAB) contracts.

- **Primary Source**: A. Gable, IETF RFC 9773 (June 2025), _Automated Certificate Management Environment (ACME) Renewal Information (ARI) Extension_ (`https://www.rfc-editor.org/info/rfc9773/`)

1. **Mass-revocation events**: A CA must revoke affected certificates within strict compliance deadlines (e.g., 24 hours) and needs clients to renew _before_ revocation occurs.
