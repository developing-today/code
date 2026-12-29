# Lampson (1971) "Protection" Research Supplement

- Story: `developing-today/code#21513` (Track A, cells `A781-A783`; parent `#18437`, epic `#20785`)
- Primary Source: Butler W. Lampson, "Protection," _Proceedings of the 5th Annual Princeton Conference on Information Sciences and Systems_, March 1971, pp. 437-443; reprinted in _ACM SIGOPS Operating Systems Review_, Vol. 8, No. 1, January 1974, pp. 18-24 (`https://dl.acm.org/doi/10.1145/775265.775268`)

## 1. Core Contribution

Lampson (1971) introduced the **access matrix** as a unified, mechanism-independent abstraction for reasoning about operating system protection. Prior systems mixed ad-hoc hardware rings, file permission bits, and supervisor/user modes without a common formal vocabulary. Lampson showed that all of these are compact physical representations of a sparse matrix $A[d, x]$ indexing **domains** (rows) against **objects** (columns), with each cell holding a set of **access attributes** (rights).

## 2. Formal Primitives

1. **Domains ($D$)**: The protection context in which a process executes at any instant (generalizing user IDs, address spaces, and Multics rings). A domain is itself an object in the matrix so that domain switching (`enter` / `call`) is governed by the same access checks as file or memory access.
2. **Objects ($X$)**: Any protected resource -- memory segments, files, processes, message channels, or domains -- referenced via a protected name or handle.
3. **Access Matrix ($A$)**: Entry $A[d, x]$ specifies the exact operations (e.g., `read`, `write`, `execute`, `call`, `owner`, `control`) that a process executing in domain $d$ may invoke on object $x$.
4. **Copy Flag (`*`) and Owner Right**:
   - The **copy flag** controls delegation: domain $d$ may copy right $r$ on object $x$ into another domain $d'$ only if $r^*$ appears in $A[d, x]$.
   - The **owner** right permits a domain to add or revoke rights in column $x$ for other domains.
   - The **control** right on a target domain $d'$ permits removing rights from row $d'$.

## 3. Dual Storage Representations: C-Lists vs. ACLs

Because a literal dense matrix $A$ is far too large and sparse to store directly, Lampson contrasted the two classic sparse decompositions:

| Dimension                        | Capability List (Row-Wise)                                           | Access Control List (Column-Wise)                         |
| -------------------------------- | -------------------------------------------------------------------- | --------------------------------------------------------- |
| Storage                          | Attached to each domain $d$ as unforgeable `(object, rights)` tokens | Attached to each object $x$ as `(domain, rights)` entries |
| Access Check                     | O(1) possession check on presented capability                        | Search/lookup of caller's domain in object's ACL          |
| Delegation                       | Easy (pass capability if copy flag permits)                          | Requires mutating object ACL (owner right)                |
| Revocation                       | Hard (must find/invalidate distributed tokens or add indirection)    | Easy (delete entry directly from object's ACL)            |
| Auditing ("who can access $x$?") | Hard (requires scanning all domains)                                 | Easy (inspect object $x$'s single ACL)                    |

Lampson also noted **lock-key** mechanisms as a hybrid middle ground: an object holds a list of locks, and a domain holds keys, allowing revocation by changing a lock without scanning every domain.

## 4. Dynamic Domain Switching and Confused Deputy Prevention

Lampson emphasized that a subsystem (e.g., a database or compiler) often needs greater privileges than its caller without leaking those privileges to the caller. By modeling **domains as objects** with a `call` right, invoking a protected procedure transitions the thread into the callee's domain for the duration of the call and restores the caller's domain on return -- directly anticipating later capability-based microkernels, Linux `setuid`/LSM transitions, and modern RBAC/ABAC service-to-service authorization.

## 5. Relevance to `developing-today/code`

Lampson's row-vs-column duality directly informs identity and authorization design in `id` and `fleet`: bearer tokens / OAuth scopes / signed capabilities (row-wise) optimize low-latency distributed verification and scoped delegation, while centralized policy tables / ACLs (column-wise) optimize instant revocation and auditability. Production systems routinely combine short-lived capability tokens with centralized revocation checks (Lampson's lock-key hybrid).
