# Supplement — Capability Composition into Custom Platforms & Non-Escalation Boundaries

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track D record, §4 (`4.1`–`4.4`, `#14056`) — [`doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md`](../2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md)
- **Cells covered:** `D19`–`D21` (batch `21513-b16`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track D §4 (`#14056`) outlines composing multiple narrow capabilities — such as a terminal UI, a scoped HTTP client, and an isolated directory tree — into a **custom platform** without introducing ambient authority or silent privilege widening. While earlier supplements covered `cap-std` basics (`21513-b2`) and algebraic effect confinement (`21513-b3`), this supplement anchors Track D §4's OS-level and component-level composition primitives in five primary specifications.

## 2. Declarative world composition — WebAssembly Component Model Worlds (`D19`)

- **Component Model Worlds (source S1):** A WIT `world` explicitly enumerates every interface a guest component may `import` (capabilities provided by the host) and every interface it must `export` (entrypoints called by the host). Worlds compose via `include` clauses, and the linker rejects any unresolved import at instantiation time rather than falling back to ambient process privileges.
- **Inference for ID:** ID's server-side minimal capability-bundle synthesis (Track D §4.4) maps directly onto WIT-style world composition: each capability module (`terminal`, `scoped-http`, `scoped-dir`) declares its exact host imports and effect surface, and the composed platform world exposes only the union of explicitly granted interfaces.

## 3. OS-enforced file & process confinement — `openat2(2)`, Landlock, Capsicum, and `cap-std` (`D20`)

When a custom platform host runs native helpers (or Rust host modules) on behalf of a world, kernel-level confinement prevents path traversal and ambient filesystem reach:

| Mechanism        | Enforcement Layer              | Key Confinement Primitive                                                    | Symlink / Escape Defense                                                             | Source |
| :--------------- | :----------------------------- | :--------------------------------------------------------------------------- | :----------------------------------------------------------------------------------- | :----- |
| **`openat2(2)`** | Linux kernel syscall           | `RESOLVE_BENEATH`, `RESOLVE_IN_ROOT`, `RESOLVE_NO_SYMLINKS`                  | Rejects `..` escapes, absolute symlinks, and procfs magic links atomically in kernel | S3     |
| **Landlock LSM** | Unprivileged Linux sandbox     | Ruleset restricting file-hierarchy and TCP port actions per process tree     | Irreversibly narrows ambient filesystem/network rights without root privileges       | S2     |
| **Capsicum**     | FreeBSD kernel capability mode | `cap_enter(2)` + `cap_rights_limit(2)` on pre-opened file descriptors        | Disables global path namespaces completely; only pre-held FDs remain usable          | S4     |
| **`cap-std`**    | Portable Rust library          | `Dir`-relative APIs using `openat2` / Capsicum / manual component resolution | Eliminates ambient `std::fs::File::open` in Rust host code                           | S5     |

- **Layered defense (inference for ID):** Using `cap-std` (source S5) at the Rust host API boundary plus Landlock (source S2) or Capsicum (source S4) on spawned helper processes ensures that even a bug in a native companion process cannot reach outside the directory handles granted by the platform bundle.

## 4. Non-escalation & combined-capability honesty (`D21`)

Track D §4.3 highlights a crucial subtlety of capability composition: **two individually safe capabilities can create a new cross-boundary data flow when composed**. For example:

- Granting `ReadOnlyDir(/project)` alone cannot transmit data off the machine.
- Granting `ScopedHttp(api.example.com)` alone cannot read local files.
- Composing both into one custom platform **does** allow bytes read from `/project` to be sent to `api.example.com`.

- **Inference for ID:** Composing capabilities must never claim "zero egress" when both a read-scope and a network-scope coexist in the same guest process. Instead, the pre-flight manifest (Track D §5) should surface a **composed-flow disclosure** listing every `(source_scope -> sink_scope)` pair present in the synthesized platform bundle, or split the workflow into a two-phase gatherer pipeline (Track G Level 6) when strict separation is required.

## 5. Primary sources (all live-verified HTTP 200 on `2026-12-11`)

- **S1:** Bytecode Alliance — _The WebAssembly Component Model: Worlds_: <https://component-model.bytecodealliance.org/design/worlds.html>
- **S2:** Linux Kernel Documentation — _Landlock: unprivileged access control_: <https://docs.kernel.org/userspace-api/landlock.html>
- **S3:** Linux Programmer's Manual — _`openat2(2)`_: <https://man7.org/linux/man-pages/man2/openat2.2.html>
- **S4:** FreeBSD Manual Pages — _`capsicum(4)`_: <https://www.freebsd.org/cgi/man.cgi?query=capsicum&sektion=4>
- **S5:** Bytecode Alliance — _`cap-std` (Capability-based version of the Rust standard library)_: <https://github.com/bytecodealliance/cap-std>
  | Mechanism | Enforcement Layer | Key Confinement Primitive | Symlink / Escape Defense | Source |
  | :--- | :--- | :--- | :--- | :--- |
  | **`openat2(2)`** | Linux kernel syscall | `RESOLVE_BENEATH`, `RESOLVE_IN_ROOT`, `RESOLVE_NO_SYMLINKS` | Rejects `..` escapes, absolute symlinks, and procfs magic links atomically in kernel | S3 |
  | **Landlock LSM** | Unprivileged Linux sandbox | Ruleset restricting file-hierarchy and TCP port actions per process tree | Irreversibly narrows ambient filesystem/network rights without root privileges | S2 |
  | **Capsicum** | FreeBSD kernel capability mode | `cap_enter(2)` + `cap_rights_limit(2)` on pre-opened file descriptors | Disables global path namespaces completely; only pre-held FDs remain usable | S4 |
  | **`cap-std`** | Portable Rust library | `Dir`-relative APIs using `openat2` / Capsicum / manual component resolution | Eliminates ambient `std::fs::File::open` in Rust host code | S5 |
- **S1:** Bytecode Alliance — _The WebAssembly Component Model: Worlds_: <https://component-model.bytecodealliance.org/design/worlds.html>
- **S2:** Linux Kernel Documentation — _Landlock: unprivileged access control_: <https://docs.kernel.org/userspace-api/landlock.html>
- **S3:** Linux Programmer's Manual — _`openat2(2)`_: <https://man7.org/linux/man-pages/man2/openat2.2.html>
- **S4:** FreeBSD Manual Pages — _`capsicum(4)`_: <https://www.freebsd.org/cgi/man.cgi?query=capsicum&sektion=4>
- **S5:** Bytecode Alliance — _`cap-std` (Capability-based version of the Rust standard library)_: <https://github.com/bytecodealliance/cap-std>
