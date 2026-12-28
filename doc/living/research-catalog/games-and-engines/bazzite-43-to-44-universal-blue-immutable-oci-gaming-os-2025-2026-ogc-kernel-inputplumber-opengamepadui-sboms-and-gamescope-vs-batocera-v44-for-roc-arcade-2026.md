# Bazzite `43`–`44` (Universal Blue Immutable OCI Gaming OS, 2025–2026): OGC Kernel, InputPlumber, OpenGamepadUI, SBOM Attestation & Gamescope vs. Batocera v44 for ROC Arcade

- **Category**: Games & Engines — Immutable Gaming, Handheld & Arcade Cabinet Appliance OSes
- **Catalog Track**: Research Library Lane 1 — Games & Engines (`Refs #20785`, `Refs #28437`)
- **Last Verified**: 2026-12-27
- **Primary Subjects**: Bazzite `43`–`44` (`44.20261006.1`, Universal Blue / Fedora Atomic OCI images), `bazzite-deck` (Handheld/HTPC) & `bazzite-dx` (Developer Experience), OGC Kernel (`6.19`–`7.1`), InputPlumber, OpenGamepadUI, SteamOS-Manager & PowerStation
- **Comparison Baselines**: Batocera Linux `v43`–`v44`, SteamOS `3.9`, Valve Gamescope `3.16`–`3.17.1`, InputPlumber `0.78`–`0.83`, ROC Arcade (`#28437`)

## Executive Summary

By late 2026, **Bazzite**—Universal Blue's Fedora Atomic-based immutable OCI gaming OS—grew to nearly **100,000 active users** (roughly two-thirds running on handhelds or HTPCs via `bazzite-deck`) and matured into the strongest open-source, OCI-delivered reference architecture for modern PC arcade cabinets and handhelds ([Bazzite Wikipedia](<https://en.wikipedia.org/wiki/Bazzite_(operating_system)>); [Fedora Discussion F44 i686](https://discussion.fedoraproject.org/t/f44-change-proposal-drop-i686-support-system-wide/156324?page=16)).

Across the **Bazzite `43` (Oct 2025) -> Bazzite `44` (Apr–Oct 2026)** cycle, the project executed four major architectural shifts:

1. **Handheld/Cabinet Stack Consolidation (HHD -> InputPlumber + OpenGamepadUI + SteamOS-Manager)**: Replaced Handheld Daemon (HHD) with **InputPlumber**, **OpenGamepadUI** (Godot-based overlay for settings outside Steam UI), **SteamOS-Manager**, and **PowerStation** (native TDP control directly inside Steam UI), aligning `bazzite-deck` with upstream Valve/Open Gaming Collective (OGC) kernels (`6.19.10-ogc` -> `7.1.5-ogc5.1.fc44`) and Mesa `26.0.4+` ([Universal Blue April 2026 Update](https://universal-blue.discourse.group/t/bazzite-april-2026-update/11907); [r/Bazzite Sep 2026](https://www.reddit.com/r/Bazzite/comments/1wsxl5z/just_installed_bazzite/); [Bazzite Issue #5525](https://github.com/ublue-os/bazzite/issues/5525)).
2. **Supply-Chain Hardening & Image Diet**: Added **SBOMs** (generating accurate release changelogs), **Build Attestation**, **OpenSSF security scanning**, and **signed ISOs**; trimmed ~1 GB from base images by moving QEMU and ROCm into **`bazzite-dx`** and moving **Sunshine** out of base images into a `ujust`/Homebrew install, paired with a new OCI rechunker (and Red Hat Chunkah + ZSTD compression) ([Universal Blue April 2026 Update](https://universal-blue.discourse.group/t/bazzite-april-2026-update/11907)).
3. **Appliance-Grade Resilience & Security**: Enforces **SELinux**, supports **LUKS + Secure Boot + TPM unlock**, maintains a **90-day OCI rollback backlog** (`brh rollback` / `brh rebase`), and automatically rolls back to the prior image after **3 failed boots** on handhelds ([Fedora Discussion](https://discussion.fedoraproject.org/t/f44-change-proposal-drop-i686-support-system-wide/156324?page=16)).
4. **Real-World Failure Modes Documented in `44`**: Exposed the fragility of self-updating overlays on immutable roots (e.g., `bazzite-deck` `testing-44` Gamescope crash loop `#5066` on ROG Ally X / Strix Halo when `opengamepad-ui.x86_64` chdir'd back to `/usr/share/opengamepadui`) and highlighted the hard dependency on native 32-bit `i686` Steam because **Flatpak Steam cannot drive host Gamescope Gaming Mode** ([Bazzite Issue #5066](https://github.com/ublue-os/bazzite/issues/5066); [Fedora Discussion](https://discussion.fedoraproject.org/t/f44-change-proposal-drop-i686-support-system-wide/156324?page=16)).

For **ROC Arcade (`#28437`)**, Bazzite `44` validates **OCI-image atomic appliances with 3-boot auto-rollback, SBOM-driven changelogs, and InputPlumber/Gamescope**—while warning us to keep ROC Arcade's host launcher 64-bit native, free of in-place self-updaters that clash with read-only roots, and decoupled from Steam's 32-bit Gaming Mode dependency.

## 1. Edition Topology & `41` -> `44` Release Timeline

| Edition / Milestone                   | Date / Version                     | Key Scope & Architectural Changes                                                                                                                                                                                                                                    |
| ------------------------------------- | ---------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Version Re-Alignment**              | Apr 2025 (`41`) -> Oct 2025 (`43`) | Shifted from `3.7.0` to Fedora Atomic-aligned numbering (`41`, `43`, `44`) ([Bazzite Wikipedia](<https://en.wikipedia.org/wiki/Bazzite_(operating_system)>)).                                                                                                        |
| **Bazzite Desktop**                   | `44.20260820` / `44.20261006.1`    | GNOME or KDE Plasma on Fedora Atomic (`ostree`/OCI), OGC kernel (`7.1.5-ogc5.1.fc44`), enforcing SELinux, ZRAM swap, `bazzite-nvidia-open` variant ([Issue #5525](https://github.com/ublue-os/bazzite/issues/5525)).                                                 |
| **Bazzite-Deck (Handheld / HTPC)**    | `44` (Apr–Oct 2026)                | Boots into Gamescope + Steam Gaming Mode; migrated from HHD to **InputPlumber + OpenGamepadUI + SteamOS-Manager + PowerStation**; 3-failed-boot auto-rollback ([Universal Blue Apr 2026](https://universal-blue.discourse.group/t/bazzite-april-2026-update/11907)). |
| **Bazzite-DX (Developer eXperience)** | `44` (Apr 2026+)                   | Rebaseable developer image carrying Docker, VS Code, QEMU, and ROCm (removed from base Desktop/Deck images to save ~1 GB) ([Universal Blue Apr 2026](https://universal-blue.discourse.group/t/bazzite-april-2026-update/11907)).                                     |

## 2. Architecture, Security & Update Model

1. **Immutable OCI Image Delivery (`ostree` / `bootc` Lineage)**:
   - Images are built as OCI containers (`ghcr.io/ublue-os/bazzite*`), signed, attested, and scanned via OpenSSF with **SBOMs** powering per-release changelogs.
   - **Update Policy Shift (Apr 2026)**: Maintainers intentionally removed the toggle to disable automatic updates, steering users who want frozen builds toward **explicit image pinning** (keeping a known-good deployment pinned while the secondary slot updates in the background) ([r/Bazzite Apr 2026](https://www.reddit.com/r/Bazzite/comments/1sfjzyc/bazzite_april_2026_update/)).
2. **Gamescope & The `i686` / Flatpak Boundary**:
   - Gamescope operates in three modes: nested, embedded, and standalone DRM/KMS microcompositor (Gaming Mode).
   - **Critical Constraint**: Flatpak Steam cannot spawn a host Gamescope DRM/KMS session, so `bazzite-deck` relies on native host-installed Steam (which still requires 32-bit `i686` userspace libraries on x86-64 Linux)—a central concern in Fedora 44's `i686` deprecation debate ([Fedora Discussion](https://discussion.fedoraproject.org/t/f44-change-proposal-drop-i686-support-system-wide/156324?page=16)).
3. **Failure Modes on Immutable Gaming Appliances**:
   - **Self-Updating Overlays (`#5066`)**: When `opengamepadui` tried to self-update into `$HOME` and re-exec under Gamescope, the Godot binary chdir'd back to read-only `/usr/share/opengamepadui`, causing a bootloop (flashing LCD backlight, no Steam session) on ROG Ally X / Strix Halo in `testing-44.20260610`–`20260624` ([Bazzite Issue #5066](https://github.com/ublue-os/bazzite/issues/5066)).
   - **Streaming Unbundling**: Removing Sunshine from the base image into `ujust` + Homebrew keeps the base OCI lean, but users relying on Moonlight/Sunshine game streaming must explicitly re-run `ujust` after upgrading.

## 3. Comparative Matrix: Bazzite `44` vs. Batocera `v44` & SteamOS `3.9` for Arcade Cabinets

| Dimension                         | Bazzite `44` (`bazzite-deck`)                                                                   | Batocera Linux `v43`–`v44`                                                           | SteamOS `3.9`                                                |
| --------------------------------- | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ | ------------------------------------------------------------ |
| **Base & Delivery**               | Fedora Atomic immutable OCI images (`ghcr.io/ublue-os`), SBOMs & signed ISOs                    | Custom Buildroot minimal Linux squashfs image                                        | Arch-based immutable A/B rootfs (Valve)                      |
| **Rollback & Security**           | **90-day OCI rollback + 3-failed-boot auto-rollback**, enforcing SELinux, LUKS/TPM/Secure Boot  | Single squashfs upgrade/downgrade; minimal security hardening (open root by default) | A/B rootfs rollback; minimal general-purpose security        |
| **Compositor & Input**            | Gamescope + **InputPlumber** + OpenGamepadUI + SteamOS-Manager                                  | Wayland (`labwc`) + EmulationStation + first-class lightgun/arcade stick defaults    | Gamescope + Steam Input / InputPlumber                       |
| **Hardware Breadth**              | Broadest PC/handheld/HTPC/NVIDIA/AMD support (`bazzite-nvidia-open`, ASUS/Legion/Ally/Deck)     | Broadest retro SBC/x86/lightgun/CRT cabinet support                                  | Officially scoped to Steam Deck & licensed partner handhelds |
| **Fit for ROC Arcade (`#28437`)** | **Best modern x86-64 OCI cabinet/handheld reference** (atomic rollbacks + SBOMs + InputPlumber) | Best turnkey retro-emulation & lightgun cabinet appliance                            | Narrowest hardware matrix; proprietary Steam-centric shell   |

Cross-references in this catalog:

- Cabinet OS & Compositor: [Batocera Linux v43–v44 Wayland/labwc & Lightguns](./batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026.md) and [Valve Gamescope 3.16–3.17.1 DRM/KMS & Failure Modes](./valve-gamescope-316-to-3171-2025-2026-drm-kms-direct-scanout-async-vulkan-compute-vrr-hdr-luts-and-cabinet-appliance-failure-modes-for-roc-arcade-2026.md).
- Input, Streaming & Physical Media: [InputPlumber 0.78–0.83 Rust Gamepad Remapping & SteamOS 3.9](./inputplumber-078-to-083-rust-linux-gamepad-remapping-daemon-evdev-hidraw-uhid-steamos-39-and-cabinet-input-routing-for-roc-arcade-2026.md), [Sunshine, Apollo, Wolf & Moonlight Game Streaming](./sunshine-apollo-wolf-and-moonlight-2025-2026-low-latency-game-streaming-virtual-displays-cert-auth-cves-and-mit-gplv3-boundary-for-roc-arcade-2026.md), [Zaparoo Core v2.2.5 Stateful NFC Tokens](./zaparoo-core-v225-stateful-nfc-tokens-zapscript-and-handhelds-2026.md), and [SuperStation One & MiSTer Pi FPGA Arcade](./superstation-one-and-mister-pi-2026-cyclone-v-fpga-hardware-cost-curve-and-dual-output-arcade-2026.md).

## 4. Concrete Takeaways for ROC Arcade (`#28437`)

1. **Adopt Bazzite's Appliance Resilience Contract**:
   - Any dedicated ROC Arcade cabinet image (whether NixOS-based or OCI/`bootc`-based) should mirror Bazzite's **3-failed-boot automatic rollback**, **explicit image pinning**, and **SBOM-generated changelogs** so unattended cabinet updates never brick a machine.
2. **Never Embed Self-Updaters Inside Immutable Roots (`#5066` Lesson)**:
   - Keep the ROC Arcade shell and cartridge runtime strictly 64-bit native and updated exclusively via atomic OS/Nix/OCI generations (or verified content-addressed cartridge caches in `$XDG_DATA_HOME`), never via self-mutating launchers that assume writable install paths or chdir into `/usr/share`.
3. **Target Gamescope + InputPlumber Directly (Zero 32-bit `i686` Dependency)**:
   - Because ROC Arcade cartridges run on a clean 64-bit host (Rust/Zig/SDL3/wgpu) without requiring 32-bit Steam, ROC Arcade can run cleanly inside a minimal standalone Gamescope + InputPlumber session—avoiding both the Flatpak-Steam limitation and Fedora/Linux `i686` deprecation risk.

## Sources

- [Universal Blue Discourse — Bazzite April 2026 Update (OGC Kernel, SBOMs, InputPlumber, OpenGamepadUI, DX Split)](https://universal-blue.discourse.group/t/bazzite-april-2026-update/11907)
- [Bazzite (operating system) — Wikipedia (Editions, `44.20261006.1`, ~100K Active Users)](<https://en.wikipedia.org/wiki/Bazzite_(operating_system)>)
- [Fedora Discussion — F44 Drop `i686` Proposal (Gamescope, Flatpak Steam, 3-Boot Auto-Rollback, LUKS/TPM/SELinux)](https://discussion.fedoraproject.org/t/f44-change-proposal-drop-i686-support-system-wide/156324?page=16)
- [GitHub `ublue-os/bazzite#5525` — Stable `F44.20260820` System Diagnostics (`7.1.5-ogc5.1.fc44`, Enforcing SELinux)](https://github.com/ublue-os/bazzite/issues/5525)
- [GitHub `ublue-os/bazzite#5066` — `bazzite-deck` `testing-44` Gamescope / OpenGamepadUI Session Failure](https://github.com/ublue-os/bazzite/issues/5066)
- [r/Bazzite — Bazzite April 2026 Update (Image Pinning vs. Auto-Updates, Sunshine Brew Migration)](https://www.reddit.com/r/Bazzite/comments/1sfjzyc/bazzite_april_2026_update/)
- [r/Bazzite — HHD to InputPlumber Migration (Sep 29, 2026)](https://www.reddit.com/r/Bazzite/comments/1wsxl5z/just_installed_bazzite/)
