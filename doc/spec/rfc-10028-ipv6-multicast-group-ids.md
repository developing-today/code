# RFC 10028: Updates to Dynamic IPv6 Multicast Address Group IDs

- **Source:** [RFC 10028](https://www.rfc-editor.org/info/rfc10028/)
- **DOI:** `10.17487/RFC10028`
- **Status:** Proposed Standard (IETF Standards Track, PIM WG / RTG Area)
- **Updates:** RFC 3307 (Allocation Guidelines for IPv6 Multicast Addresses)
- **Published:** August 2026
- **Authors:** N. Karstens (Garmin International), D. Farinacci (lispers.net), M. McBride (Futurewei)
- **Normative Basis:** RFC 2730 (MADCAP), RFC 3307, RFC 4291 (IPv6 Addressing Architecture), RFC 4607 (Source-Specific Multicast)
- **Related:** RFC 7371, RFC 8126, RFC 8815, RFC 10019 (Zeroconf Multicast Address Allocation Problem Statement)
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Problem Addressed

In IPv6 multicast addresses (RFC 3307 Section 2), the lower 32 bits form the **group ID**, which maps directly to link-layer multicast MAC addresses. Previously, RFC 3307 Section 4.3 assigned the entire dynamic range `0x80000000-0xFFFFFFFF` to both server-based allocation (MADCAP, RFC 2730) and host-based allocation simultaneously, causing two structural problems:

1. **Protocol Collision:** Server-allocation and host-allocation protocols could not coexist on the same network without risking duplicate group IDs (and link-layer collisions as analyzed in RFC 10019).
2. **Solicited-Node Overlap:** The dynamic range overlapped `0xFF000000-0xFFFFFFFF`, which RFC 4291 Section 2.7.1 reserves for Solicited-Node multicast addresses.

RFC 10028 updates RFC 3307 Section 4.3 by replacing those static text allocations with a dedicated IANA registry partitioning the 32-bit dynamic group ID space cleanly.

## 2. Updated Dynamic Multicast Group ID Allocations (Section 3)

The new IANA **"Dynamic Multicast Group IDs"** registry (within the `"IPv6 Multicast Address Space"` registry group) is populated as follows:

| 32-bit Group ID Range   | Description                                                                                  | Reference                              |
| ----------------------- | -------------------------------------------------------------------------------------------- | -------------------------------------- |
| `0x80000000-0x8FFFFFFF` | MADCAP (reduced from prior `0x80000000-0xFFFFFFFF`)                                          | RFC 2730 (protocol), RFC 10028 (range) |
| `0x90000000-0xEFFFFFFF` | Unassigned (reserved for future dynamic allocation protocols)                                | --                                     |
| `0xF0000000-0xFCFFFFFF` | Host allocation of Source-Specific Multicast (SSM) group addresses                           | RFC 10028                              |
| `0xFD000000-0xFDFFFFFF` | Reserved for Private Use (e.g., manual allocation in isolated deployments, RFC 8126 Sec 4.1) | RFC 10028                              |
| `0xFE000000-0xFEFFFFFF` | Reserved for Experimental Use (open Internet experiments permitted, RFC 8126 Sec 4.2)        | RFC 10028                              |
| `0xFF000000-0xFFFFFFFF` | Solicited-Node multicast addresses                                                           | RFC 4291, Section 2.7.1                |

## 3. Source-Specific Multicast (SSM) Considerations (Section 2)

In SSM (RFC 4607), receivers subscribe to a channel `(S, G)` and accept packets for group `G` only from source `S`. Multiple hosts can therefore independently pick group IDs from `0xF0000000-0xFCFFFFFF` without inter-host coordination while keeping traffic directed only to subscribed receivers (RFC 8815 Section 3.2.2). Because SSM is not universally deployed, RFC 10028 carves out this explicit SSM host-allocation range while leaving `0x90000000-0xEFFFFFFF` unassigned for future zero-configuration Any-Source or other dynamic allocation protocols.

## 4. Operational and Security Considerations (Sections 4-5)

- **MADCAP Implementations:** Existing MADCAP implementations should be updated to allocate strictly within `0x80000000-0x8FFFFFFF` (or operate only in isolated networks without other dynamic IPv6 multicast allocation protocols).
- **Experimental Scope:** There are no scope restrictions on the `0xFE000000-0xFEFFFFFF` Experimental Use block; new dynamic allocation protocols may experiment over the open Internet.
- **Security:** Inherits the security considerations of RFC 3307 and RFC 2908 with no new protocol-level attack surfaces introduced.

## 5. IANA Registry Rules (Section 6)

- **New Registry:** `"Dynamic Multicast Group IDs"` under `"IPv6 Multicast Address Space"`.
  - **Registration Policy:** **Standards Action** (RFC 8126).
  - **Fields:** `Range` (32-bit hex within `0x80000000` to `0xFFFFFFFF`), `Description`, `Reference`.
  - **Registry References:** Lists both RFC 3307 and RFC 10028.
- **Updated Registry Entry:** In `"Unicast-based (Including SSM) Multicast Group IDs"`, entry `FF3X:0:0:0:0:0:8000:0-FF3X:0:0:0:0:0:FFFF:FFFF` is updated to state that dynamic assignment follows the protocols in `"Dynamic Multicast Group IDs"` and references RFC 10028.

## 6. Implementation Checklist

1. Restrict MADCAP servers/clients to `0x80000000-0x8FFFFFFF` and never allocate in `0xFF000000-0xFFFFFFFF` (Solicited-Node).
2. Allocate uncoordinated host SSM group IDs from `0xF0000000-0xFCFFFFFF`.
3. Use `0xFD000000-0xFDFFFFFF` for private/manual isolated allocations and `0xFE000000-0xFEFFFFFF` for experimental dynamic allocation prototypes.
