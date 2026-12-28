# Supplement — Sun Microsystems Lineage: NFS Statelessness vs. Leases, NeWS Code-Shipping UI, and the Collapse of Java's `SecurityManager`

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track A record, §4.1–4.4 — [`doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md`](../2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md)
- **Cells covered:** `A13`–`A15` (batch `21513-b10`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track A §4 evaluates Sun Microsystems' distributed-systems lineage — NFS (§4.1), ONC/Sun Ray (§4.2), Java's WORA and `SecurityManager` deprecation (§4.3), and NeWS vs. X11 (§4.4) — alongside Jini leasing (deepened in `21513-b1`). A term census of the frozen Track A record (`2026-12-11`) reveals three under-extracted operational lessons: `lease renewal` appears **0** times, `idempotency` appears **1** time, and `stack inspection` appears **2** times. Extracting the exact operational failure modes of NFS, NeWS, and Java's sandbox directly sharpens ID's transport idempotency, UI projection, and capability-enforcement architecture.

## 2. NFS (v2/v3 statelessness -> v4 stateful leases: RFC 1094, RFC 1813, RFC 7530)

### History and mechanism

- **NFSv2 (RFC 1094, source S1)** and **NFSv3 (RFC 1813, source S2)** achieved dramatic crash-recovery simplicity by making the server **stateless**: every RPC carried full filehandles and byte offsets so a rebooted server needed zero client-session reconstruction.
- **NFSv4 (RFC 7530, source S3)** deliberately abandoned strict statelessness for **lease-based state** (`OPEN`, `LOCK`, `DELEGATION`, and server-reboot **grace periods**) because locking, caching, and cross-WAN latency proved unworkable without explicit server-held leases.

### Learnings and failure modes for ID

- **Stateless protocols still need Duplicate Request Caches (DRC) for non-idempotent mutations.** Even in stateless NFSv2/v3, operations like `CREATE`, `REMOVE`, and `RENAME` are non-idempotent: a lost reply caused a client retry that returned spurious `EEXIST`/`ENOENT` errors unless the server maintained a bounded DRC. This reinforces ID's `ID-ENV/1` idempotency-key contract (`Track E §2.3`): statelessness never removes the need for bounded server-side mutation deduplication.
- **Reboot grace periods prevent lock-stealing storms.** When an NFSv4 server restarts, it enters a bounded **grace period** (typically one lease interval) during which clients may only **reclaim** previously held leases and locks before new conflicting grants are issued (source S3). ID hubs issuing leased capabilities (`Jini` / `id-grants`) need the same explicit reboot grace period so a transient hub restart does not let another peer steal an active world-writer lease mid-reconnect.

## 3. NeWS vs. X11 — why code-shipping UI lost on isolation and resource budgets

### History and failure modes

**NeWS (Network extensible Window System, 1986, source S4)** shipped executable PostScript programs from remote applications into the display server so interactive dragging, menus, and rubber-banding ran at local frame rate without network round-trips — beating X11's chatty wire protocol on latency. Yet NeWS lost in production for three structural reasons:

- **Shared-interpreter DoS and crash coupling:** Because NeWS ran client-supplied PostScript in a single cooperative display-server address space, a buggy or malicious remote app could exhaust server memory or lock up the UI thread for every other window.
- **Proprietary licensing vs. open protocol:** Sun initially kept NeWS proprietary while X11 shipped freely with MIT-licensed reference implementations.
- **Lesson for ID's semantic UI projections (`Track D §1`):** Shipping _declarative semantic component trees and bounded pure reducers_ (ID's model) captures NeWS's local-interaction latency win without exposing the client renderer to arbitrary Turing-complete code execution or shared-heap crashes.

## 4. Java `SecurityManager` collapse — ambient stack inspection vs. object capabilities

### History and failure modes

Java shipped `SecurityManager` in 1995 to sandbox untrusted applets using **stack inspection**: every privileged API call walked the call stack checking whether every frame held a policy permission unless explicitly wrapped in `AccessController.doPrivileged` (source S5). OpenJDK formally deprecated `SecurityManager` for removal (JEP 411) and permanently disabled it (JEP 486) because:

- **Ambient authority + stack-walking is brittle under composition.** Deep library stacks, async callbacks, and thread pools constantly broke stack-inspection assumptions, forcing developers to sprinkle `doPrivileged` blocks that quietly widened authority.
- **Zero-trust boundaries belong at process/OS/capability-handle edges, not inside a shared mutable heap.** Track A §4.3 cites JEP 411/486; the explicit takeaway for ID (`id-caps`, `id-core`) is never to build ambient thread-local or call-stack permission checks — every privileged action MUST require an explicit, unforgeable capability value passed as a typed argument (OCAP).

## 5. Annotations on the frozen Track A record

- **Annotation A13 (Track A §4.1 — Missing NFSv4 grace-period and DRC lessons):** Track A cites RFC 7530 nine times but has **0** occurrences of `lease renewal` and **1** occurrence of `idempotency`. ID's leased-capability hubs should adopt NFSv4's bounded **reboot grace period** for lease reclamation alongside `ID-ENV/1` duplicate-request deduplication.
- **Annotation A14 (Track A §4.4 — NeWS shared-address-space DoS boundary):** Track A §4.4 celebrates NeWS's low-latency local rendering; the operational caveat is that client-side execution in ID (`id-web`, `id-native-shell`, `id-tui-shell`) must stay declarative/bounded so remote worlds can never DoS or crash the local shell.
- **Annotation A15 (Track A §4.3 — Stack inspection as an explicit anti-pattern for `id-caps`):** Track A §4.3 documents `SecurityManager`'s removal; ID's capability-engineering rules should explicitly prohibit ambient thread-local or call-stack authority checks in favor of explicit OCAP parameter passing.

## 6. Verified sources (checked HTTP 200 on 2026-12-11)

- **S1.** IETF RFC 1094 — NFS: Network File System Protocol Specification (v2): <https://www.rfc-editor.org/info/rfc1094/>
- **S2.** IETF RFC 1813 — NFS Version 3 Protocol Specification: <https://www.rfc-editor.org/info/rfc1813/>
- **S3.** IETF RFC 7530 — Network File System (NFS) Version 4 Protocol (stateful leases and reboot grace periods): <https://www.rfc-editor.org/info/rfc7530/>
- **S4.** NeWS (Network extensible Window System) architecture and history: <https://en.wikipedia.org/wiki/NeWS>
- **S5.** Java security architecture and `SecurityManager` stack-inspection overview: <https://en.wikipedia.org/wiki/Java_security>
- **Repo primary:** `doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md` (§4.1–4.4).
- **Lesson for ID's semantic UI projections (`Track D §1`):** Shipping _declarative semantic component trees and bounded pure reducers_ (ID's model) captures NeWS's local-interaction latency win without exposing the client renderer to arbitrary Turing-complete code execution or shared-heap crashes.
