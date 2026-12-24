# Research Supplement: OpenTelemetry Collector -- `awscontainerinsightreceiver`

- **Primary source**: OpenTelemetry Collector Contrib `receiver/awscontainerinsightreceiver` documentation and configuration schema.
- **Canonical URL**: `https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/awscontainerinsightreceiver`
- **Track / Batch**: Track G (`G679-G681`) / `21513-b512`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Architecture

The `awscontainerinsightreceiver` collects infrastructure and workload metrics from **Amazon EKS** (Kubernetes) and **Amazon ECS** (EC2 launch type) nodes in the metric naming and dimension schema expected by **AWS CloudWatch Container Insights**. Deployed as a `DaemonSet` on Kubernetes (or daemon service on ECS), it gathers host/container resource telemetry locally and emits OpenTelemetry `pmetric.Metrics` typically paired downstream with `awsemfexporter` (CloudWatch Embedded Metric Format).

## 2. Core Configuration Options

```yaml
receivers:
  awscontainerinsightreceiver:
    collection_interval: 60s
    container_orchestrator: eks
    add_service_as_attribute: true
    prefer_full_pod_name: false
    add_full_pod_name_metric_label: false
    enable_control_plane_metrics: false
    tag_service: true
```

- **`container_orchestrator`**: Selects `eks` (default, Kubernetes via cAdvisor + kubelet + API server metadata) or `ecs` (ECS agent metadata + host cgroups/procfs).
- **`collection_interval`**: Defaults to `60s`, aligning with standard CloudWatch metric resolution and cost budgets.
- **`add_service_as_attribute`**: Enriches pod/container metrics with owning Kubernetes Service names (`Service` attribute) via API server lookups.
- **`prefer_full_pod_name` / `add_full_pod_name_metric_label`**: Controls whether pod names are normalized (stripping ReplicaSet/Job suffixes to reduce CloudWatch custom metric cardinality) or preserved verbatim.
- **`enable_control_plane_metrics`**: Opt-in scraping of EKS/Kubernetes control plane components (API server, etcd) when running with appropriate cluster permissions.

## 3. Host Mounts and RBAC Requirements (EKS DaemonSet)

To read node and container cgroup/network/filesystem metrics accurately, the Collector pod requires:

- **Read-only host mounts**: `/rootfs` (`/`), `/var/run/docker.sock` or containerd socket (where applicable), `/var/lib/docker`, `/sys`, and `/dev/disk`.
- **Kubernetes RBAC**: `get`, `list`, and `watch` on `pods`, `nodes`, `nodes/proxy`, `nodes/stats`, `endpoints`, and `services` (plus `deployments`/`replicasets` for owner-reference resolution).
- **IMDS access**: Reachability to EC2 Instance Metadata Service (IMDSv2) for `InstanceId`, `InstanceType`, `ClusterName`, and `AutoScalingGroupName` enrichment.

## 4. Operational Tradeoffs

- **Cardinality management**: Enabling `add_full_pod_name_metric_label: true` in high-churn clusters multiplies unique CloudWatch metric streams and cost; keep it disabled unless per-pod billing/debugging is explicitly budgeted.
- **Portability**: Because `awscontainerinsightreceiver` emits AWS-specific metric names (`pod_cpu_utilization`, `node_memory_utilization`) tailored to CloudWatch Container Insights dashboards, vendor-neutral clusters should prefer `kubeletstatsreceiver` + `hostmetricsreceiver` + `k8sclusterreceiver`.
