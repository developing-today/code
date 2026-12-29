# Research Supplement: IETF RFC 3888 -- Message Tracking Model and Requirements

- **Batch / Cells**: `21513-b639` (Track E: `E844-E846`)
- **Primary Source**: T. Hansen, _Message Tracking Model and Requirements_, IETF RFC 3888 (Informational, September 2004, DOI `10.17487/RFC3888`) -- https://www.rfc-editor.org/info/rfc3888/
- **Companion Suite**: RFC 3885 (`MTRK` ESMTP extension), RFC 3886 (`message/tracking-status`), RFC 3887 (`MTQP`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Architectural Entities

RFC 3888 establishes the shared vocabulary and entity boundaries for the IETF Message Tracking Protocol (`msgtrk`) working group:

- **Originating Mail User Agent (MUA)**: Composes and submits a message.
- **Message Transfer Agent (MTA)**: Accepts a message and forwards it toward its destination (categorized as _Intermediate MTA_ for relay hops and _Final MTA_ for local delivery and final DSN generation).
- **Tracking User Agent (TUA)**: Initiates message-status queries on behalf of an originator or authorized delegate (may be integrated into the MUA).
- **Tracking Server**: Repository of per-hop message traversal status exposed to TUAs (typically co-located with or fed by an MTA).

## 2. Enabling and Request Interaction Models

RFC 3888 separates _how tracking is enabled_ from _how tracking status is requested_:

1. **Enabling Models**:
   - **Passive Enabling**: Tracking is on by default without explicit MUA-to-MSA opt-in at submission.
   - **Active Enabling**: MUA and MSA exchange explicit tracking parameters (unique message ID and authenticator) at submission (realized by RFC 3885 `MTRK`).
2. **Request Models**:
   - **Passive Request**: Requires active enabling to arrange push notifications of status changes.
   - **Active Request**: The TUA actively queries the MSA, intermediate/final MTAs, or a third party for current status (realized by RFC 3887 `MTQP`, compatible with either passive or active enabling).
3. **Hop Traversal**: Supports both **server chaining** (Tracking Server queries downstream MTAs on the TUA's behalf) and **referrals** (returning next-hop tracking coordinates to the TUA).

## 3. Core Normative Requirements

RFC 3888 Section 4 mandates the following design constraints for the suite:

- **Unique identification**: Every tracked message MUST carry unique identification across hops.
- **Originator-only access & delegation**: Tracking MUST be restricted to the message originator (or an explicitly authorized delegate, ideally with per-message delegation), and a TUA MUST prove authorization before receiving status data.
- **Privacy across mailing lists**: Tracking MUST NOT leak membership lists through list expansion; status terminates at an `expanded` result without exposing expanded recipients.
- **Deployment pragmatism**: Solutions MUST be easy to deploy, SHOULD extend existing protocols/infrastructure (ESMTP + DSN-like status format), and SHOULD keep implementation cost low.

## 4. Verification Checklist

- Confirm end-to-end alignment across RFC 3885 (active enabling), RFC 3886 (status payload), RFC 3887 (active query), and RFC 3888 (security/privacy invariants).
- Verify mailing-list exploders terminate tracking with `expanded` status and never disclose downstream subscriber addresses.
