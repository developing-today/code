# `nix2container` (`v1.1.0`, Sep 2026) vs. `dockerTools`, `nix-snapshotter` & BuildKit `v0.35.2` — Reproducible Archive-Less Nix-to-OCI Builds for Talos `fleet`, `launchpad`, and Cloudflare R2

- **Catalog Lane**: `databases-authz-infra` (Research Library Lane 4)
- **Status**: Completed (`2026-12-31`)
- **Refresh Cadence**: Quarterly (next refresh: `2027-03-31`)
- **Tracking**: `Refs #20785`
- **Primary Targets**: `fleet` (Talos Linux + Kubernetes `1.38` container delivery), `launchpad` (reproducible CI/CD image builds), and Cloudflare R2 Nix binary cache integration

---

## 1. Executive Summary

Teams building Rust, Go, and Roc services with Nix face a recurring friction point when deploying to Kubernetes: either abandon Nix determinism at the container boundary by wrapping builds in `Dockerfile` / **BuildKit** (inheriting BuildKit's mutable layer cache and December 2026 9-CVE surface), or use `nixpkgs.dockerTools.buildLayeredImage` (which materializes massive tarballs inside `/nix/store` and re-streams unchanged layers). **`nlewo/nix2container`** (`v1.1.0`, September 23, 2026) and **`pdtpartners/nix-snapshotter`** represent the two leading Nix-native OCI delivery architectures in late 2026:

1. **`nix2container` (`v1.1.0`) eliminates `/nix/store` tarballs and redundant pushes**: Instead of writing `.tar.gz` archives into the Nix store, `nix2container` emits lightweight JSON layer manifests referencing store paths directly. A patched **`skopeo`** (`nix:` transport via the `nix2container` Go library) streams layers on the fly during `copyToRegistry` and **skips layers whose digests already exist in the remote OCI registry without even building their tarballs**—cutting single-file edit + push cycles on the upstream `uwsgi` benchmark from **`~7.5 s`** (`dockerTools.streamLayeredImage`) to **`~1.8 s`** ([nlewo/nix2container](https://github.com/nlewo/nix2container)).
2. **Sharp 2026 caveats to engineer around**: Open `nix2container` issues through November 2026 expose concrete traps—hardlinks are materialized across layers (bloating `pnpm`/`npm` node_modules trees **~4x**, `#245`), `Healthcheck` config fields are silently dropped (`#197`), un-deduplicated `layer.nestedLayers` can hit Linux `ARG_MAX` (`#205`), and macOS (`darwin`) requires a Linux remote builder (`#173`) ([nlewo/nix2container issues](https://github.com/nlewo/nix2container/issues)).
3. **`nix-snapshotter` vs. Talos Linux immutability**: `pdtpartners/nix-snapshotter` lets `containerd` pull individual `/nix/store` packages straight from a Nix binary cache (such as Cloudflare R2) with zero OCI registry or tarball duplication ([pdtpartners/nix-snapshotter](https://github.com/pdtpartners/nix-snapshotter)). However, because it requires a `/nix/store` and Nix substituter daemon on the host node (first-class on NixOS), it is **incompatible with Talos Linux's immutable, Nix-less rootfs**.
4. **Recommendation for `developing-today/code`**: Standardize on **`nix2container`** (producing minimal static-musl or `glibc`-isolated OCI images pushed to GHCR / OCI registry, backed by our existing Cloudflare R2 Nix binary cache) for all Talos `fleet` and `launchpad` workloads, keeping BuildKit strictly out of the trusted build path where Nix already builds the binary.

---

## 2. Architecture Comparison (Late 2026)

| Dimension                          | `nlewo/nix2container` (`v1.1.0`)                    | `nixpkgs.dockerTools` (`streamLayeredImage`)                     | `pdtpartners/nix-snapshotter`                           | `BuildKit` (`v0.35.2`)                       |
| :--------------------------------- | :-------------------------------------------------- | :--------------------------------------------------------------- | :------------------------------------------------------ | :------------------------------------------- |
| **Artifact in `/nix/store`**       | Tiny JSON manifest only (archive-less)              | Streaming script (no tarball on disk)                            | Native Nix store paths + OCI annotations                | N/A (external BuildKit daemon cache)         |
| **Skip Unchanged Layers on Push**  | **Yes** (`skopeo` checks registry before tarring)   | Partial (must stream full tar to pipe; Skopeo stdin push breaks) | **Yes** (package-granularity binary cache substitution) | Yes (content-addressed BuildKit layer cache) |
| **OCI Registry Compatibility**     | Standard OCI v1 (GHCR, GAR, Harbor, R2-backed)      | Standard OCI v1                                                  | Optional (CRI Image Service can bypass registry)        | Standard OCI v1                              |
| **Talos Linux (`containerd`) Fit** | **First-class** (zero node changes)                 | **First-class** (zero node changes)                              | **Blocked** (requires host `/nix/store` + Nix daemon)   | **First-class** (remote builder required)    |
| **Rootless / VM-Free Perms**       | Yes (`perms` `mode`/`orMode` regex rules)           | Limited (`fakeRootCommands` needs KVM/QEMU or proot)             | Yes (Nix store immutability)                            | Requires rootless BuildKit daemon            |
| **Shared Nix R2 Cache Reuse**      | **100%** (CI warms R2 Nix cache once for dev + OCI) | **100%**                                                         | **100%** (nodes pull directly from R2 cache)            | **0%** (separate Dockerfile/OCI cache)       |
| **Security Surface**               | No privileged build daemon; reproducible inputs     | No build daemon; reproducible inputs                             | Host Nix daemon on nodes                                | High (Dec 2026 9-CVE floor; remote daemon)   |

_Sources: [nlewo/nix2container](https://github.com/nlewo/nix2container), [pdtpartners/nix-snapshotter](https://github.com/pdtpartners/nix-snapshotter), [NixOS Discourse nix-snapshotter](https://discourse.nixos.org/t/nix-snapshotter-native-understanding-of-nix-packages-for-containerd/32696), [Debricked `nix2container` v1.1.0](https://debricked.com/select/package/pkg%3Agithub%2Fnlewo%2Fnix2container)._

---

## 3. Deep Dive: `nix2container` Mechanics & Key Primitives

`nix2container` consists of three pieces: (1) a Nix library that evaluates closure graphs into JSON manifests, (2) a `nix2container` CLI binary that computes deterministic layer hashes without retaining tarballs, and (3) a Go library integrated into a patched `skopeo` (`nix:` transport).

- **Explicit layer isolation (`buildLayer`)**: Separating stable dependencies (e.g., `glibc`, CA certs, runtime libs) into dedicated `buildLayer` derivations ensures that recompiling a 5 MB Rust or Roc binary only tars and uploads the tiny top application layer. Setting `reproducible = false` on a layer falls back to storing the tarball in `/nix/store` alongside its hash for non-reproducible inputs.
- **Popularity-based partitioning (`maxLayers`)**: Like `dockerTools.buildLayeredImage`, `maxLayers` groups Nix store paths by reference-graph popularity so shared dependencies settle into lower, infrequently changing layers.
- **Manifest-based base images (`pullImageFromManifest`)**: When layering onto an external base image, `pullImageFromManifest` pins layers via the registry's own `manifest.json` digests rather than forcing a full image download just to compute a Nix fixed-output NAR hash.
- **Rootless file permissions (`perms`)**: Applies `mode` and `orMode` regex rules over path subtrees during tar streaming without needing root privileges, `fakeRootCommands`, or a Linux VM.
- **Daemon sandbox auth**: When pulling private base images inside the Nix daemon sandbox, `/etc/nix/skopeo/auth.json` (readable by `nixbld`) is bind-mounted via `extra-sandbox-paths = /etc/skopeo/auth.json=/etc/nix/skopeo/auth.json`.

---

## 4. Benchmarks, Closure Size & Failure Modes

### 4.1 Speed & Image Footprint

- **Rebuild + Push Latency (upstream `uwsgi` benchmark)**: Modifying a single Python file and pushing to a registry took **`~1.8 s`** with `nix2container.buildImage` (`copyToRegistry`) versus **`~7.5 s`** with `dockerTools.streamLayeredImage` (note: upstream flags this as an order-of-magnitude benchmark; real CI savings scale linearly with total image size because unchanged layers are never tarred) ([nlewo/nix2container](https://github.com/nlewo/nix2container)).
- **The `glibc` Closure Tax**: Dynamically linked `nixpkgs` binaries pull ~`31–34 MiB` of `glibc` closure into every container ([NixOS Discourse](https://discourse.nixos.org/t/dockertools-image-sizes-are-absurd-how-to-improve/49225)). For Rust (`x86_64-unknown-linux-musl` / `aarch64-unknown-linux-musl`), Go (`CGO_ENABLED=0`), and statically linked Roc binaries, compiling static musl targets drops minimal distroless `nix2container` images to single-digit megabytes (just the binary + `cacert` + `tzdata`).

### 4.2 Verified 2026 Operational Pitfalls (`nlewo/nix2container/issues`)

- **Hardlink bloat (`#245`, Nov 2026)**: Because `nix2container` materializes hardlinks when streaming tar layers, `pnpm`/`npm` trees expand to **~4x** their expected size. Keep Node/pnpm bundles isolated or pre-bundled (e.g., esbuild/single-file output) before packing into OCI layers.
- **Silent `Healthcheck` drop (`#197`, Jun 2026)**: Docker `Healthcheck` config fields are silently ignored; on Kubernetes (`fleet`), rely on native `livenessProbe`/`readinessProbe`/`startupProbe` specs instead of image-embedded healthchecks.
- **`nestedLayers` `ARG_MAX` exhaustion (`#205`, Jul 2026)**: Deeply nested `buildLayer` trees are not deduplicated and can exceed kernel `ARG_MAX`; keep layer hierarchies flat (2–4 explicit layers + `maxLayers`).
- **Local Docker daemon limitation & `skopeo` patch lag (`#143`, `#159`)**: `skopeo` cannot skip already-loaded layers when copying to `docker-daemon:` (use `copyToPodman` or push to a local/remote OCI registry for true incremental speed), and upstream `skopeo` upgrades occasionally break `nix2container`'s `nix:` transport patch until updated.
- **macOS (`darwin`) cross-builds (`#173`)**: Running `buildImage` directly on macOS triggers `exec format error` if Linux derivations execute locally; always route through a Linux remote builder (`nix.linux-builder` or a homelab Nix builder).

---

## 5. Cross-Platform, Wasm & Android Implications

- **Multi-arch Linux (`amd64` + `arm64`)**: `nix2container` builds `x86_64` and `aarch64` Linux OCI images deterministically (combine via `skopeo` / `oras` / `regctl` into a multi-arch OCI Image Index for mixed Threadripper `x86_64` + ARM64 `fleet` nodes).
- **Wasm & OCI VolumeSource**: Minimal OCI images containing Wasm modules or static assets pair cleanly with Kubernetes `1.36+` **OCI `VolumeSource` (KEP-4639)**—allowing Talos pods to mount versioned, Nix-built static assets or Wasm plugins directly from a registry without bundling them into the app container.
- **Android**: Not applicable on-device, though `nix2container` can package reproducible Linux Android-SDK/NDK CI build containers pinned to exact Nix flake revisions without Dockerfile drift.

---

## 6. Concrete Relevance & Recommendations for `developing-today/code`

1. **Adopt `nix2container` for `fleet` and `launchpad` service images**:
   - Build static `musl` Rust/Go/Roc binaries via Nix flakes (cached in Cloudflare R2), wrap them in flat 2–3 layer `nix2container.buildImage` derivations (Layer 1: `cacert` + `tzdata`; Layer 2: optional shared runtime libs; Layer 3: app binary), and push via `copyToRegistry` straight from CI to GHCR.
   - Run every image non-root (`User = "65532:65532"`, `readOnlyRootFilesystem: true`) to align with Talos `v1.15.0` (`runc 1.6.1`) and Kubernetes Pod User Namespaces (KEP-127).
2. **Keep `nix-snapshotter` off Talos `fleet` nodes**: Only consider `nix-snapshotter` if a dedicated NixOS CI/homelab worker pool is ever stood up specifically to mount `/nix/store` closures directly from the Cloudflare R2 binary cache.
3. **Avoid packing raw `pnpm`/`npm` `node_modules` via `nix2container`**: Until `#245` is resolved, bundle web/JS assets into compact dist artifacts before creating the OCI layer.
4. **Retire BuildKit where Nix already builds the artifact**: Eliminates double-caching (R2 Nix cache + BuildKit layer cache) and removes BuildKit's Dec 2026 CVE exposure from the release pipeline.

---

## 7. Related Catalog Articles

- [BuildKit v0.35.0–v0.35.2 (Dec 2026 9-CVE Floor vs. Nix+R2 Cache)](./buildkit-0350-to-0352-dec-2026-nine-cve-floor-git-tag-cache-poisoning-state-dir-escape-remote-builders-and-vs-nix-r2-cache-for-fleet-and-launchpad-2026.md)
- [Low-Level OCI Runtimes (`runc` 1.6.1, `crun` 1.32 & `youki` 0.8.0) — Dec 2026 Security Floor & Talos 1.15 Hardening](./oci-runtimes-runc-161-crun-132-and-youki-080-dec-2026-tmpcopyup-criu-symlink-cves-libpathrs-and-talos-115-kubernetes-hardening-2026.md)
- [containerd 2.3 LTS & 2.4 (Dec 2026 CVE Floor & Talos Hardening)](./containerd-23-lts-and-24-dec-2026-cve-2026-156993-156994-154489-floor-17-20-eol-cliff-proc-interrupts-masking-and-talos-fleet-hardening-2026.md)
- [Cloudflare R2 (2025–2027 Pricing Shift, 100 Gbps Bandwidth & Nix Cache Economics)](./cloudflare-r2-2025-2026-2027-pricing-shift-100gbps-bandwidth-local-uploads-data-catalog-billing-and-nix-cache-economics-for-fleet-and-atlas-2026.md)
- [SeaweedFS 4.59 vs. Garage 2.6, Ceph RGW & Cloudflare R2 for Nix Cache & Atlas Storage](./seaweedfs-459-vs-garage-26-ceph-rgw-and-cloudflare-r2-for-nix-cache-and-atlas-storage-2026.md)
- [Kubernetes 1.36 Security GA Primitives (Pod User Namespaces & OCI VolumeSource)](./kubernetes-136-security-ga-primitives-pod-user-namespaces-kep127-oci-volumesource-kep4639-kubelet-authz-kep2862-and-cve-2026-126533-1368-floor-on-talos-113-to-114-for-fleet-and-launchpad-2026.md)

---

## 8. Primary Citations

1. `nlewo` — [`nlewo/nix2container` Repository & Documentation (`buildImage`, `buildLayer`, `pullImageFromManifest`, `uwsgi` benchmark)](https://github.com/nlewo/nix2container)
2. `nlewo` — [`nlewo/nix2container` Issue Tracker (`#245` hardlink bloat, `#205` `nestedLayers`, `#197` `Healthcheck`, `#173` Darwin, `#143` Skopeo patch)](https://github.com/nlewo/nix2container/issues)
3. OpenText Fortify SCA / Debricked — [`github.com/nlewo/nix2container` `v1.1.0` (Sep 23, 2026) Package Overview](https://debricked.com/select/package/pkg%3Agithub%2Fnlewo%2Fnix2container)
4. PDT Partners — [`pdtpartners/nix-snapshotter` (`containerd` native Nix package snapshotter & CRI Image Service)](https://github.com/pdtpartners/nix-snapshotter)
5. NixOS Discourse — [`nix-snapshotter`: Native understanding of Nix packages for `containerd` (2023–2025)](https://discourse.nixos.org/t/nix-snapshotter-native-understanding-of-nix-packages-for-containerd/32696)
6. NixOS Discourse — [`dockerTools` image sizes & `glibc` 31–34 MiB closure floor](https://discourse.nixos.org/t/dockertools-image-sizes-are-absurd-how-to-improve/49225)
