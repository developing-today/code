# RFC 7828: The `edns-tcp-keepalive` EDNS(0) Option

- **Batch**: `21513-b296` (`Track E`, cells `E391`-`E393`)
- **Primary Sources**:
  - [RFC 7828: The edns-tcp-keepalive EDNS0 Option](https://www.rfc-editor.org/info/rfc7828/) (April 2016, P. Wouters, J. Abley, S. Dickinson, R. Bellis)
  - [draft-ietf-dnsop-edns-tcp-keepalive-06](https://datatracker.ietf.org/doc/draft-ietf-dnsop-edns-tcp-keepalive/06/)

## 1. Motivation & Wire Format (E391)

UDP DNS minimizes server state but suffers from truncation, TCP retry overhead, and amplification abuse. RFC 7828 defines the `edns-tcp-keepalive` EDNS(0) option (built on RFC 6891) so DNS servers can dynamically signal a variable idle timeout to encourage long-lived, multiplexed TCP connections while controlling server connection state:

- **Wire encoding**: Carries `OPTION-CODE`, `OPTION-LENGTH`, and an optional 2-octet `TIMEOUT` field (omitted with `OPTION-LENGTH = 0` in client queries, populated with a 16-bit idle timeout in server responses).

## 2. Strict Transport & Signalling Rules (E392)

- **TCP-only client usage**: DNS clients MUST NOT include `edns-tcp-keepalive` in queries sent over UDP transport. Over TCP, clients MAY include it in the first query to signal willingness to keep the connection open when idle (and may continue signalling on subsequent queries).
- **Server handling**: A DNS server receiving `edns-tcp-keepalive` over UDP MUST ignore the option. Over TCP, a server supporting keepalive can include the option with its current idle timeout in responses to queries carrying an OPT RR, adjusting the advertised timeout dynamically as server load changes.

## 3. Session Management, Anycast, and Engineering Takeaways (E393)

- **Dynamic load shedding**: Advertising shorter idle timeouts under high connection pressure lets servers shed idle TCP sockets gracefully without abrupt connection resets mid-transaction.
- **Anycast & non-clean paths**: Operators running anycast DNS VIPs must account for routing changes that can break long-lived TCP sessions, requiring clients to transparently reconnect and retry idempotent queries.
- **Engineering takeaways for `developing-today/code`**:
  - Enforce the UDP prohibition strictly on both client and server sides so `edns-tcp-keepalive` never leaks into UDP OPT records.
  - Honor server-advertised idle timeouts in DNS-over-TCP/TLS connection pools to avoid racing server-initiated FIN/RST on stale sockets.

Refs #21513
Refs #18437
Refs #20785

## Follow-up

- [SPEC.md](SPEC.md) -- edns-tcp-keepalive pool spec (#27244).
