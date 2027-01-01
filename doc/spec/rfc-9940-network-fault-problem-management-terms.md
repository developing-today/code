# RFC 9940: Some Key Terms for Network Fault and Problem Management

- **RFC:** [RFC 9940](https://www.rfc-editor.org/info/rfc9940/)
- **Title:** Some Key Terms for Network Fault and Problem Management
- **Status:** Informational (IETF Stream)
- **Working Group / Area:** Network Management Operations (NMOP) WG / Operations and Management Area (OPS)
- **Published:** April 2026
- **Authors:** N. Davis, Ed. (Ciena), A. Farrel, Ed. (Old Dog Consulting), T. Graf (Swisscom), Q. Wu (Huawei), C. Yu (Huawei)
- **DOI:** `10.17487/RFC9940`
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Overview and Scope

RFC 9940 establishes a shared vocabulary for network fault and problem management within the IETF, specifically targeting YANG data models and management protocols that report, expose, or manage faults and problems at the network layer and below. Informed by RFC 3877 and RFC 8632 without depending on them, it standardizes eight primary terms -- **Event**, **State**, **Fault**, **Problem**, **Symptom**, **Cause**, **Alert**, and **Alarm** -- and recommends capitalizing them when referenced by downstream documents.

## 2. Context Terminology Cascade (Section 3.1)

RFC 9940 models operational visibility as a four-stage cascade:

1. **Network Telemetry** (RFC 9232): Collecting operational network data categorized by network plane (L1/L2/L3), excluding service-intent definitions (RFC 9315).
2. **Network Monitoring:** Maintaining a continuous record of topology-level network functions (traffic patterns, device health, performance metrics, overall behavior), distinct from single-resource monitoring.
3. **Network Analytics:** Deriving analytical insights (for example, Symptoms) from recorded operational data via software, systems, or human operators.
4. **Network Observability:** Enabling behavioral assessment from logs, alarms, traces, and enriched operational data to detect Symptoms, Anomalies, and Causes by comparing observed state against expected state.

## 3. Core Terms (Sections 3.2 - 3.3)

| Term                                     | Definition Summary                                                                                                                                          |
| ---------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Resource**                             | Recursive element of a network system (e.g., a node composed of interfaces).                                                                                |
| **Characteristic**                       | Observable or measurable aspect of a Resource (analogous to Metric in RFC 9417).                                                                            |
| **Value**                                | Measure of a Characteristic (categorical, integer count/gauge, or continuous analog).                                                                       |
| **Change**                               | Variation in a Characteristic's Value over time ("Value Change"); not all Changes have Relevance.                                                           |
| **Event**                                | Variation in Value of a Characteristic at a distinct moment in time (negligible period).                                                                    |
| **Condition**                            | Interpretation of one or more Characteristic Values with respect to working order.                                                                          |
| **State**                                | Particular Condition a Resource holds at a specific time ("Resource State", distinct from NMDA operational state in RFC 8342).                              |
| **Detect / Detection**                   | Noticing a State, Change, Event, or activity from an observer's perspective.                                                                                |
| **Relevance**                            | Policy- and intent-relative evaluation determining whether an Event, State, or Value is noteworthy.                                                         |
| **Occurrence**                           | Recursive concept denoting a Relevant Event or Relevant Change (or aggregation thereof).                                                                    |
| **Fault**                                | Undesired Occurrence at a moment in time that may indicate a current or future undesired State; may link to a Cause (see RFC 8632).                         |
| **Problem**                              | Undesired State that may require remedial action; carries a historic dimension (an unexplained recent Fault remains a Problem even after service recovers). |
| **Cause**                                | Events (Detected or otherwise) that gave rise to a Fault or Problem.                                                                                        |
| **Incident**                             | Undesired Occurrence such as service interruption, degradation, or below-target performance resulting from one or more Problems.                            |
| **Symptom**                              | Observable Value, Change, State, Event, or Condition indicating a Problem or potential Problem.                                                             |
| **Anomaly**                              | Unusual or unexpected Event or pattern in forwarding, control, or management plane data deviating from normal behavior.                                     |
| **Alert**                                | Indication of a Fault (or transition to an Alarm State).                                                                                                    |
| **Alarm**                                | Undesirable Resource State requiring corrective action (RFC 8632); transition to Alarm State may emit an Alert.                                             |
| **Intermittent / Transient / Recurrent** | Non-continuous State recurring in a timeframe (`Intermittent`), occurring once (`Transient`), or a resolved Problem that returns (`Recurrent`).             |

## 4. Workflow Relationships and Thresholds (Section 4)

- **Event Workflow:** `Event -> Relevance -> Occurrence -> Fault -> Alert -> Alarm`, with Occurrences/Faults also feeding `State`, `Problem`, and `Cause`.
- **State Workflow:** `State -> Relevance -> Problem -> Symptom / Cause / Incident / Alarm -> Alert`.
- **Thresholds and Dampening:** Analog Values and Event counts evaluated over time cross policy-driven thresholds to generate Events/States; implementations must dampen "flapping" to preserve stable State observation and avoid overwhelming management systems.

## 5. Security, Privacy, and IANA Considerations (Sections 5 - 7)

- **Security:** Fault and Problem records can expose internal topology vulnerabilities; fault-reporting pipelines are targets for notification-flooding DoS and false/masked fault injection.
- **Privacy:** Telemetry and monitoring records may capture end-user traffic metadata and operator internals and must be access-controlled across their retention lifetime.
- **IANA Considerations:** This document has no IANA actions.
