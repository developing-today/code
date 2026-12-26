# Cloudflare Containers (Durable Object Container API & Sandboxes 1.0) and Workers VPC (`vpc_services` & `vpc_networks` / Cloudflare Mesh) for `Fleet`, `Launchpad`, and Homelab (2026)

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`lane4-b077`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`
- **Primary targets**: `Fleet`, `Launchpad`, `id`, `Super`, Cloudflare / Nix, Threadripper Homelab
- **Related catalog notes**:
  - [Turso 0.8.4 & Turso Cloud: MVCC `BEGIN CONCURRENT`, Native Encryption, and BYOK (2026)](./turso-084-and-turso-cloud-mvcc-begin-concurrent-native-encryption-and-byok-2026.md)
  - [Turso/Limbo Rust SQLite & Cloudflare D1 Read Replication (2026)](./turso-limbo-rust-sqlite-and-cloudflare-d1-read-replication-2026.md)
  - [SeaweedFS 4.59 vs. Garage 2.6, Ceph RGW, and Cloudflare R2 for Nix Cache and Atlas Storage (2026)](./seaweedfs-459-vs-garage-26-ceph-rgw-and-cloudflare-r2-for-nix-cache-and-atlas-storage-2026.md)
  - [Talos Linux 1.15 Hypervisor, TPM Lock, and Sidero Omni 1.15 (2026)](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
  - [Neon Pageserver vs. CloudNativePG and LINSTOR for Branching Postgres on Talos and R2 (2026)](./neon-pageserver-vs-cloudnativepg-and-linstor-for-branching-postgres-on-talos-and-r2-2026.md)
  - [SPIFFE/SPIRE Workload Identity on Kubernetes and Talos (2026)](./spiffe-spire-workload-identity-k8s-talos-2026.md)

## Executive Summary

By December 2026, Cloudflare's edge compute and private-network connectivity stack underwent two major architectural shifts that directly affect how `Fleet`, `Launchpad`, `id`, and our Threadripper/Talos homelab connect to Workers:

1. **Cloudflare Containers moved off `@cloudflare/containers` to the native Durable Object Container API (`this.ctx.container`)**: Updated December 3–16, 2026, Cloudflare deprecated the wrapper `@cloudflare/containers` package (`Container` class) in favor of extending `DurableObject` from `cloudflare:workers` directly and controlling Linux microVMs (`linux/amd64`) via `this.ctx.container` ([Migrate to Durable Object Container API, Dec 3, 2026](https://developers.cloudflare.com/containers/guides/migrate-to-durable-object-container-api/); [Durable Object Container API](https://developers.cloudflare.com/containers/api/durable-object-container/); [Lifecycle of a Container, Dec 16, 2026](https://developers.cloudflare.com/containers/concepts/architecture/)). In parallel, **Cloudflare Sandboxes 1.0** decoupled container lifecycle ownership from file/R2-mount helpers (whereas `@cloudflare/sandbox` 0.x owned the container lifecycle; [TestMu AI analysis citing Dec 16, 2026 Cloudflare docs](https://www.testmuai.com/blog/cloudflare-sandbox/)).
2. **Cloudflare Workers VPC (Beta, updated Dec 22, 2026)** expanded beyond single-target `vpc_services` to full **`vpc_networks`** (`cf1:network`, `cf1:vnet:<UUID>`, or direct Cloudflare Tunnel bindings), letting Workers, Durable Object alarms, Queue consumers, and Cron Triggers reach private APIs, databases, and S3 buckets over **Cloudflare Tunnel**, **Cloudflare Mesh** (formerly WARP Connector), or **Cloudflare WAN** (GRE/IPsec/CNI), as well as egress to the public Internet through Cloudflare Gateway with Zero Trust policy enforcement and per-Worker Network Session Logs ([Cloudflare Workers VPC Overview, Dec 22, 2026](https://developers.cloudflare.com/workers-vpc/); [VPC Networks, Dec 22, 2026](https://developers.cloudflare.com/workers-vpc/configuration/vpc-networks/); [May 21, 2026 Changelog](https://developers.cloudflare.com/changelog/post/2026-05-21-vpc-networks-cloudflare-wan/)).

## 1. Cloudflare Containers: Native Durable Object Container API & Sandboxes 1.0

Every Cloudflare Container runs a `linux/amd64` image inside a Linux VM managed and proxied exclusively by a **Durable Object** — a Worker can never address a container directly without routing through its owning Durable Object ([Lifecycle of a Container](https://developers.cloudflare.com/containers/concepts/architecture/)).

### Key Verified Semantics & Operational Failure Modes

- **Deprecation of `@cloudflare/containers` (Dec 3, 2026)**: Existing Workers can migrate in place without creating a new Durable Object migration tag as long as the Worker name, exported class name, binding, and container image remain unchanged — replacing `Container` with `DurableObject`, `start()` with `ctx.container.start()`, `sleepAfter` with `setInactivityTimeout()`, and `containerFetch()` with `getTcpPort(port).fetch()` ([Migration Guide](https://developers.cloudflare.com/containers/guides/migrate-to-durable-object-container-api/)).
- **`running === true` does NOT mean port-ready**: `ctx.container.start()` sets `running` to `true` immediately after option validation, before the VM or application port is ready; callers must check application health / port readiness and attach `monitor()` to catch startup failures or non-zero exit codes ([Durable Object Container API](https://developers.cloudflare.com/containers/api/durable-object-container/)).
- **Non-colocated placement**: Durable Objects and their Container instances are **not guaranteed to run in the same geographic location**; Cloudflare places the container for startup speed and capacity, and a restarted container after inactivity may land in a different region ([Lifecycle of a Container](https://developers.cloudflare.com/containers/concepts/architecture/)).
- **Rootfs snapshots vs. ephemeral disk**: `snapshotContainer()` (public beta, requires `schedulingPolicy: "durable-object"`) captures an **immutable point-in-time snapshot of the writable root filesystem** with a 30-day TTL (refreshed on restore). It does **not** capture RAM, running processes, or separately mounted filesystems; restored containers re-run their entrypoint, and un-snapshotted disk files are lost on stop unless persisted in R2 or Durable Object SQLite (`this.ctx.storage`).
- **Process-tree & output-buffering hazards**: `kill()` and `signal()` target only the direct process started by `exec()`, not grandchild processes spawned by `bash -c`; `output()` buffers all stdout/stderr inside Durable Object memory (counting against DO memory limits), so large streams must be read concurrently.
- **Outbound traffic intercepts**: Containers support up to **64 hostname targets** or **128 IP/CIDR targets**; intercepts cannot be removed while a container runs (dynamic routing requires registering `interceptAllOutboundHttp()` or `*` at startup).
- **Sizing & pricing (verified Dec 2026 docs via [TestMu AI](https://www.testmuai.com/blog/cloudflare-sandbox/))**: Six instance types from `lite` (1/16 vCPU, 256 MiB RAM, 2 GB disk) to `standard-4` (4 vCPU, 12 GiB RAM, 20 GB disk), inactivity timeout up to 6 hours (in-container CPU work alone does not reset DO inactivity), billed per 10 ms beyond Workers Paid plan included quotas (25 GiB-hours RAM, 375 vCPU-minutes, 200 GB-hours disk/month).

## 2. Workers VPC: `vpc_services` vs. `vpc_networks` (`cf1:network`)

Workers VPC (still in **beta** as of Dec 22, 2026; currently free on all Workers plans) bridges Cloudflare Workers to private homelab, cloud, or enterprise networks without exposing public origin ports ([Workers VPC Overview](https://developers.cloudflare.com/workers-vpc/)).

| Dimension                             | `vpc_services`                                                | `vpc_networks` (`cf1:network` / `cf1:vnet:<UUID>`)                                                                                                                                         |
| ------------------------------------- | ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Scoping**                           | One binding per specific target host and port (`service_id`). | Broad access to an entire Cloudflare Tunnel, virtual network, Cloudflare Mesh nodes, or Cloudflare WAN on-ramps (GRE/IPsec/CNI), routed dynamically by the `fetch()` / `connect()` target. |
| **Public Internet Zero Trust egress** | Not its primary role.                                         | Binding `cf1:network` routes public egress through Cloudflare Gateway with DNS/HTTP/Network policies and logs — **no Tunnel/Mesh/WAN on-ramp required**.                                   |
| **Execution contexts**                | Request handlers, DOs, Queues, Crons.                         | Same — works inside request handlers, Durable Object alarms, Queue consumers, and Cron Triggers (only calls on the binding transit Gateway; global `fetch()` bypasses it).                 |
| **Observability & IAM**               | Per-service binding.                                          | Requires **Connectivity Directory Admin** role; Zero Trust Network Session Logs emit `OnrampType=WORKERS_VPC`, `SourceName`, and `SourceID` (requires redeploying older Workers).          |

### Critical Caveats for Homelab & Production

- **Gateway Forward policy pitfall (beta)**: Cloudflare Gateway currently **drops HTTP traffic from Workers VPC** if it matches a Forward policy; operators must explicitly exclude Workers VPC traffic from Forward policies ([VPC Networks Docs](https://developers.cloudflare.com/workers-vpc/configuration/vpc-networks/)).
- **Static egress IPs**: Smart Shield Dedicated CDN Egress IPs do **not** apply to `connect()` or `cf1:network` traffic.
- **TCP/TLS `connect()` semantics**: `connect()` supports plaintext TCP and TLS, completing the TLS handshake before `socket.opened` resolves (buffering writes until handshake completion). For Cloudflare WAN on-ramps, return routing for `100.64.0.0/12` is required.

## 3. Concrete Relevance to `Fleet`, `Launchpad`, `id`, and Threadripper/Talos Homelab

1. **Private Workers-to-Homelab bridge without public origin exposure**: Pair `vpc_services` (strict least-privilege host:port bindings) over **Cloudflare Tunnel** or **Cloudflare Mesh** to let Cloudflare Workers (`Launchpad`, `id` edge auth, Nix binary cache indexers) call private Talos/K8s or SeaweedFS/Turso endpoints on the Threadripper homelab without opening inbound firewall ports.
2. **Avoid `@cloudflare/containers` in new `Fleet` / `Launchpad` builds**: Target the native `DurableObject` + `this.ctx.container` API (`schedulingPolicy: "durable-object"`) directly, using Durable Object SQLite for metadata/state, R2 mounts or `snapshotContainer()` for workspace persistence, and explicit port-readiness loops + `monitor()` error handling.
3. **Egress-controlled agent sandboxes**: For untrusted build/test jobs or agent tools on Cloudflare, combine **Sandboxes 1.0** (`this.ctx.container` + `interceptAllOutboundHttp()`) with `cf1:network` Gateway egress filtering so container secrets stay inside the Worker/DO while outbound domains are policy-logged.
4. **Beta caution**: Both `schedulingPolicy: "durable-object"` / `snapshotContainer()` and Workers VPC remain in beta; keep Nix/Terraform configs modular so endpoints can fall back to standard Cloudflare Tunnel HTTPS origins if beta APIs change before GA.

## References

1. [Cloudflare Developer Docs — _Durable Object Container API_](https://developers.cloudflare.com/containers/api/durable-object-container/)
2. [Cloudflare Developer Docs — _Lifecycle of a Container_ (updated Dec 16, 2026)](https://developers.cloudflare.com/containers/concepts/architecture/)
3. [Cloudflare Developer Docs — _Migrate from the Container class to the Durable Object Container API_ (updated Dec 3, 2026)](https://developers.cloudflare.com/containers/guides/migrate-to-durable-object-container-api/)
4. [Cloudflare Developer Docs — _Overview · Cloudflare Workers VPC_ (updated Dec 22, 2026)](https://developers.cloudflare.com/workers-vpc/)
5. [Cloudflare Developer Docs — _VPC Networks_ (updated Dec 22, 2026)](https://developers.cloudflare.com/workers-vpc/configuration/vpc-networks/)
6. [Cloudflare Changelog — _Reach Cloudflare WAN destinations from Workers VPC_ (May 21, 2026)](https://developers.cloudflare.com/changelog/post/2026-05-21-vpc-networks-cloudflare-wan/)
7. [TestMu AI — _Cloudflare Sandbox: How It Works, Limits and Pricing_ (Dec 16, 2026)](https://www.testmuai.com/blog/cloudflare-sandbox/)
