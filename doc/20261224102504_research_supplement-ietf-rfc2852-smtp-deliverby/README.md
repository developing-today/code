# IETF RFC 2852: Deliver By SMTP Service Extension (`DELIVERBY`)

- **Batch / Cell**: `21513-b627` / Track E (`E829-E831`)
- **Primary Source**: [RFC 2852 -- Deliver By SMTP Service Extension](https://www.rfc-editor.org/info/rfc2852/)
- **Metadata**: Standards Track, published June 2000; Author: D. Newman; Updates RFC 1894
- **Scope**: Additive research supplement (`Refs #21513`, `Refs #18437`, `Refs #20785`)

## 1. Purpose and Extension Framework

Time-sensitive email messages (such as alerts, expirations, or SLA-bound notifications) often lose value if delayed indefinitely in MTA retry queues. RFC 2852 defines the `DELIVERBY` SMTP service extension, enabling an SMTP client to specify a delivery deadline (`by-time`) and an expiration policy (`by-mode`) per message without introducing any new SMTP verbs.

## 2. EHLO Advertisement and `MAIL FROM` Parameter

- **EHLO Keyword**: `DELIVERBY` with an optional positive integer parameter `min-by-time` (in seconds), indicating the minimum `by-time` value the server will accept when `by-mode` is `"R"`.
- **`MAIL FROM` Parameter**: Adds one optional ESMTP parameter `BY=<by-time>;<by-mode>[<by-trace>]` to the `MAIL FROM` command:
  - `by-time`: Signed integer seconds (`-999999999` to `+999999999`).
  - `by-mode`: Either `"R"` (Return) or `"N"` (Notify).
  - `by-trace` (optional): `"T"` requesting a relayed/expanded trace DSN when the message is relayed to a non-`DELIVERBY` MTA or delivered.
- **Command Line Length**: Supporting `BY=...` increases the maximum length of the `MAIL FROM` command line by 17 characters.

## 3. Semantics of `by-mode` (`R` vs `N`)

| `by-mode`      | Allowed `by-time`                                                                                | Expiration Behavior                                                                                                                                                                               |
| -------------- | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `"R"` (Return) | Strictly positive (`> 0`), and `>= min-by-time` if advertised                                    | If the message cannot be delivered (or relayed to a `DELIVERBY`-capable MTA) before `by-time` elapses, the MTA MUST NOT deliver it and MUST return a failure DSN (`5.4.7 Delivery time expired`). |
| `"N"` (Notify) | Positive, zero, or negative (`0` or negative means the deadline passed `-(by-time)` seconds ago) | If the deadline passes before delivery, the MTA sends a delay/expiration notification DSN while continuing normal delivery attempts.                                                              |

## 4. Relaying and Decrementing Rules

1. **Clock-Independent Relative Time**: Because `by-time` is expressed as relative seconds rather than an absolute timestamp, MTAs do not require synchronized wall clocks; each hop decrements `by-time` by the elapsed queue time before forwarding.
2. **Non-`DELIVERBY` Next Hop**: If a relay MTA must forward a `"R"`-mode message to a next-hop server that does not advertise `DELIVERBY`, and the remaining `by-time` is insufficient or the policy forbids unmonitored relay, the MTA returns the message rather than silently dropping the deadline constraint.
3. **RFC 1894 Update**: RFC 2852 updates RFC 1894 (Delivery Status Notifications) to cover `DELIVERBY` delay/failure reporting and trace semantics.

## 5. References

- [RFC 2852 -- Deliver By SMTP Service Extension](https://www.rfc-editor.org/info/rfc2852/)
