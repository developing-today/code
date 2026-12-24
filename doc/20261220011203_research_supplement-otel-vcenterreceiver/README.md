# Research Supplement: OpenTelemetry Collector Contrib `vcenterreceiver`

- **Batch / Cell**: `21513-b420` / Track G (`G556-G558`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [opentelemetry-collector-contrib/receiver/vcenterreceiver/metadata.yaml](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/vcenterreceiver/metadata.yaml)
  - [Go Package Docs: `vcenterreceiver`](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/vcenterreceiver)
  - [Elastic vSphere OpenTelemetry Integration Reference](https://www.elastic.co/docs/reference/integrations/vsphere_otel)

## 1. Component Overview

The vCenter Receiver (`type: vcenter`) in `opentelemetry-collector-contrib` scrapes virtualization and infrastructure telemetry from a VMware vCenter Server or SDK-enabled ESXi host over HTTPS (port 443) using VMware vSphere APIs (vSphere 6.5+, tested against vSphere 7.0).

## 2. Permissions and Metric Surface

- **Access Requirements**: Operates with a Read-only or View user account on vCenter Server; for full metric coverage, the account can be granted `Performance.ModifyIntervals` (or equivalent) so the receiver can configure statistics collection levels.
- **Metric Categories**: Covers cluster, host, datastore, and virtual machine availability, CPU, memory pressure, storage capacity, and vSAN performance metrics.
- **Example vSAN Metric Schema (`metadata.yaml`)**:
  - vSAN operations rate (`gauge`, `int`, unit `{operations/s}`, `stability: development`, attribute `vsan_operation_type`).
  - `vcenter.vm.vsan.throughput` (`gauge`, `double`, unit `By/s`, enabled by default, `stability: development`, attribute `vsan_throughput_direction`).

## 3. Architectural Notes and Relevance to `developing-today/code`

`vcenterreceiver` exemplifies least-privilege API polling in OpenTelemetry Collector Contrib: separating baseline read-only discovery from optional statistics-interval privileges while organizing multi-tier hypervisor metrics (host, VM, datastore, vSAN) under consistent `mdatagen` schemas and UCUM units (`By/s`, `{operations/s}`).

## 4. Verification Checklist for Integrator

- Verify all source URLs resolve and match `receiver/vcenterreceiver/metadata.yaml`.
- Confirm ASCII cleanliness and markdown formatting (`git diff --check`).
