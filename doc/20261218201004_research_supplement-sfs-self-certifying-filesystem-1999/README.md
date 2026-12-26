# Research Supplement: SFS -- Separating Key Management from File System Security (1999)

- **Batch**: `21513-b362` (`code-producer-seat`)
- **Track / Cells**: Track A (`A481`-`A483`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: D. Mazieres, M. Kaminsky, M. F. Kaashoek, and E. Witchel, _Separating Key Management from File System Security_, 17th ACM SOSP (1999), Operating Systems Review 34(5):124-139 -- https://pdos.csail.mit.edu/papers/sfs:sosp99.pdf

## 1. Self-Certifying Pathnames and Global Namespace (A481)

SFS is a global secure network file system designed to span the Internet without imposing a single global PKI or key-management authority. Its core abstraction is the **self-certifying pathname**:

- **Pathname Structure**: `/sfs/<Location>:<HostID>/...`, where:
  - `Location` is the server's DNS hostname or IP address.
  - `HostID` is a cryptographic hash (constructed with SHA-1 in the 1999 design) of the server's `Location` and its public key.
- **Zero Built-In Server Key Management**: Because the pathname itself embeds the cryptographic commitment (`HostID`) to the server's public key, an SFS client authenticates any remote server on first access directly from the pathname -- establishing an encrypted, integrity-protected channel without consulting a central certificate authority.
- **Untrusted Read-Only Replication**: Because content can be authenticated against the self-certifying identity without requiring online access to the server's private key, read-only SFS file systems can be replicated onto untrusted machines.

## 2. Unprivileged Per-User Agents, Pluggable Auth, and Key Revocation (A482)

SFS pushes both **human-friendly naming** and **user authentication** out of the core file system into unprivileged per-user **agent** processes that communicate with the SFS client over RPC:

- **Certification Paths & Dynamic Symlinks**: Users do not need to memorize raw `HostID` strings; their agent resolves human-readable names by walking configured certification-path directories and dynamically creating on-the-fly symbolic links to `/sfs/<Location>:<HostID>` (allowing users to bootstrap one key-management scheme -- DNS, X.509, PGP web-of-trust, or local bookmarks -- on top of SFS).
- **Decoupled User Authentication**: When a user first accesses a remote SFS file system, the client delays the access and notifies the user's agent, which runs an external authentication protocol of its choice without requiring kernel or core-FS modifications.
- **Revocation Separated from Distribution**: SFS decouples key revocation from key distribution via a revocation directory containing files named by `HostID` holding signed revocation certificates (and optional third-party `HostID` blocking). Before mounting a new file system, the user's agent checks for a revocation certificate for that `HostID` and returns it to the client to block access to compromised keys.

## 3. Spec-Gen Invariants and Test Targets (A483)

- **Cryptographic Identity & Agent Isolation Invariants**:
  1. Verify a client connecting to `/sfs/<Location>:<HostID>` rejects any server whose presented public key does not hash to `HostID` (preventing DNS spoofing and MITM).
  2. Verify two different users on the same client host can run independent unprivileged agents with distinct certification paths and user-authentication mechanisms without cross-user credential leakage.
  3. Verify presence of a valid signed revocation certificate for `HostID` in the revocation directory causes the client agent to refuse access even when the server still holds the corresponding private key.
  4. Verify read-only replicated servers can serve authenticated content without storing the origin's private key online.
- **Primary Source**: D. Mazieres, M. Kaminsky, M. F. Kaashoek, and E. Witchel, _Separating Key Management from File System Security_, 17th ACM SOSP (1999), Operating Systems Review 34(5):124-139 -- https://pdos.csail.mit.edu/papers/sfs:sosp99.pdf
