# Track F Supplement (F70-F72): Linux systemd.exec Service Hardening, DynamicUser & systemd-analyze security

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Linux, Containers, Kubernetes & Runtime Infrastructure) -- `F70`, `F71`, `F72`
- **Created**: 2026-12-12T09:11:00Z

## 1. Scope & Motivation

Host-level Linux daemons (exporters, reverse proxies, edge agents, internal API
services) often ship with broad root or static-user privileges even when they
only need one state directory and one TCP socket. `systemd.exec` exposes
declarative kernel-enforced sandboxing directives (mount namespaces,
`NO_NEW_PRIVS`, ephemeral UIDs, capability bounding) that drastically shrink
post-compromise blast radius without container-runtime overhead.

## 2. High-Leverage `systemd.exec` Directives (`F70`)

| Directive                                   | Kernel Enforcement Effect                                                       | Notes / Implied Settings                                                                                                                        |
| ------------------------------------------- | ------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| **`DynamicUser=yes`**                       | Allocates a transient UID/GID for the service's lifetime                        | Implicitly enforces `NoNewPrivileges=yes`, `RestrictSUIDSGID=yes`, `ProtectSystem=strict`, and `ProtectHome=read-only` (and cannot be weakened) |
| **`ProtectSystem=strict`**                  | Mounts the entire filesystem hierarchy read-only except `/dev`, `/proc`, `/sys` | Pair with `StateDirectory=`, `CacheDirectory=`, or `ReadWritePaths=` for explicit writable directories                                          |
| **`ProtectHome=yes` / `read-only`**         | Hides or read-only mounts `/home`, `/root`, and `/run/user`                     | Prevents compromised network daemons from reading operator keys or shell history                                                                |
| **`PrivateTmp=yes` & `PrivateDevices=yes`** | Isolated `/tmp` + `/var/tmp` mount and minimal `/dev` pseudo-devices            | Eliminates `/tmp` race attacks and raw block/character device access                                                                            |
| **`NoNewPrivileges=yes`**                   | Sets `PR_SET_NO_NEW_PRIVS` on the process tree                                  | Prevents privilege gain via setuid/setgid binaries or file capabilities                                                                         |

Primary references:

- `systemd.exec(5)` Manual Page -- Sandboxing & `DynamicUser=` Implied Directives: https://www.freedesktop.org/software/systemd/man/systemd.exec.html
- `systemd-analyze(1)` Manual Page -- `systemd-analyze security` Exposure Auditing: https://www.freedesktop.org/software/systemd/man/systemd-analyze.html

## 3. Auditing Workflow & Operational Pitfalls (`F71`)

- **Drop-In Overrides Over Vendor Edits**: Apply hardening via
  `systemctl edit <unit>` (creating `/etc/systemd/system/<unit>.d/override.conf`)
  so package upgrades never overwrite local sandboxing rules.
- **Interpreting `systemd-analyze security`**: `systemd-analyze security --no-pager <unit>`
  computes a weighted exposure score across sandboxing directives. Treat the
  score as a prioritized checklist rather than a formal proof of application
  security; some directives (e.g., `PrivateNetwork=yes`) are intentionally
  inapplicable to network servers.
- **`DynamicUser=yes` File Ownership**: Never grant a `DynamicUser=yes` unit
  arbitrary persistent directories outside `StateDirectory=`/`LogsDirectory=`,
  because transient UIDs change across restarts unless managed by systemd.

## 4. Host Daemon Hardening Guidelines for ID (`F72`)

1. **Baseline Every Host Service with `systemd-analyze security`**: Capture
   before/after exposure reports when introducing or modifying unit files.
2. **Default New Rust Daemons to `DynamicUser=yes` + `StateDirectory=`**: Pair
   with `PrivateTmp=yes`, `PrivateDevices=yes`, `ProtectKernelTunables=yes`,
   `ProtectControlGroups=yes`, and `RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX`.
3. **Validate Hardened Units Under Realistic Traffic Before Rollout**: Exercise
   reload, log rotation, and crash-restart paths in staging so missing
   `ReadWritePaths=` or `AmbientCapabilities=` surface before production.
   | Directive | Kernel Enforcement Effect | Notes / Implied Settings |
   | --- | --- | --- |
   | **`DynamicUser=yes`** | Allocates a transient UID/GID for the service's lifetime | Implicitly enforces `NoNewPrivileges=yes`, `RestrictSUIDSGID=yes`, `ProtectSystem=strict`, and `ProtectHome=read-only` (and cannot be weakened) |
   | **`ProtectSystem=strict`** | Mounts the entire filesystem hierarchy read-only except `/dev`, `/proc`, `/sys` | Pair with `StateDirectory=`, `CacheDirectory=`, or `ReadWritePaths=` for explicit writable directories |
   | **`ProtectHome=yes` / `read-only`** | Hides or read-only mounts `/home`, `/root`, and `/run/user` | Prevents compromised network daemons from reading operator keys or shell history |
   | **`PrivateTmp=yes` & `PrivateDevices=yes`** | Isolated `/tmp` + `/var/tmp` mount and minimal `/dev` pseudo-devices | Eliminates `/tmp` race attacks and raw block/character device access |
   | **`NoNewPrivileges=yes`** | Sets `PR_SET_NO_NEW_PRIVS` on the process tree | Prevents privilege gain via setuid/setgid binaries or file capabilities |
