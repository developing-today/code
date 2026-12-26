# Research Supplement: RFC 9675 - Delay-Tolerant Networking Management Architecture (DTNMA)

- **Batch / Track**: 21513-b670 / Track D (D886-D888)
- **Primary Source**: IETF RFC 9675, _Delay-Tolerant Networking Management Architecture (DTNMA)_, Informational, November 2024
- **Authors / Area**: E. Birrane, III, S. Heiner, E. Annis, DTN Working Group / Internet Area (INT)
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9675/ (DOI: 10.17487/RFC9675)
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9675 defines the Delay-Tolerant Networking Management Architecture (DTNMA), a logical architecture for monitoring and controlling devices operating across challenged networks characterized by long propagation delays (seconds to days), frequent partitions, unidirectional or asymmetric links, and unavailable infrastructure services (such as DNS or CAs). Rather than relying on synchronous query-response protocols (SNMP, NETCONF, RESTCONF, gNMI), DTNMA shifts to open-loop control, pre-shared data definitions, adaptive push reporting, local data fusion, and deterministic stimulus-response autonomy engines co-resident on managed devices.

## 2. Core Architectural Model

### 2.1 Two-Tiered Management & Many-to-Many Associations

- **DTNMA Agent (DA)**: Local operator co-resident on a managed device. Runs a Rule Database, Autonomy Engine, Data Fusion pipelines, and Control interfaces to self-manage applications during extended disconnectivity.
- **DTNMA Manager (DM)**: Remote operator that encodes open-loop policy directives for DAs and asynchronously collects out-of-order data reports during intermittent contact windows.
- **Decoupled Associations**: Supports many-to-many DM-to-DA relationships, independent "control from" and "reporting to" associations, multi-domain ACL authorization, and cascading gateway nodes acting as both DA and DM.

### 2.2 Desirable Properties & Contrast with Conventional Protocols

- **Open-Loop Adaptive Push**: Replaces pull-based round-trip queries with agent-scheduled or state-triggered report pushes queued locally until connectivity resumes.
- **Universal, Unique Data Identification**: Avoids relative/index-based lookups that break across reconnections; prefers globally unique identifiers and compact schema-referenced reports.
- **Runtime Data Definitions & Local Fusion**: Allows DMs to define temporary derived variables (`DEF(ACL, ID, EXPR)`) and custom report schemas (`PROD(P, ID)`) so DAs fuse counters locally and shrink wire traffic.
- **Transport Agnostic**: Operates over Bundle Protocol v7 (RFC 9171) or any store-and-forward transport without presuming TCP/HTTP/TLS sessions.

### 2.3 Deterministic Logical Autonomy Model

- **Stimulus-Response Rules**: Structured as `IF <common condition> THEN IF <specific condition> THEN <response>` to enable efficient bulk predicate evaluation on constrained nodes.
- **Six Forensic Determinism Invariants**: Strong typing, acyclic dependency graphs, explicit data freshness indicators (avoiding stale-sensor triggers), pervasive parameterization, configurable object cardinality caps, and Control-based updates (precondition-checked procedures and ordered macros with local rollback/safing rather than raw datastore overwrites).
- **No Synchronous Return Codes**: Because Controls execute asynchronously without a caller waiting, Control failure becomes local DA state that can trigger local recovery rules and is observed remotely via subsequent data reports.

## 3. Architectural Applicability to developing-today/code

- **Offline-First Fleet & Edge Watchdogs (`fleet`, `id`)**: Designing edge agents around pre-shared policy rules, local data fusion, and queued schema-referenced reports ensures continuous self-healing across WAN outages or intermittent relays.
- **Forensic Determinism & Staleness Gates**: Enforcing strong typing, acyclic rule dependencies, freshness checks, and bounded cardinality caps prevents runaway local automation and supports deterministic post-incident reconstruction.
- **Control-Based Mutations Over Raw Config Writes**: Applying state transitions through precondition-checked Controls with explicit safing/rollback avoids half-applied configurations during disconnects.

## 4. Verification & Handoff Notes

- Strictly additive documentation supplement; no runtime code, Cargo manifests, or build files modified.
- `compiled_by_producer: false`; integrator should verify clean `git am --3way` application and markdown hygiene.
