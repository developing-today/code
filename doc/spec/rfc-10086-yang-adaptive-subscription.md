# RFC 10086: Adaptive Subscription to YANG Notifications

- **Document:** RFC 10086 (Experimental, November 2026)
- **Authors:** Q. Wu, P. Liu, Q. Ma, W. Wang, Z. Niu
- **Working Group / Area:** NETCONF Working Group / Operations and Management Area (OPS)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10086/
- **DOI:** https://doi.org/10.17487/RFC10086
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 10086 defines an experimental extension to YANG-Push (RFC 8641) that allows a publisher to dynamically switch periodic push update intervals based on XPath 1.0 condition expressions without requiring a client round-trip to modify the subscription. Operators can configure a low-frequency baseline push period during normal operation and automatically accelerate telemetry cadence when monitored datastore values cross threshold conditions (for example, wireless signal degradation, queue congestion, or link utilization spikes).

The specification introduces the YANG 1.1 module `ietf-adaptive-subscription` (revision `2026-11-30`), namespace `urn:ietf:params:xml:ns:yang:ietf-adaptive-subscription`, prefix `adaps`. It builds on Subscribed Notifications (RFC 8639), YANG-Push (RFC 8641), and YANG Notification Capabilities (RFC 9196).

## 2. Architecture and Processing Model

In standard YANG-Push, a periodic subscription uses a fixed `period` leaf, forcing clients either to poll continuously at high frequency (wasting CPU and bandwidth) or to react slowly by issuing `modify-subscription` RPCs after receiving an alarm. Adaptive subscription moves the period-switching decision to the publisher:

1. **Multi-period registration:** The subscriber establishes or modifies a subscription using the `adaptive-periodic` update trigger, supplying a `list periodic` of candidate period entries keyed by `name`.
2. **Local condition evaluation:** The publisher evaluates each entry's XPath 1.0 `eval-expression` against the targeted datastore at the configured `eval-interval` (or on datastore changes when `eval-interval` is omitted, subject to publisher capability).
3. **Automatic period transition:** When a different `periodic` entry's `eval-expression` evaluates to `true`, the publisher switches the active push interval to that entry's `period` (and optional `anchor-time`) and emits an `adaptive-period-update` state notification.
4. **Mutual exclusion:** Multiple `eval-expression` criteria within the same subscription MUST be mutually exclusive. If two or more conditions evaluate to `true` simultaneously, the publisher treats this as a conflict (`multi-xpath-criteria-conflict` at establishment/modification or deterministic error handling at runtime).

## 3. YANG Data Model (`ietf-adaptive-subscription`)

### 3.1 Feature and Identity Definitions

- **Feature:** `adaptive-subscription` -- indicates server support for adaptive periodic YANG-Push subscriptions.
- **RPC Error Identities (Section 2.2):**
  - `adaptive-unsupported`: Returned on `establish-subscription` when the server does not support adaptive subscriptions for the requested target or parameters.
  - `xpath-evaluation-unsupported`: Returned on `establish-subscription` or `modify-subscription` when the server cannot evaluate the supplied `eval-expression`.
  - `evaluation-interval-unsupported`: Returned on `establish-subscription` or `modify-subscription` when the requested `eval-interval` cannot be satisfied (for example, shorter than the server's minimum evaluation granularity).
  - `multi-xpath-criteria-conflict`: Returned on `establish-subscription` or `modify-subscription` when multiple `eval-expression` entries overlap or conflict.

### 3.2 Update Trigger Augmentation

The module augments `yp:update-trigger` across five subscription contexts:

- `/sn:subscriptions/sn:subscription/yp:update-trigger`
- `/sn:establish-subscription/sn:input/yp:update-trigger`
- `/sn:modify-subscription/sn:input/yp:update-trigger`
- `/sn:subscription-started/yp:update-trigger`
- `/sn:subscription-modified/yp:update-trigger`

Each augmentation adds `case adaptive-periodic` containing:

| Node              | Type                  | Mandatory            | Semantics                                     |
| ----------------- | --------------------- | -------------------- | --------------------------------------------- |
| `list periodic`   | key `name` (`string`) | yes (min-elements 1) | Named adaptive period policy entries          |
| `eval-expression` | `yang:xpath1.0`       | yes                  | XPath 1.0 condition selecting this period     |
| `eval-interval`   | `yp:centiseconds`     | no                   | Evaluation cadence for `eval-expression`      |
| `period`          | `yp:centiseconds`     | yes                  | Push update interval when condition holds     |
| `anchor-time`     | `yang:date-and-time`  | no                   | Optional alignment anchor for periodic pushes |

### 3.3 XPath 1.0 Evaluation Rules

- Non-boolean XPath evaluation results MUST be converted to a boolean using the standard XPath 1.0 `boolean()` function.
- If a target node referenced by `eval-expression` is deleted or absent from the datastore, the expression MUST evaluate to `false`.
- Implementations SHOULD prefer simple same-type constant-threshold comparisons. Because XPath 1.0 represents all numbers as IEEE 754 double-precision floating-point values, exact precision may be lost for 64-bit integers (`int64`, `uint64`) and `decimal64` values exceeding 53 bits of significand.

### 3.4 Capability Discovery (RFC 9196 Augmentation)

The module augments `/sysc:system-capabilities/notc:subscription-capabilities` and per-node capabilities (`/sysc:system-capabilities/sysc:per-node-capabilities/notc:subscription-capabilities`) with:

- `adaptive-notifications-supported` (`bits`):
  - `config-changes`: Server supports adaptive subscription evaluation on configuration datastore nodes.
  - `state-changes`: Server supports adaptive subscription evaluation on operational state nodes.

### 3.5 State Notification (`adaptive-period-update`)

When the publisher switches the active push period, it sends `notification adaptive-period-update`, tagged with `sn:subscription-state-notification`. As a subscription state notification, it MUST NOT be dropped, filtered, or replayed. Payload fields:

- `id`: Subscription identifier (`sn:subscription-id`).
- `period`: Newly active periodic push interval (`yp:centiseconds`).
- `period-update-time`: Timestamp of the period switch (`yang:date-and-time`).
- `satisfied-criteria-data`: `anydata` carrying the datastore values that satisfied the triggering `eval-expression`.
- `yp:datastore-criteria`: Datastore and selection filter context inherited from YANG-Push.

## 4. Operational and Implementation Guidance

- **Oscillation detection:** Operators SHOULD monitor the frequency of `adaptive-period-update` notifications. Rapid alternation between periods indicates threshold flapping and SHOULD be mitigated with hysteresis bands or coarser `eval-interval` values.
- **Resource protection:** Complex XPath predicates over large operational tables can consume significant publisher CPU. Servers MAY reject unsupported or overly expensive expressions with `xpath-evaluation-unsupported`.
- **Precision boundaries:** When comparing `uint64` counters or high-precision `decimal64` gauges in XPath 1.0, policy authors must account for IEEE 754 double rounding beyond `2^53`.

## 5. Security Considerations

- Writable `periodic` list entries in configured subscriptions and RPC inputs for `establish-subscription` / `modify-subscription` MUST be protected by NETCONF Access Control Model (NACM, RFC 8341) rules.
- Transport sessions MUST run over secure channels (SSH, TLS, or QUIC) to prevent unauthorized tampering with `eval-expression` thresholds or forged `adaptive-period-update` notifications.
- Excessive `eval-interval` frequency or complex XPath expressions can be abused for CPU exhaustion; servers SHOULD enforce minimum `eval-interval` floors and expression complexity limits.

## 6. IANA Considerations

IANA registered the following entries for RFC 10086:

- **XML Registry (`ns`):** URI `urn:ietf:params:xml:ns:yang:ietf-adaptive-subscription`, Registrant Contact: IESG, XML: N/A.
- **YANG Module Names Registry:** Name `ietf-adaptive-subscription`, Namespace `urn:ietf:params:xml:ns:yang:ietf-adaptive-subscription`, Prefix `adaps`, Maintained by IANA: `N`, Reference: RFC 10086.
