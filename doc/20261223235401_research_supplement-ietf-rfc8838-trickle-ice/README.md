# Research Supplement: IETF RFC 8838 -- Trickle ICE

- **Track / Cells**: Track C (`C802-C804`)
- **Batch**: `21513-b606` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - IETF RFC 8838 (January 2021, Standards Track): _Trickle ICE: Incremental Provisioning of Candidates for the Interactive Connectivity Establishment (ICE) Protocol_: https://www.rfc-editor.org/info/rfc8838/

## 1. Motivation and Core Mechanism

Standard ICE (RFC 8445) requires an agent to finish gathering all local candidates (host, STUN server-reflexive, and TURN relayed) before transmitting its initial ICE description, which can introduce noticeable session setup latency. RFC 8838 defines **Trickle ICE**, a supplementary mode of operation in which candidates are exchanged incrementally as they are discovered, allowing candidate gathering and STUN connectivity checks to run in parallel.

RFC 8838 registers the `trickle` ICE option (`ice-options:trickle` in SDP) to indicate support for incremental candidate provisioning.

## 2. Discovery, Half Trickle, and Session Lifecycle

1. **Determining support**: Using protocols SHOULD either provide a capabilities discovery mechanism prior to session initiation (e.g., XMPP Service Discovery) or mandate Trickle ICE support so agents can assume it. When support is unknown beforehand, an initiating agent can use **half trickle** (sending a complete initial candidate set while advertising `trickle`) and switch to **full trickle** once both parties confirm support.
2. **Session binding**: Using protocols MUST provide a mechanism for both parties to identify and agree on the active ICE session so that trickled candidates and end-of-candidates signals are associated with the correct ICE generation (especially across ICE restarts).
3. **End-of-candidates completion conditions**: Because candidate checklists grow dynamically during trickling, a Trickle ICE agent adds two conditions before declaring checklist failure/completion:
   - All local candidate gathering has completed and no further local candidates are expected; and
   - The remote agent has signaled an explicit `end-of-candidates` indication for that checklist (Section 13), identifying the specific ICE session to which it applies.
4. **ICE restarts**: Once Trickle ICE support has been confirmed for a session, agents may assume support persists across subsequent ICE restarts and use full trickle immediately.

## 3. Privacy and Interoperability Considerations

- **Host-address privacy**: When revealing local host IP addresses is a privacy concern (see RFC 8828 and RFC 8445 Section 19), Trickle ICE enables an agent to send an initial ICE description containing zero candidates and then trickle only non-host (e.g., relayed) candidates.
- **Protocol-agnostic core**: RFC 8838 defines the core Trickle ICE state machine independently of any single signaling transport; specific bindings (such as SIP/SDP `end-of-candidates` attribute and `trickle-ice` option tag, or XMPP Jingle) are layered on top.
