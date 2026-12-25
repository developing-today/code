# Research Supplement: RFC 9268 -- IPv6 Minimum Path MTU Hop-by-Hop Option

- **Batch / Cell**: `21513-b419` / Track B (`B556-B558`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [RFC 9268: IPv6 Minimum Path MTU Hop-by-Hop Option (R. Hinden, G. Fairhurst, August 2022, Experimental)](https://www.rfc-editor.org/info/rfc9268/)

## 1. Protocol Purpose

RFC 9268 specifies an Experimental IPv6 Hop-by-Hop Option (MinPMTU HBH Option) that records the minimum link MTU encountered along the forward unicast path from source to destination, and communicates that recorded value back to the source via a return Path MTU (`Rtn-PMTU`) field. Unlike iterative ICMPv6 Packet Too Big or blind probe searches, this mechanism can complete Path MTU discovery in a single round-trip time across multi-hop paths with progressively smaller link MTUs.

## 2. Option Fields and Transport Interaction

- **Forward Recording (`Min-PMTU`)**: Supporting routers along the forward path compare their outgoing link MTU against the carried `Min-PMTU` field and lower it when their link MTU is smaller. Routers that do not support the option ignore it per IPv6 Hop-by-Hop processing rules, meaning the reported value might not reflect every hop.
- **Return Signaling (`Rtn-PMTU` and `R`-Flag)**: The source sets the 1-bit `R`-Flag to request that the destination echo the received `Min-PMTU` back as `Rtn-PMTU` in a return packet carrying the option.
- **Integration with PLPMTUD / DPLPMTUD**:
  - Designed to inform Packetization Layer Path MTU Discovery (RFC 4821 / RFC 8899 / RFC 9000) rather than blindly overriding transport packet sizing.
  - Upper-layer protocols should prefer sending the option on probe packets without application data so that if an intermediate router drops packets containing the Hop-by-Hop Option, transport loss recovery does not need to retransmit application data.
  - If upper-layer packet validation fails on receipt, the receiver MUST discard the associated MinPMTU Option Data without processing.
  - A source host MUST ignore any `Rtn-PMTU` value larger than the MTU configured for its outgoing link.

## 3. Security Considerations

RFC 9268 highlights two primary risks if an endpoint trusts unauthenticated or forged MinPMTU Option Data directly:

- **PMTU Inflation or Reduction Attacks**: Forged `Rtn-PMTU` values can either shrink the effective PMTU (degrading efficiency and forcing extra packets/fragments) or inflate it above the true path MTU (inducing a black hole per RFC 8899 until the next update).
- **Solicited Reflection / State Manipulation**: Forged incoming packets could trick a destination into attaching the option to return traffic; RFC 9268 recommends rate-limiting or restricting replies carrying the MinPMTU HBH Option to validated incoming flows.

## 4. Relevance to `developing-today/code`

RFC 9268 complements RFC 8899 (DPLPMTUD) in transport and networking stacks by showing how in-band path hints must be validated by the upper layer and never trusted blindly without probe confirmation.

## 5. Verification Checklist for Integrator

- Verify the RFC Editor URL resolves and matches RFC 9268.
- Confirm ASCII cleanliness and markdown formatting (`git diff --check`).
