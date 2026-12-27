# RFC 9962: A Decentralized Locator/ID Separation Protocol Mapping System (LISP-Decent)

- **Document:** [RFC 9962](https://www.rfc-editor.org/info/rfc9962/)
- **Status:** Informational (Independent Submission Stream)
- **Published:** May 2026
- **Authors:** D. Farinacci (lispers.net), C. Cantrell (Nexus)
- **DOI:** `10.17487/RFC9962`

## 1. Purpose and Scope

RFC 9962 specifies LISP-Decent, a Decentralized Mapping System (DMS) for the Locator/ID Separation Protocol (LISP, RFC 9301). Rather than relying on a centralized Mapping System Provider (MSP) or hierarchical overlay mapping systems (such as LISP-ALT or LISP-DDT), LISP xTRs (or PxTRs) co-locate ITR, ETR, Map-Resolver (MR), and Map-Server (MS) functions directly. LISP-Decent requires no fundamental wire-format changes to RFC 9301.

## 2. Operating Modes (Mutually Exclusive)

LISP-Decent defines two distinct operating modes. A single Mapping System MUST NOT mix Push-based and Pull-based modes.

### 2.1 Decent-Push-Based Mode (Section 4)

In Push-based mode, all participating xTRs replicate EID-to-RLOC state to every member of a multicast group so each xTR holds a complete local copy of the mapping database:

- **Multicast transport:** Uses either underlay IPv4/IPv6 multicast (RFC 6831) or signal-free overlay multicast (RFC 8378) employing LISP `instance-ID = 0xffffff` and Replication List Entries (RLEs) per RFC 8060.
- **Registration and resolution:** Every ETR sends `Map-Register` messages to the multicast group so all members store full mapping state. ITRs resolve EIDs locally by sending `Map-Request` messages to their co-located MR/MS.
- **Membership tracking:** Nodes track group membership using LISP PubSub (RFC 9437) or periodic lookup.
- **Bootstrapping (Section 4.4):** Supports hierarchical **Core Seed-Group** bootstrapping so newly joining xTRs discover existing group members without static full-mesh configuration.

### 2.2 Decent-Pull-Based Mode (Section 5)

In Pull-based mode, EIDs are deterministically hashed onto a modulus-indexed set of DNS names that resolve to the responsible Map-Servers:

1. **Canonical ASCII EID string formatting:**
   - Unicast EID: `"[<iid>]<eid>/<ml>"`
   - Multicast `(S,G)`: `"[<iid>]<group>/<gml>-<source>/<sml>"`
   - Multicast `(*,G)`: `"[<iid>]<group>/<gml>-0.0.0.0/0"`
2. **Hash Mask application:** Apply a configured Hash Mask to support longest-prefix match. For multicast entries, the Hash Mask MUST include `[<iid>]<group>` and MUST exclude `<source>`.
3. **SHA-256 and modulus indexing:** Compute `index = sha256(masked_str) MOD mv` (RFC 6234), where `mv` is the configured `Modulus Value`.
4. **DNS resolution:** Query `<index>.<name>.example.com` for A/AAAA records identifying the target Map-Server(s).
5. **Registration and lookup:** ETRs register with all returned A/AAAA addresses; ITRs MAY round-robin `Map-Request` messages across returned addresses.

### 2.3 Configurable EID Prefix Lengths (Section 5.2)

To prevent hash mismatches when an ETR registers an aggregate prefix (e.g., `/24`) while an ITR queries a host address (e.g., `/32`), ITRs SHOULD support a configurable table of `(EID-prefix CIDR -> lookup-length)` mappings:

- Select the longest matching configured CIDR prefix for the target EID.
- Zero all host bits beyond `lookup-length` before formatting the ASCII EID string and hashing, ensuring the ITR hashes to the exact same Map-Server index as the registering ETR.

## 3. Security Considerations

- Reuses LISP control-plane authentication and integrity mechanisms from RFC 9301, RFC 9303 (LISP-SEC), and ECDSA-AUTH.
- In Pull-based mode, DNSSEC (RFC 9364) is RECOMMENDED to protect `<index>.<name>.example.com` A/AAAA lookups against spoofing or cache poisoning.

## 4. IANA Considerations

RFC 9962 requires no IANA actions (Section 7).

## 5. Implementation Checklist

1. Enforce strict mode separation: reject configurations mixing Push-based and Pull-based modes within the same Mapping System.
2. For Push-based mode, implement co-located MR/MS state storage, RFC 6831 / RFC 8378 (`instance-ID = 0xffffff` + RFC 8060 RLEs) replication, PubSub (RFC 9437) or periodic membership tracking, and Core Seed-Group bootstrapping.
3. For Pull-based mode, implement exact ASCII EID formatting, Hash Masking (including `[<iid>]<group>` and excluding `<source>` for multicast), SHA-256 modulo `mv`, and DNS `<index>.<domain>` lookups with DNSSEC validation.
4. Implement longest-match `(EID-prefix CIDR -> lookup-length)` zero-masking on ITRs before hashing.
5. Have ETRs register to all DNS-returned Map-Server addresses and allow ITRs to round-robin `Map-Request`s.
