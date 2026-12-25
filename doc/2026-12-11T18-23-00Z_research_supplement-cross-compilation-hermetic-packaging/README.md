# Research Supplement: Cross-Compilation, Hermetic Toolchains, and Sandboxed Desktop Packaging (Track G: G34-G36)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track G (G34 Rust cross-compilation with cargo-zigbuild and glibc version pinning, G35 static musl vs dynamic linking allocator and DNS trade-offs, G36 Flatpak sandboxing and XDG Desktop Portals for Linux distribution)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Shipping ID's Rust binaries across Linux (`x86_64`, `aarch64`), macOS, and Windows from unified CI runners often breaks on host glibc symbol mismatches, C-dependency cross-linking, and Linux desktop sandbox boundaries:

1. How does `cargo-zigbuild` leverage Zig's bundled C/C++ cross-compiler to target older glibc versions cleanly from a single Linux CI runner?
2. When should ID prefer static `musl` binaries versus glibc-pinned dynamic binaries, and what runtime pitfalls (allocator contention, DNS resolution) distinguish them?
3. How do Flatpak and XDG Desktop Portals enable sandboxed Linux desktop distribution without granting blanket filesystem or D-Bus access?

## 2. Primary Source Findings

### 2.1 `cargo-zigbuild` and glibc Version Pinning (G34)

Rust's Tier 1 and Tier 2 platform targets provide standard-library cross-compilation, but linking C crates (`ring`, `sqlite`, `zstd`) normally requires target-specific sysroots (see [Rust Platform Support](https://doc.rust-lang.org/rustc/platform-support.html)). `cargo-zigbuild` uses `zig cc` as the linker and C compiler, allowing a single runner to target `x86_64-unknown-linux-gnu.2.28` or `aarch64-unknown-linux-gnu.2.28` without maintaining container images per old distribution (see [rust-cross/cargo-zigbuild Repository](https://github.com/rust-cross/cargo-zigbuild) and [Zig Language Documentation](https://ziglang.org/documentation/master/)).

- **ABI floor control**: Pinning a conservative glibc baseline (e.g., 2.28 or 2.31) ensures prebuilt Linux binaries run across Debian, Ubuntu LTS, Fedora, and Arch releases without `GLIBC_2.38 not found` errors.

### 2.2 Static `musl` vs. Dynamic `glibc` Trade-offs (G35)

Compiling for `*-unknown-linux-musl` produces fully static single-file binaries with zero shared-library dependencies (see [Rust Edition Guide: MUSL Static Binaries](https://doc.rust-lang.org/edition-guide/rust-2018/platform-and-target-support/musl-support-for-fully-static-binaries.html)).

- **Known runtime caveats**: Default musl `malloc` can exhibit severe lock contention under multi-threaded Rust workloads unless replaced with `mimalloc` or `jemalloc`; additionally, static musl binaries cannot load glibc NSS plugins (e.g., mDNS or custom corporate LDAP) and cannot dynamically link GPU drivers (Vulkan/EGL/OpenGL), making musl best for headless CLI/relay binaries while desktop GUI builds use pinned glibc or Flatpak runtimes.

### 2.3 Flatpak and XDG Desktop Portals (G36)

Flatpak packages Linux GUI applications against shared freedesktop/GNOME/KDE runtimes inside a bubblewrap sandbox, delegating privileged host interactions (file pickers, URL opening, notifications, screenshots, keyrings) to user-mediated XDG Desktop Portals (see [Flatpak Sandbox Permissions](https://docs.flatpak.org/en/latest/sandbox-permissions.html) and [XDG Desktop Portal Documentation](https://flatpak.github.io/xdg-desktop-portal/docs/)).

- **Capability alignment**: XDG Portals mirror ID's own capability philosophy: instead of requesting `--filesystem=host`, the app receives a per-file FUSE document portal handle only for the exact file the user chose in the native file dialog.

## 3. Comparative Summary

| Target / Format               | Binary Portability         | GPU / GUI Support           | Sandbox Boundary              | Best Fit in ID                           |
| ----------------------------- | -------------------------- | --------------------------- | ----------------------------- | ---------------------------------------- |
| Static `musl` + `mimalloc`    | Universal Linux            | No (no dynamic GL/Vulkan)   | External (container/systemd)  | Headless CLI, relay, and sync daemons    |
| `cargo-zigbuild` pinned glibc | Broad (glibc >= 2.28/2.31) | Yes (system Vulkan/Wayland) | OS user boundary              | Portable Linux tarballs and CI artifacts |
| Flatpak + XDG Portals         | Cross-distro GUI           | Yes (runtime drivers)       | Bubblewrap + per-file portals | Primary sandboxed Linux desktop package  |

## 4. Design Takeaways for ID

1. **Split headless daemon builds from GUI desktop builds**: Ship headless relays and CLI tools as static `musl` binaries configured with `mimalloc`/`jemalloc`, and build Linux desktop GUI binaries against pinned glibc (via `cargo-zigbuild`) or Flatpak runtimes.
2. **Adopt XDG Desktop Portals in the Linux UI host**: Route file dialogs, URI handlers, notifications, and secret storage through XDG Portals (e.g., `ashpd` in Rust) so ID works cleanly under Flatpak without broad filesystem overrides.
3. **Publish reproducible checksums and target matrices per release**: Emit signed SHA-256 manifests covering every cross-compiled artifact alongside its exact target triple and glibc floor.

## 5. References

1. [rust-cross/cargo-zigbuild Repository](https://github.com/rust-cross/cargo-zigbuild)
2. [Rust Platform Support Documentation](https://doc.rust-lang.org/rustc/platform-support.html)
3. [Rust Edition Guide: MUSL Support for Fully Static Binaries](https://doc.rust-lang.org/edition-guide/rust-2018/platform-and-target-support/musl-support-for-fully-static-binaries.html)
4. [Flatpak Sandbox Permissions Documentation](https://docs.flatpak.org/en/latest/sandbox-permissions.html)
5. [XDG Desktop Portal Documentation](https://flatpak.github.io/xdg-desktop-portal/docs/)
   | Target / Format | Binary Portability | GPU / GUI Support | Sandbox Boundary | Best Fit in ID |
   | --- | --- | --- | --- | --- |
   | Static `musl` + `mimalloc` | Universal Linux | No (no dynamic GL/Vulkan) | External (container/systemd) | Headless CLI, relay, and sync daemons |
   | `cargo-zigbuild` pinned glibc | Broad (glibc >= 2.28/2.31) | Yes (system Vulkan/Wayland) | OS user boundary | Portable Linux tarballs and CI artifacts |
   | Flatpak + XDG Portals | Cross-distro GUI | Yes (runtime drivers) | Bubblewrap + per-file portals | Primary sandboxed Linux desktop package |
