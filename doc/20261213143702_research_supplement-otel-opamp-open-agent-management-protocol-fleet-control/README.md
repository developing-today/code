# Research Supplement: OpenTelemetry OpAMP -- Open Agent Management Protocol

- **Batch**: `21513-b114` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G148`-`G150`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the fleet management protocol, capability model, and Collector deployment patterns defined in the [OpenTelemetry OpAMP Specification](https://opentelemetry.io/docs/specs/opamp/) and [OpenTelemetry Collector Management Documentation](https://opentelemetry.io/docs/collector/management/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Vendor-Agnostic Client-Server Control Plane

- **Core Capabilities**: OpAMP is a vendor-agnostic network protocol (Protobuf messages over persistent WebSocket or HTTP polling) enabling an **OpAMP Server** control plane to manage large, heterogeneous fleets of telemetry agents (OpenTelemetry Collectors, Fluent Bit, or custom agents):
  - **Remote Configuration**: Push updated telemetry pipeline configs and receive effective-config status back from agents.
  - **Status & Heartbeating**: Agents report identifying attributes (type, version, OS) and health status so the server can tailor configurations per group or host.
  - **Own Telemetry via OTLP**: Agents export their own process metrics (CPU, RAM) and pipeline metrics (throughput, backpressure) to an OTLP-compatible backend.
  - **Package & Certificate Lifecycle**: Supports secure package downloads, controlled upgrades/downgrades, and client-side TLS certificate rotation and revocation.

### 2.2 Integrated Client vs. Supervisor Deployment Models

- **Integrated Client Model**: The OpAMP client runs inside the agent process itself (e.g., via Collector extensions), suitable for lightweight status reporting and in-process reloads.
- **Supervisor Process Model**: A dedicated on-host or sidecar **OpAMP Supervisor** process manages the Collector binary lifecycle -- validating incoming configurations, performing safe restarts, reverting to the last known-good configuration if a bad config causes a crash, and executing binary upgrades.

## 3. Architecture & Operational Guardrails

| Hazard                                                     | Root Cause                                                                           | Guardrail                                                                                                     |
| ---------------------------------------------------------- | ------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------- |
| Fleet-wide telemetry outage from a malformed pushed config | Applying unvalidated remote configs directly in an integrated agent without rollback | Run Collectors under an OpAMP Supervisor that validates configs and rolls back automatically on startup crash |
| Opening inbound firewall ports on thousands of hosts       | Attempting push-based SSH/API agent management into private subnets                  | Use OpAMP's outbound client-initiated WebSocket or HTTP polling connections to the central OpAMP Server       |
| Unmonitored Collector OOMs or queue drops                  | Relying solely on OpAMP heartbeats without observing pipeline backpressure           | Configure OpAMP-managed agents to emit their own OTLP health and pipeline backpressure metrics                |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Open Agent Management Protocol (OpAMP) Specification -- OpenTelemetry](https://opentelemetry.io/docs/specs/opamp/)
- [Collector Management -- OpenTelemetry Documentation](https://opentelemetry.io/docs/collector/management/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Opening inbound firewall ports on thousands of hosts | Attempting push-based SSH/API agent management into private subnets | Use OpAMP's outbound client-initiated WebSocket or HTTP polling connections to the central OpAMP Server |
  | Unmonitored Collector OOMs or queue drops | Relying solely on OpAMP heartbeats without observing pipeline backpressure | Configure OpAMP-managed agents to emit their own OTLP health and pipeline backpressure metrics |
