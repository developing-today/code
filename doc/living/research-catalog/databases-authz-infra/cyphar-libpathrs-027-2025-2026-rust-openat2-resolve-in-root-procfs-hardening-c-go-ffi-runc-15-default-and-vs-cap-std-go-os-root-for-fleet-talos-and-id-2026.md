# `cyphar/libpathrs` (`v0.2.7`, 2025–2026) — Rust `openat2(RESOLVE_IN_ROOT)` & `ProcfsHandle` Path-Safety Library, C/Go FFI, `runc 1.5+` Default Integration, and vs. `cap-std` & Go `os.Root` for Fleet, Talos, and `id`

- **Catalog Lane**: `databases-authz-infra` (Research Library Lane 4)
- **Status**: Completed (`2026-12-31`)
- **Refresh Cadence**: Semi-annual (next refresh: `2027-06-30`)
- **Tracking**: `Refs #20785`
- **Primary Targets**: `Fleet` & Talos Linux Kubernetes nodes (container runtime escape resistance in `runc 1.5+` / `containerd`), `Launchpad` (untrusted workspace/archive extraction & rootfs confinement), `id` (safe Linux path resolution vs. cross-platform `cap-std`), Nix packaging (`LIBPATHRS_CAPI_BUILDMODE`, `v0.2.6` tag re-point hygiene)

---

## 1. Executive Summary

Path traversal and symlink/mount-race vulnerabilities (`TOCTOU`) remain the single most recurring root cause of Linux container breakouts. In **November 2025**, three high-severity `runc` disclosures—**`CVE-2025-31133`** (`CVSS 7.8`, `GHSA-9493-h29p-rfm2`, maskedPath `/dev/null` bind-mount source race), **`CVE-2025-52565`**, and **`CVE-2025-52881`** (redirecting `runc`'s `/proc` writes)—demonstrated again that lexical userspace path scrubbing (`filepath-securejoin` / `WithProcfd`) cannot defend against concurrent mount and symlink manipulation inside container rootfses ([Feedly CVE-2025-31133](https://feedly.com/cve/CVE-2025-31133); [Linux Plumbers Conference, Dec 11, 2025](https://lpc.events/event/19/contributions/2065/)).

**`cyphar/libpathrs`** (Rust crate `pathrs`, **MPL-2.0**, authored by `runc` maintainer Aleksa Sarai; latest release **`v0.2.7`** on **November 29, 2026**) solves this at the kernel boundary by wrapping Linux's **`openat2(2)`** (`RESOLVE_IN_ROOT` / `RESOLVE_BENEATH` / `RESOLVE_NO_XDEV` / `RESOLVE_NO_MAGICLINKS`) and the fd-based mount API (`fsopen(2)` / `open_tree(2)` / `subset=pid`) behind a **C-friendly FFI** (`libpathrs.so` / `libpathrs.a`), **Go bindings (`go-pathrs`)**, and a safe Rust API ([`cyphar/libpathrs` Releases](https://github.com/cyphar/libpathrs/releases); [`pathrs` on crates.io](https://crates.io/crates/pathrs/0.2.4)).

On **June 19, 2026**, **`runc v1.5.0`** flipped the `libpathrs` build tag **on by default** (requiring `libpathrs >= 0.2.5`) and removed its legacy `CleanPath`, `StripRoot`, and `WithProcfd` Go helpers—marking a watershed shift from pure-Go path joining to a shared Rust path-safety engine across Linux container infrastructure ([`runc v1.5.0` tag](https://chromium.googlesource.com/external/github.com/opencontainers/runc/+/refs/tags/v1.5.0); [`runc/CHANGELOG.md`](https://github.com/opencontainers/runc/blob/main/CHANGELOG.md)).

---

## 2. Architecture: Kernel-Feature Ladder & `ProcfsHandle`

`libpathrs` exposes two core primitives: **`Root`** (resolving and operating on paths strictly confined inside an untrusted directory tree via `O_PATH` handles that are later safely "upgraded") and **`ProcfsHandle`** (hardened access to `/proc` for magic-links like `/proc/self/fd/$n`, process inspection, and LSM attribute writes such as `/proc/self/attr/apparmor/exec`) ([`docs.rs/pathrs` `ProcfsHandle`](https://docs.rs/pathrs/latest/pathrs/procfs/type.ProcfsHandle.html)).

| Kernel Floor      | Kernel Primitive Used by `libpathrs`                                             | Security Guarantee                                                                                                   | Fallback / Caveat                                                                                                       |
| :---------------- | :------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------- |
| **Linux `5.8+`**  | `fsopen("proc")` with **`subset=pid`**                                           | Private `/proc` instance containing **zero global `/proc` files** (eliminates `/proc/sys` write-redirection attacks) | Requires `CAP_SYS_ADMIN`; falls back to full private `/proc` or host `/proc`                                            |
| **Linux `5.6+`**  | **`openat2(2)`** (`RESOLVE_IN_ROOT`, `RESOLVE_NO_XDEV`, `RESOLVE_NO_MAGICLINKS`) | Atomic, in-kernel confined path traversal immune to symlink/mountpoint races                                         | Falls back to hardened userspace `O_PATH` component-by-component resolver                                               |
| **Linux `5.2+`**  | **`fsopen(2)`** & **`open_tree(2)`**                                             | Creates a private, overmount-stripped `/proc` handle immune to attacker mount manipulation                           | **Explicitly disabled on reported pre-5.2 kernels** (blocks buggy RHEL 8 backports with severe performance regressions) |
| **Linux `3.17+`** | `PATHRS_PROC_THREAD_SELF` (`/proc/self/task/$tid`)                               | Thread-scoped procfs lookup                                                                                          | Falls back to `/proc/self`                                                                                              |

_Sources: [`pathrs` on crates.io](https://crates.io/crates/pathrs/0.2.4), [`cyphar/libpathrs` Releases](https://github.com/cyphar/libpathrs/releases), [LWN: The difficulty of safe path traversal (Jan 6, 2026)](https://lwn.net/Articles/1050887/)._

### `ProcfsHandle::open` vs. `ProcfsHandle::open_follow`

- **`ProcfsHandle::open`**: Permits normal symlinks _only_ while confining them inside the `ProcfsHandle` mount; rejects `O_CREAT`, `O_EXCL`, `O_TMPFILE`, and any intermediate magic-link (`/proc/self/root/etc/passwd`).
- **`ProcfsHandle::open_follow`**: Reserved strictly for opening trailing magic-links (`/proc/self/fd/$n`, `/proc/self/exe`) after verifying the symlink has no overmounts (race-free when the `ProcfsHandle` is created by a privileged process) ([`docs.rs/pathrs`](https://docs.rs/pathrs/latest/pathrs/procfs/type.ProcfsHandle.html)).

---

## 3. Comparison: `libpathrs` vs. `cap-std`, Go `os.Root`, and `filepath-securejoin`

| Dimension                                    | `cyphar/libpathrs` (`v0.2.7`)                                                                                                     | Rust `cap-std`                                                           | Go `os.Root` (`Go 1.24+`)                       | `filepath-securejoin`                          |
| :------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------- | :---------------------------------------------- | :--------------------------------------------- |
| **Primary Domain**                           | Linux container runtimes, OCI engines, privileged `/proc` & rootfs manipulation                                                   | Cross-platform capability-based sandboxing (WASI, Linux, macOS, Windows) | General-purpose Go stdlib directory confinement | Legacy Go lexical + `lstat` symlink resolution |
| **Linux `openat2` Support**                  | First-class (`RESOLVE_IN_ROOT` + `O_PATH` fallback + `NO_XDEV`/`NO_MAGICLINKS`)                                                   | Uses `openat2(RESOLVE_BENEATH)` on Linux + fallback                      | Uses `openat2(RESOLVE_BENEATH)` on Linux        | None (inherently vulnerable to TOCTOU races)   |
| **Hardened `/proc` (`fsopen`/`subset=pid`)** | **Yes** (`ProcfsHandle`, magic-link controls, overmount detection)                                                                | No                                                                       | No                                              | No                                             |
| **Multi-Language ABI**                       | **C ABI** (`libpathrs.so`/`.a`) + **Go (`go-pathrs`)** + Rust crate                                                               | Rust-only                                                                | Go-only                                         | Go-only                                        |
| **License**                                  | **MPL-2.0** (file-level copyleft; compatible with Apache-2.0/MIT apps, requires source disclosure for modified `libpathrs` files) | Apache-2.0 / MIT                                                         | BSD-3-Clause                                    | BSD-3-Clause                                   |

---

## 4. Production Failure Modes & 2026 Hardening Fixes (`v0.2.5`–`v0.2.7`)

Deploying `libpathrs` inside `runc 1.5+` surfaced five real-world edge cases across **January–November 2026** that any Fleet/Talos or Nix integrator must account for ([`cyphar/libpathrs` Releases](https://github.com/cyphar/libpathrs/releases)):

1. **Stale Cached `ProcfsHandle` After Close-All-FDs (`#413`, `runc#5438`)**: Before `exec`ing untrusted container code, `runc` closes all open file descriptors to prevent FD leaks. That invalidated `libpathrs`'s internal cached `ProcfsHandle`, crashing `runc` if an error path later accessed `/proc`. Fixed by detecting invalidation, locking out the poisoned cache entry, and rebuilding fresh handles on demand.
2. **Read-Only Overmounted `/proc/sys` Panic**: Inside nested or hardened containers where `/proc/sys` is overmounted read-only, `libpathrs`'s `O_PATH` resolver previously panicked when probing `/proc/sys/fs/protected_symlinks`. It now conservatively assumes `fs.protected_symlinks=1` (while still rejecting `/proc/sys` writes via `ProcfsHandle` by design).
3. **Custom Kernel Version String Panics (`v0.2.7`, Nov 29, 2026, `#471`/`#473`)**: Kernel `uname -r` strings containing non-numeric suffixes after a dot (e.g., `5.8.0.custom`) previously panicked last-resort kernel version parsing. **`v0.2.7`** parses suffixes permissively and degrades gracefully to ancient-kernel assumptions instead of panicking.
4. **Static Library (`libpathrs.a`) Symbol-Versioning Linker Trap**: Because Rust lacks `#[cfg(crate_type)]`, earlier builds emitted ELF versioned symbols (`@@LIBPATHRS_X.Y`) into static archives (`libpathrs.a`), breaking static linking of `runc`. Builders not using `make release` must set **`LIBPATHRS_CAPI_BUILDMODE`** and compile `libpathrs.a` and `libpathrs.so` in **separate `cargo` invocations**.
5. **Re-Pointed `v0.2.6` Git Tag (`#434`, Oct 12, 2026)**: The initial `v0.2.6` tag accidentally pointed to `76b53e0` before being corrected to `941f548`. Pin Nix `fetchFromGitHub` derivations to **`v0.2.7`** (`4d604da`, GPG-signed) rather than `v0.2.6`.

---

## 5. Cross-Platform, Wasm & Android Implications

- **Linux-Only by Design**: `libpathrs` is strictly a **Linux** library (`openat2`, `O_PATH`, `/proc`, `fsopen`). It does **not** target macOS, Windows, or Wasm—for cross-platform sandboxed file I/O in `id` or `Launchpad` desktop/Wasm builds, use **`cap-std`** (or Go `os.Root` in Go services).
- **Android**: While Android runs a Linux kernel (5.10+/6.1+ on modern devices, supporting `openat2`), unprivileged Android app UIDs lack `CAP_SYS_ADMIN` for `fsopen("proc")`/`open_tree` and SELinux heavily restricts `/proc` access; `libpathrs` is relevant for **root/privileged Linux infrastructure** (Talos, container runtimes, Nix build sandboxes), not consumer Android APKs.

---

## 6. Concrete Relevance to Our Projects (`Fleet`, Talos Linux, `Launchpad`, Nix)

1. **Talos Linux & `Fleet` Runtime Floor (`runc >= 1.5.0` + `libpathrs >= 0.2.7`)**: Verify that Talos Linux / `containerd` nodes ship `runc` built with the default `libpathrs` tag pinned to **`v0.2.7+`** (avoiding both the Nov 2025 `CVE-2025-31133`/`52565`/`52881` class and pre-`v0.2.7` custom-kernel-string panics on custom Talos kernels).
2. **`Launchpad` Untrusted Archive & Rootfs Extraction**: Any Linux build worker or container-prep service in `Launchpad` that unpacks user-supplied tarballs or manipulates container rootfses should use the Rust `pathrs` crate (`Root` + `RESOLVE_IN_ROOT`) rather than `std::path::Path::join` or lexical canonicalization.
3. **Nix Packaging Guardrail**: When building `libpathrs` or static `runc` in Nix (`flake.nix`), explicitly set `LIBPATHRS_CAPI_BUILDMODE` and separate `.a` vs. `.so` outputs to avoid `@@LIBPATHRS_X.Y` linker failures, and audit **MPL-2.0** file-level attribution requirements if statically linking `libpathrs.a` into distributed binaries.

---

## 7. Verification Status & Epistemic Boundaries

- **Verified Facts**: `cyphar/libpathrs v0.2.7` (`4d604da`, Nov 29, 2026), `v0.2.6` tag re-point (`76b53e0` → `941f548`, Oct 12, 2026), MPL-2.0 license, `runc v1.5.0` (Jun 19, 2026) enabling `libpathrs` by default with `>= 0.2.5` floor and removing `CleanPath`/`StripRoot`/`WithProcfd`, `CVE-2025-31133` (`CVSS 7.8`, `GHSA-9493-h29p-rfm2`), `CVE-2025-52565`, `CVE-2025-52881`, `ProcfsHandle` kernel ladder (`3.17`/`5.2`/`5.6`/`5.8`), RHEL 8 pre-5.2 `fsopen` block, and `LIBPATHRS_CAPI_BUILDMODE` staticlib caveat are all verified directly from primary GitHub releases, `runc` changelogs, `crates.io`, and `docs.rs`.
- **Open Gaps / Future Refresh**: Track `crun` and `youki` adoption of `libpathrs` vs. native `openat2` wrappers, and monitor whether `libpathrs` reaches `1.0` with stable C ABI guarantees in 2027.

---

## 8. Cross-References & Primary Citations

### Related Research Library Articles

- [`containerd` 2.3 LTS & 2.4 (Dec 2026): CVE Floor, `1.7`/`2.0` EOL Cliff & `/proc/interrupts` Masking on Talos](./containerd-23-lts-and-24-dec-2026-cve-2026-156993-156994-154489-floor-17-20-eol-cliff-proc-interrupts-masking-and-talos-fleet-hardening-2026.md)
- [DirtyWrap (`CVE-2026-145930`) Linux kTLS Container Escape & Talos 1.15.0 GA Hardening](./dirtywrap-cve-2026-145930-linux-ktls-container-escape-and-talos-115-0-ga-hardening-2026.md)
- [Kubernetes 1.36 Security GA Primitives (Pod User Namespaces, OCI VolumeSource, Kubelet AuthZ) on Talos](./kubernetes-136-security-ga-primitives-pod-user-namespaces-kep127-oci-volumesource-kep4639-kubelet-authz-kep2862-and-cve-2026-126533-1368-floor-on-talos-113-to-114-for-fleet-and-launchpad-2026.md)
- [Firecracker `v1.14`–`v1.17` & Cloud Hypervisor `v51`–`v55` (2025–2026) vs. gVisor & Kata](./firecracker-v114-to-v117-and-cloud-hypervisor-v51-to-v55-2025-2026-rust-vmm-vfio-sev-snp-uffd-snapshots-uaf-cves-and-vs-gvisor-kata-for-fleet-talos-and-homelab-2026.md)
- [BuildKit `0.35.0`–`0.35.2` (Dec 2026): Nine-CVE Floor, State-Dir Escape & vs. Nix R2 Cache](./buildkit-0350-to-0352-dec-2026-nine-cve-floor-git-tag-cache-poisoning-state-dir-escape-remote-builders-and-vs-nix-r2-cache-for-fleet-and-launchpad-2026.md)
- [Kubernetes 1.38 ("The Lotus of the Heart", Dec 2026): Pod-Level Resources, DRA & Dynamic Containers on Talos](./kubernetes-138-the-lotus-of-the-heart-dec-2026-pod-level-resources-dra-partitionable-devices-was-beta-dynamic-containers-and-30-removed-gates-for-talos-and-fleet-2026.md)

### Primary External Sources

- [`cyphar/libpathrs` Releases (`v0.2.5`–`v0.2.7`, Jan–Nov 2026)](https://github.com/cyphar/libpathrs/releases)
- [`cyphar/libpathrs/CHANGELOG.md` (Nov 29, 2026)](https://github.com/cyphar/libpathrs/blob/main/CHANGELOG.md)
- [`pathrs` on crates.io (Kernel feature ladder & MPL-2.0 license)](https://crates.io/crates/pathrs/0.2.4)
- [`pathrs::procfs::ProcfsHandle` API Documentation (docs.rs)](https://docs.rs/pathrs/latest/pathrs/procfs/type.ProcfsHandle.html)
- [`opencontainers/runc v1.5.0` Release Tag (`libpathrs` default build tag, Jun 19, 2026)](https://chromium.googlesource.com/external/github.com/opencontainers/runc/+/refs/tags/v1.5.0)
- [`opencontainers/runc/CHANGELOG.md` (`libpathrs >= 0.2.5` floor & legacy API removal)](https://github.com/opencontainers/runc/blob/main/CHANGELOG.md)
- [LWN.net: The difficulty of safe path traversal (Jan 6, 2026)](https://lwn.net/Articles/1050887/)
- [Linux Plumbers Conference 2025: Path Safety in the Trenches (`CVE-2025-31133`, `CVE-2025-52565`, `CVE-2025-52881`)](https://lpc.events/event/19/contributions/2065/)
- [CVE-2025-31133 (`GHSA-9493-h29p-rfm2`) Advisory Summary](https://feedly.com/cve/CVE-2025-31133)
