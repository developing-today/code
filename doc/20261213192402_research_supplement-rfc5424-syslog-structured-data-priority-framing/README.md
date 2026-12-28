# Research Supplement: RFC 5424 Syslog Protocol -- `PRI`, `STRUCTURED-DATA` & TLS/TCP Framing

- **Batch**: `21513-b123` (`code-producer-seat`)
- **Track / Cells**: Track G (`G160`-`G162`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes standardized syslog header encoding, `STRUCTURED-DATA` grammar, and stream transport framing from [RFC 5424: The Syslog Protocol](https://www.rfc-editor.org/info/rfc5424/), [RFC 5425: TLS Transport Mapping for Syslog](https://www.rfc-editor.org/info/rfc5425/), and [RFC 6587: Transmission of Syslog Messages over TCP](https://www.rfc-editor.org/info/rfc6587/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `PRI` Calculation, `VERSION` & `NILVALUE`

- **Priority Encoding**: Every RFC 5424 message begins with `<PRI>` where `PRI = (Facility * 8) + Severity`. Facilities span `0` (kernel) through `23` (`local7`), and Severities span `0` (Emergency) through `7` (Debug). For example, `Facility=20` (`local4`) and `Severity=5` (Notice) yields `<165>`. Leading zeros MUST NOT appear inside `<PRI>` except for `<0>`.
- **Header & `NILVALUE`**: The header follows `<PRI>VERSION SP TIMESTAMP SP HOSTNAME SP APP-NAME SP PROCID SP MSGID`. When an originator cannot provide a field value, it emits `NILVALUE` (`-`).

### 2.2 `STRUCTURED-DATA` (`SD-ELEMENT` / `SD-PARAM`) & Transport Framing

- **Machine-Parseable Elements**: `STRUCTURED-DATA` is either `NILVALUE` (`-`) or one or more `SD-ELEMENT` blocks of the form `[SD-ID *(SP SD-PARAM)]`, where each `SD-PARAM` is `PARAM-NAME="PARAM-VALUE"` (UTF-8). An `SD-PARAM` MAY repeat inside an `SD-ELEMENT`, and per Section 6.3.4 once an `SD-ID` or `PARAM-NAME` is defined its syntax and semantics MUST NOT be altered (new optional parameters may be added, or a new identifier created).
- **TLS Transport (RFC 5425)**: Allocates TCP port `6514` for syslog over TLS; the originator/sender is always the TLS client and the collector/receiver is always the TLS server, with both peers required to implement X.509 certificate-based authentication and send a TLS `close_notify` alert on clean closure.
- **Octet-Counting vs Non-Transparent Framing (RFC 5425 / RFC 6587)**: Stream transports delimit messages with **octet counting** (`MSG-LEN SP SYSLOG-MSG`, starting with a digit), allowing embedded newlines and arbitrary payloads without ambiguity. Legacy newline-delimited "non-transparent framing" breaks on multi-line stack traces and lacks end-to-end integrity or privacy when run over plain TCP (RFC 6587 recommends RFC 5425 TLS whenever feasible).

## 3. Architecture & Operational Guardrails

| Hazard                                                 | Root Cause                                                      | Guardrail                                                                              |
| ------------------------------------------------------ | --------------------------------------------------------------- | -------------------------------------------------------------------------------------- |
| Multi-line stack traces split into corrupt log entries | Using legacy newline-delimited non-transparent TCP framing      | Configure collectors and forwarders for RFC 5425 / RFC 6587 **octet-counting** framing |
| Log injection or tampering on untrusted networks       | Sending plaintext UDP (RFC 5426) or plain TCP (RFC 6587) syslog | Transport syslog over RFC 5425 TLS (port 6514) with mutual certificate verification    |
| Downstream parser breakage on schema drift             | Mutating existing `SD-ID` / `PARAM-NAME` semantics in place     | Follow RFC 5424 Section 6.3.4: only add optional params or version with a new `SD-ID`  |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 5424: The Syslog Protocol -- RFC Editor](https://www.rfc-editor.org/info/rfc5424/)
- [RFC 5425: Transport Layer Security (TLS) Transport Mapping for Syslog -- RFC Editor](https://www.rfc-editor.org/info/rfc5425/)
- [RFC 6587: Transmission of Syslog Messages over TCP -- RFC Editor](https://www.rfc-editor.org/info/rfc6587/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Multi-line stack traces split into corrupt log entries | Using legacy newline-delimited non-transparent TCP framing | Configure collectors and forwarders for RFC 5425 / RFC 6587 **octet-counting** framing |
  | Log injection or tampering on untrusted networks | Sending plaintext UDP (RFC 5426) or plain TCP (RFC 6587) syslog | Transport syslog over RFC 5425 TLS (port 6514) with mutual certificate verification |
  | Downstream parser breakage on schema drift | Mutating existing `SD-ID` / `PARAM-NAME` semantics in place | Follow RFC 5424 Section 6.3.4: only add optional params or version with a new `SD-ID` |
