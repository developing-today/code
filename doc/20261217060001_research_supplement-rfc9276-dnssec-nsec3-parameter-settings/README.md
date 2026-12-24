# RFC 9276: Guidance for DNSSEC NSEC3 Parameter Settings (Updating RFC 5155)

- **Programme**: Spec-gen producer programme (`#20785`)
- **Story / Cells**: `#21513` -- Track E (`E376`-`E378`), Batch `21513-b285`
- **Primary Source**: https://www.rfc-editor.org/info/rfc9276/

## 1. Purpose & Relationship to RFC 5155

RFC 9276 (Best Current Practice, August 2022) updates RFC 5155 with operational guidance for choosing DNSSEC NSEC3 and NSEC3PARAM settings: hash algorithm, processing flags, additional hash iterations, and salt. While NSEC3 hashes owner names to avoid directly disclosing bounding domain name pairs like NSEC does, operational experience showed that high iteration counts and rotating salts impose significant CPU and re-signing overhead on authoritative signers and validating resolvers without meaningfully stopping offline dictionary attacks.

## 2. Recommended NSEC3 Parameters

For zones that choose NSEC3, RFC 9276 recommends the canonical parameter tuple:

```text
bcp.example. IN NSEC3PARAM 1 0 0 -
```

| Parameter       | Recommended Value             | Rationale                                                                                                                                                   |
| --------------- | ----------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Hash Algorithm  | `1` (SHA-1)                   | Only defined NSEC3 hash algorithm; see RFC 8624 for DNSSEC algorithm guidance                                                                               |
| Flags / Opt-Out | `0` (disabled for most zones) | Opt-Out is NOT RECOMMENDED for small or relatively static zones; reserve for very large, highly dynamic zones with a small percentage of signed delegations |
| Iterations      | `0` (no extra iterations)     | Minimizes CPU burden and computational DoS risk on validating resolvers                                                                                     |
| Salt            | `-` (empty, 0 octets)         | Eliminates operational complexity of salt rotation and full-chain re-signing                                                                                |

## 3. Opt-Out Trade-Offs & Resolver Threshold Alignment

- **Opt-Out scope (Section 2.2)**: Enabling the Opt-Out flag on NSEC3 records omits unsigned delegations from the NSEC3 chain, reducing signature generation when delegations churn rapidly in very large registries. However, unsigned delegations lose authenticated denial of existence, so smaller or stable zones should keep Opt-Out disabled (or prefer plain NSEC when zone walking prevention is not required).
- **Validating resolver alignment (Security Considerations)**: Validating resolver operators and implementers SHOULD set the iteration threshold above which a zone is treated as insecure to the **same value** as the threshold where the resolver begins returning `SERVFAIL`, avoiding inconsistent downgrade vs. failure behavior for zones with excessive iteration counts.

## 4. Operational & Spec-Gen Takeaways

- **Zone signing compliance checks**: DNSSEC policy validators should flag any NSEC3 `iterations > 0` or non-empty salt as non-compliant with RFC 9276 (`1 0 0 -`).
- **Not a confidentiality layer**: Spec authors should note that neither NSEC nor NSEC3 turns public DNS data into confidential storage; NSEC3 only adds hashing friction against casual zone walking.
