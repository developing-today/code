# Research Supplement: OS Process Sandboxing with Landlock, seccomp-bpf, and Capsicum (Track D: D28-D30)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track D (D28 Linux Landlock unprivileged filesystem restrictions, D29 seccomp-bpf syscall filtering and bubblewrap user namespaces, D30 FreeBSD Capsicum capability mode)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

When ID executes native helper processes (format importers, media transcoders, or local language servers) outside a WebAssembly sandbox, OS-level confinement provides defense in depth:

1. How does Linux Landlock let unprivileged processes self-restrict filesystem and network access without root privileges or external daemon configs?
2. How do `seccomp-bpf` and `bubblewrap` user namespaces layer syscall filtering and mount isolation on Linux?
3. How does FreeBSD Capsicum's `cap_enter` capability mode compare to path-based Linux sandboxing?

## 2. Primary Source Findings

### 2.1 Linux Landlock Unprivileged Sandboxing (D28)

Landlock is a Linux Security Module (LSM) designed specifically for unprivileged applications to sandbox themselves before processing untrusted data (see [Landlock LSM](https://landlock.io/) and [Linux Kernel Landlock Documentation](https://docs.kernel.org/userspace-api/landlock.html)).

- **Stackable, irreversible rulesets**: A process opens directory file descriptors, attaches fine-grained read/write/execute permissions to a Landlock ruleset, sets `PR_SET_NO_NEW_PRIVS`, and enforces the ruleset on itself and all future descendants.
- **No root or setuid required**: Unlike AppArmor profiles or chroot, Landlock works inside ordinary desktop user sessions and containers, with graceful ABI-version negotiation on older kernels.

### 2.2 seccomp-bpf and bubblewrap Namespaces (D29)

While Landlock restricts filesystem and port access, `seccomp-bpf` filters the kernel attack surface at the system-call boundary (see [Linux Kernel seccomp-bpf Documentation](https://docs.kernel.org/userspace-api/seccomp_filter.html)).

- **Syscall allowlisting**: A BPF program inspects the syscall number and scalar arguments, returning `SECCOMP_RET_ALLOW`, `SECCOMP_RET_ERRNO`, or `SECCOMP_RET_KILL_PROCESS` (note: seccomp cannot safely dereference pointer arguments due to TOCTOU races).
- **Mount and PID isolation**: Tools like `bubblewrap` combine unprivileged user namespaces, mount namespaces, network namespace unsharing, and seccomp filters to run subprocesses in an empty root with only explicitly bind-mounted directories (see [containers/bubblewrap Repository](https://github.com/containers/bubblewrap)).

### 2.3 FreeBSD Capsicum Capability Mode (D30)

Capsicum extends Unix with genuine OS-level object capabilities (see [Capsicum Research Project](https://www.cl.cam.ac.uk/research/security/capsicum/)).

- **True ambient-authority removal**: Calling `cap_enter()` transitions a process into capability mode where all global namespaces (filesystem paths, PIDs, network addresses) become inaccessible; the process can operate strictly on pre-opened file descriptors attenuated with `cap_rights_limit()`.
- **Pre-open pattern**: A privileged parent opens required resources, narrows their rights, and passes descriptors to the sandboxed worker before `cap_enter()`.

## 3. Comparative Summary

| Mechanism   | Platform    | Requires Root      | Primary Confinement Axis        | Key Limitation                                   |
| ----------- | ----------- | ------------------ | ------------------------------- | ------------------------------------------------ |
| Landlock    | Linux 5.13+ | No                 | File hierarchies + TCP ports    | Kernel ABI version varies across distros         |
| seccomp-bpf | Linux       | No                 | Syscall numbers and scalar args | Cannot inspect pointer contents safely           |
| bubblewrap  | Linux       | No (unpriv userns) | Mount, PID, net, IPC namespaces | Disabled on some hardened kernels without userns |
| Capsicum    | FreeBSD     | No                 | Pre-opened FD capabilities      | Requires refactoring code around `*at()` FD APIs |

## 4. Design Takeaways for ID

1. **Layer Landlock + seccomp-bpf for Linux helper subprocesses**: Restricting native importers or parsers to their temp working directory via Landlock and a minimal syscall allowlist via seccomp-bpf requires zero root privileges.
2. **Adopt the Capsicum pre-open pattern in Rust**: Opening input/output file handles before entering sandbox mode keeps helper code portable across Landlock (Linux), Seatbelt/App Sandbox (macOS), and Capsicum (FreeBSD).
3. **Negotiate kernel sandbox features gracefully**: Probe Landlock ABI level at startup and report clearly when a host kernel lacks optional restrictions.

## 5. References

1. [Landlock LSM](https://landlock.io/)
2. [Linux Kernel Landlock Documentation](https://docs.kernel.org/userspace-api/landlock.html)
3. [Linux Kernel seccomp-bpf Documentation](https://docs.kernel.org/userspace-api/seccomp_filter.html)
4. [containers/bubblewrap Repository](https://github.com/containers/bubblewrap)
5. [Capsicum Research Project](https://www.cl.cam.ac.uk/research/security/capsicum/)
   | Mechanism | Platform | Requires Root | Primary Confinement Axis | Key Limitation |
   | --- | --- | --- | --- | --- |
   | Landlock | Linux 5.13+ | No | File hierarchies + TCP ports | Kernel ABI version varies across distros |
   | seccomp-bpf | Linux | No | Syscall numbers and scalar args | Cannot inspect pointer contents safely |
   | bubblewrap | Linux | No (unpriv userns) | Mount, PID, net, IPC namespaces | Disabled on some hardened kernels without userns |
   | Capsicum | FreeBSD | No | Pre-opened FD capabilities | Requires refactoring code around `*at()` FD APIs |
