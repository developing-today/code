# Track B Supplement (B79-B81): Argon2 Password Hashing (RFC 9106) & OWASP Parameter Tuning

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Cryptography, Authentication & Protocol Security) -- `B79`, `B80`, `B81`
- **Created**: 2026-12-12T12:20:00Z

## 1. Scope & Motivation

Password storage requires a memory-hard key derivation function that makes
offline brute-force attacks economically prohibitive on GPUs and ASICs while
remaining practical for interactive server authentication. Argon2 (winner of the
2015 Password Hashing Competition and standardized at version 1.3 in RFC 9106)
exposes independent memory (`m`), iteration (`t`), and parallelism (`p`)
parameters, with **Argon2id** recommended as the default hybrid mode.

## 2. Variants, Memory Matrix & Parameter Tiers (`B79`)

| Aspect                       | Specification (RFC 9106 v1.3 / OWASP)                                                                                                                 | Security & Performance Rationale                                                                        |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| **Argon2d (`y=0`)**          | Data-dependent memory indexing (`J_1`, `J_2` derived from previous block)                                                                             | Maximizes GPU/ASIC cracking resistance; vulnerable to cache-timing side channels                        |
| **Argon2i (`y=1`)**          | Data-independent memory indexing (index sequence computed from metadata only)                                                                         | Resists side-channel leakage; requires more passes (`t`) to resist memory-time tradeoff attacks         |
| **Argon2id (`y=2`)**         | Hybrid: uses Argon2i indexing on pass `r=0`, slices `sl=0` and `sl=1` (first half of first pass over `SL=4` slices), then Argon2d indexing thereafter | Combines side-channel defense on initial password-dependent passes with Argon2d GPU/tradeoff resistance |
| **RFC 9106 Sec. 4 Profiles** | First recommended: `Argon2id, t=1, p=4, m=2 GiB`; Second recommended (memory-constrained): `Argon2id, t=3, p=4, m=64 MiB`                             | Uniformly safe baselines with 128-bit (16-byte) random salt and 256-bit (32-byte) tag                   |
| **OWASP Minimum Tiers**      | `m=46 MiB, t=1, p=1`; `m=19 MiB, t=2, p=1`; `m=12 MiB, t=3, p=1`; `m=9 MiB, t=4, p=1`; `m=7 MiB, t=5, p=1` (Argon2id)                                 | Practical web-service minimums trading RAM for passes; benchmark on production hardware                 |

Key parameter semantics (RFC 9106 Section 3.1):

- `p` (parallelism / lanes) partitions the total memory `m` across `p` lanes;
  increasing `p` does **not** multiply total memory `m` and does **not** act as
  an extra iteration count.
- Store hashes in self-describing PHC modular crypt format
  (`$argon2id$v=19$m=...,t=...,p=...$<b64-salt>$<b64-hash>`) so future logins
  can transparently rehash passwords when cost parameters increase.

Primary references:

- RFC 9106 -- Argon2 Memory-Hard Function for Password Hashing and Proof-of-Work Applications: https://www.rfc-editor.org/info/rfc9106/
- OWASP Cheat Sheet Series -- Password Storage Cheat Sheet (Argon2id): https://cheatsheetseries.owasp.org/cheatsheets/Password_Storage_Cheat_Sheet.html

## 3. Common Deployment Pitfalls (`B80`)

- **Using Argon2i With `t=1` or `t=2`**: OWASP explicitly notes that low-pass
  configurations (`m=46 MiB, t=1` or `m=19 MiB, t=2`) are valid for **Argon2id**
  only and must not be used with Argon2i.
- **Unbounded Login Concurrency Causing OOM**: Because each Argon2id call
  allocates `m` KiB of RAM (e.g., 19-64 MiB per request), a login spike without
  a concurrency semaphore can exhaust container memory and trigger OOM kills.
- **Truncating or Reusing Salts**: Short or static salts defeat per-user
  rainbow-table defense; generate a fresh cryptographically random 128-bit
  (16-byte) salt for every password hash.

## 4. Password Hashing Guidelines for ID (`B81`)

1. **Default to Argon2id (`v=19`) for All New Password Storage**: Start at or
   above OWASP minimums (e.g., `m=19456` KiB, `t=2`, `p=1`, or `m=65536` KiB,
   `t=3`, `p=4` where RAM allows) and benchmark on target production CPUs.
2. **Bound Concurrent Hashing With a Semaphore**: Cap in-flight Argon2id
   evaluations to `floor(available_ram_budget / m)` so credential-stuffing
   bursts queue or shed load gracefully instead of OOM-crashing auth pods.
3. **Implement Transparent Rehash-on-Login**: Parse the PHC parameter header on
   successful verification and re-encode with current target parameters whenever
   stored `m`, `t`, `p`, or algorithm variant falls below policy.
   | Aspect | Specification (RFC 9106 v1.3 / OWASP) | Security & Performance Rationale |
   | --- | --- | --- |
   | **Argon2d (`y=0`)** | Data-dependent memory indexing (`J_1`, `J_2` derived from previous block) | Maximizes GPU/ASIC cracking resistance; vulnerable to cache-timing side channels |
   | **Argon2i (`y=1`)** | Data-independent memory indexing (index sequence computed from metadata only) | Resists side-channel leakage; requires more passes (`t`) to resist memory-time tradeoff attacks |
   | **Argon2id (`y=2`)** | Hybrid: uses Argon2i indexing on pass `r=0`, slices `sl=0` and `sl=1` (first half of first pass over `SL=4` slices), then Argon2d indexing thereafter | Combines side-channel defense on initial password-dependent passes with Argon2d GPU/tradeoff resistance |
   | **RFC 9106 Sec. 4 Profiles** | First recommended: `Argon2id, t=1, p=4, m=2 GiB`; Second recommended (memory-constrained): `Argon2id, t=3, p=4, m=64 MiB` | Uniformly safe baselines with 128-bit (16-byte) random salt and 256-bit (32-byte) tag |
   | **OWASP Minimum Tiers** | `m=46 MiB, t=1, p=1`; `m=19 MiB, t=2, p=1`; `m=12 MiB, t=3, p=1`; `m=9 MiB, t=4, p=1`; `m=7 MiB, t=5, p=1` (Argon2id) | Practical web-service minimums trading RAM for passes; benchmark on production hardware |
