# Research Supplement: RFC 8461 -- SMTP MTA Strict Transport Security (MTA-STS)

- **Batch**: `21513-b162` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B214`-`B216`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 8461: SMTP MTA Strict Transport Security (MTA-STS)](https://www.rfc-editor.org/rfc/rfc8461) (D. Margolis et al., Standards Track, September 2018), covering how mail service providers prevent STARTTLS downgrade and MX-spoofing attacks via DNS TXT discovery, HTTPS-hosted policies, enforcement modes, and TLS Reporting (TLSRPT, RFC 8460).

## 2. Policy Discovery, Exact Domain Scope & Caching (`B214`)

- **Two-part discovery**: A Sending MTA discovers whether a recipient domain implements MTA-STS by resolving a single DNS `TXT` record (`_mta-sts.<domain>`). To check for updates to an already-cached policy, the sender compares the TXT record's `id` value against its cached version before refetching from the HTTPS **Policy Host**.
- **Exact policy-domain scoping**: Policies apply strictly to the recipient domain, not parent domains -- for mail addressed to `user@mail.example.com`, the policy is fetched only for `mail.example.com`, never from `example.com`.
- **Cache-driven control flow (Section 5.1)**: Senders check for a cached policy within its `max_age`, fetch a new policy if absent (optionally asynchronously so delivery is not blocked), and iterate candidate MX hosts in priority order.

## 3. Policy Modes: `enforce`, `testing`, and `none` (`B215`)

- **`enforce`**: When TLS negotiation or MX hostname/certificate validation fails against a valid non-expired policy, the Sending MTA MUST refuse to deliver to that MX and treat the failure as a transient error (retrying later rather than falling back to cleartext).
- **`testing`**: Sending MTAs that also implement TLSRPT (RFC 8460) report the policy failure to the recipient domain, while still permitting message delivery as though no MTA-STS validation failure occurred.
- **Safe opt-out via `none`**: To disable MTA-STS cleanly without stranding cached senders, RFC 8461 recommends publishing a new policy with `mode: none` and a short `max_age` (such as one day) before retiring the policy host.

## 4. TLSRPT Integration & Security Boundaries (`B216`)

- **Mandatory observability via TLSRPT (Section 6)**: MTA-STS is designed to pair with TLSRPT (RFC 8460) so operators distinguish benign misconfigurations from active downgrade attacks. Reportable events include HTTPS policy fetch failures when a valid TXT record exists, and any policy fetch failure when a valid non-`none` policy is cached.
- **Threat-model limits**: Because MTA-STS relies on Web PKI HTTPS and DNS, an attacker who compromises a trusted CA and obtains a valid certificate for the target mail service can circumvent STS authentication; an attacker who can spoof DNS and obtain a valid policy-host cert can also advertise a long `max_age` malicious policy.

## 5. Actionable Engineering & Mail Ops Takeaways

1. **Always deploy `mode: testing` with TLSRPT first**: Validate MX TLS certificates and hostname patterns across real sending MTAs before switching to `mode: enforce`.
2. **Bump the DNS TXT `id` on every policy update**: Cached senders will not refetch an updated HTTPS policy until `max_age` expires unless the TXT `id` changes.
3. **Never delete the HTTPS policy host abruptly**: Transition through `mode: none` with a short `max_age` so senders clear cached `enforce` policies cleanly.

## 6. References

- [RFC 8461: SMTP MTA Strict Transport Security (MTA-STS)](https://www.rfc-editor.org/rfc/rfc8461)
