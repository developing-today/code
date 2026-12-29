# Google Jupiter Rising (SIGCOMM '15): Clos Topologies, Building Blocks, and Centralized Control

- **Story / Refs**: `developing-today/code#21513`, `Refs #18437`, `Refs #20785`
- **Track / Cells**: Track A (`A400`-`A402`)
- **Primary Sources**:
  - Arjun Singh et al., _Jupiter Rising: A Decade of Clos Topologies and Centralized Control in Google's Datacenter Network_, ACM SIGCOMM 2015: https://conferences.sigcomm.org/sigcomm/2015/pdf/papers/p183.pdf
  - Google Cloud Blog, _Speed, scale, and reliability: 25 years of data center networking_: https://cloud.google.com/blog/products/networking/speed-scale-reliability-25-years-of-data-center-networking

## 1. Architectural Motivation & Core Themes

Google's _Jupiter Rising_ (SIGCOMM '15) documents five generations of datacenter fabrics (culminating in Jupiter, first deployed in production in 2012 and scaling to 1.3 Pb/s of aggregate bisection bandwidth). Three themes unify the design:

1. **Merchant switching silicon**: Replacing monolithic high-radix chassis routers with parallel arrays of commodity merchant switch chips, analogous to scaling compute with commodity servers.
2. **Multi-stage Clos topologies**: Achieving near-arbitrary horizontal scale and uniform bandwidth across clusters while isolating failures to small fractions of total fabric capacity.
3. **Centralized Software-Defined Networking (SDN) control**: Treating the datacenter network as a single managed fabric with tens of thousands of ports rather than hundreds of autonomous switches performing distributed discovery.

## 2. Jupiter Hardware Hierarchy

Jupiter's 40G datacenter-scale fabric is composed hierarchically from a uniform 4U modular building block called **Centauri**:

- **Centauri (Basic Unit)**: A 4U chassis housing 2 line cards with 2 merchant switching chips per card and a dedicated CPU module. Each Centauri exposes `64 x 40G` front-panel ports (`4 x [16 x 40G]` with no internal backplane switching between the four chips).
- **Middle Block (MB)**: Constructed from 4 Centauri units as a 2-stage network, providing `256 x 10G` downlinks to Top-of-Rack (ToR) switches and `64 x 40G` uplinks toward the spine.
- **Aggregation Block (AgB)**: Composed of 8 Middle Blocks, exposing `2048 x 10G` links downward to ToRs and `512 x 40G` links upward to the spine layer.
- **Spine Block (SpB)**: Built from 6 Centauri units exposing `128 x 40G` links downward to interconnect up to 64 Aggregation Blocks across the building-scale fabric.
- **External / Cluster Connectivity**: Dedicated aggregation blocks connect outward instead of to ToRs, acting as cluster routers that speak eBGP externally and Google's internal iBGP distribution internally.

## 3. Fault Domains, Routing, and Operational Engineering

- **Modular fault isolation**: Interconnect blocks are partitioned into independent control/failure domains so draining or losing one block for maintenance or upgrade temporarily reduces available capacity by a bounded fraction (e.g., 25% across a 4-block domain) without tearing down the fabric.
- **Centralized control plane vs. distributed discovery**: Eliminating distributed topology discovery across tens of thousands of ports removes protocol storm failure modes and enables deterministic path computation and staged software upgrades.
- **Incremental radix & optical evolution**: Later Jupiter generations built on this modular block abstraction by introducing MEMS-based Optical Circuit Switches (OCS) and WDM transceivers so multi-generational aggregation blocks can coexist and upgrade incrementally on live fabrics.

## 4. Verification Checklist for Spec & Architecture Reviews

- Confirm multi-stage fabrics specify exact oversubscription ratios at each tier (ToR-to-MB, MB-to-Spine) and verify failure-domain drain budgets under N-1 block loss.
- Ensure control-plane designs separate fabric-wide intent/routing computation from per-switch forwarding state so control-plane restarts do not flap data-plane forwarding tables.
- Validate that horizontal expansion can add modular blocks without recabling existing spine-to-aggregation trunks.
  - Arjun Singh et al., _Jupiter Rising: A Decade of Clos Topologies and Centralized Control in Google's Datacenter Network_, ACM SIGCOMM 2015: https://conferences.sigcomm.org/sigcomm/2015/pdf/papers/p183.pdf
  - Google Cloud Blog, _Speed, scale, and reliability: 25 years of data center networking_: https://cloud.google.com/blog/products/networking/speed-scale-reliability-25-years-of-data-center-networking
    Google's _Jupiter Rising_ (SIGCOMM '15) documents five generations of datacenter fabrics (culminating in Jupiter, first deployed in production in 2012 and scaling to 1.3 Pb/s of aggregate bisection bandwidth). Three themes unify the design:
