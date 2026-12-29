# Research Supplement: OpenTelemetry Collector Contrib `nsxtreceiver`

- **Batch / Cell**: `21513-b418` / Track G (`G553-G555`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [opentelemetry-collector-contrib/receiver/nsxtreceiver/metadata.yaml](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/nsxtreceiver/metadata.yaml)
  - [OpenTelemetry Ecosystem Explorer: NSX-T Receiver](https://explorer.opentelemetry.io/collector/components/contrib/nsxtreceiver?type=receiver&version=0.160.0)

## 1. Component Overview

The NSX-T Receiver (`type: nsxt`, `class: receiver`) in `opentelemetry-collector-contrib` collects virtual networking telemetry from VMware NSX-T infrastructure by polling the NSX REST API. Its metrics are currently marked `stability: development` in `metadata.yaml`.

## 2. Resource Attributes and Metric Schema

`nsxtreceiver/metadata.yaml` defines resource attributes identifying each NSX node and interface, alongside node-level compute, memory, filesystem, and network metrics:

- **Resource Attributes (enabled by default)**:
  - `nsxt.node.id` (`string`): Identifier of the NSX Node.
  - `nsxt.node.name` (`string`): Name of the NSX Node.
  - `nsxt.node.type` (`string`): Type of the NSX Node.
  - Network interface name attribute (`string`) identifying the interface being measured.
- **Metric Dimensions (recommended enum attributes)**:
  - `class`: Distinguishes CPU usage allocated for DPDK (datapath) vs. non-DPDK (services) processes.
  - Network flow direction enum attribute.
  - Storage space state enum attribute.
  - Packet counter type enum attribute.
- **Key Metrics**:
  - Node CPU utilization (`gauge`, unit `%`): Average CPU used by the NSX node, segmented by DPDK vs. non-DPDK class.
  - Node filesystem usage (`sum`, unit `By`) and filesystem utilization (`gauge`, unit `%`).
  - Node memory cache usage (`sum`, unit `kBy`) and memory usage (`sum`, unit `kBy`).
  - `nsxt.node.network.io` (`sum`, cumulative, unit `By`, enabled by default): Bytes flowing through the node network interface.
  - Node network packet count (`sum`, unit `{packets}`): Packets flowing through the node network interface.

## 3. Architectural Notes and Relevance to `developing-today/code`

`nsxtreceiver` illustrates OpenTelemetry's `mdatagen`-driven schema discipline: separating resource identity (`nsxt.node.*`) from per-metric enum dimensions (such as datapath vs. control-plane CPU classes), declaring explicit UCUM units (`%`, `By`, `kBy`, `{packets}`), and recording cumulative temporality for monotonically increasing network I/O counters. These conventions map cleanly to telemetry exporters and observability instrumentation in `developing-today/code`.

## 4. Verification Checklist for Integrator

- Verify all source URLs resolve and match `receiver/nsxtreceiver/metadata.yaml`.
- Confirm ASCII cleanliness and markdown formatting (`git diff --check`).
