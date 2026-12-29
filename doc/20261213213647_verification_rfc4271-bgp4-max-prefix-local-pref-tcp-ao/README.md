# RFC 4271 BGP-4 Verification: Maximum-Prefix Bounds, LOCAL_PREF Tiers, TCP-AO

Verification record for any BGP peering or edge-routing documentation and
automation in this fleet: three controls that decide whether a session
fails closed or takes the whole table down with it — a per-peer
maximum-prefix bound, an explicit LOCAL_PREF policy (never the implicit
default), and authenticated TCP sessions (TCP-AO preferred, TCP MD5 only
as a documented legacy fallback).

Filed for developing-today/code#25186 (batch 21513-b124, Track B
follow-up; refs #21513, #18437, #20785). Source supplement:
research-supplement-rfc4271-bgp4-path-vector-as-path-decision-process-21513-b124-v1.

## 1. Scope and method

In scope: every eBGP and iBGP session definition, route-policy template,
and peering runbook in the repo (router configs, Terraform/Ansible/Nix
renderings of them, and prose runbooks that operators copy from). For
each session found, record: peer AS, address family, the three controls
below (present / absent / not-applicable with reason), and the evidence
(file + line or rendered-config excerpt). A session with no artefact in
the repo is recorded as "no artefact — nothing to verify", which is a
completed audit result, not a gap in this record.

## 2. Maximum-prefix bound (per peer, per address family)

RFC 4271 §6.7 lets a speaker tear a session down when a peer exceeds a
configured ceiling; every implementation exposes this as
maximum-prefix / maximum-routes. Rules:

- [ ] Every eBGP session has an explicit bound, set per address family —
      a single global number copied across peers is a finding: the
      right bound tracks what that peer legitimately originates
      (a transit peer and a leaf peer differ by orders of magnitude).
- [ ] The bound is set from evidence: current accepted count for that
      peer plus headroom (a documented percentage or an IRR/RPKI-derived
      expected count), and the derivation is written next to the number.
      A bound of 0 / unlimited, or a round number with no derivation,
      is a finding.
- [ ] The exceed action is explicit: session teardown (hard) is the
      default for untrusted peers; warning-only thresholds, where used,
      are set below the hard bound and named as warnings, not silently
      substituted for it.
- [ ] Restart behaviour after a max-prefix teardown is explicit
      (manual restart vs timed restart with backoff). An immediate
      automatic restart loop against a peer still over the bound is a
      finding: it converts a leak into a flap storm.
- [ ] iBGP sessions are bounded too, or the exemption is justified in
      writing (full-table iBGP between own route reflectors is the
      legitimate case; "internal, therefore trusted" alone is not).

## 3. LOCAL_PREF policy tiers

LOCAL_PREF (RFC 4271 §5.1.5) is the first tie-break after weight in the
decision process (§9.1.2.2) and is carried only inside an AS. The failure
mode is the implicit default (usually 100) applying unevenly, so egress
choice depends on which router learned a route first.

- [ ] Every inbound eBGP policy assigns LOCAL_PREF explicitly; no session
      relies on the vendor default. The assignment is in the policy,
      not in an operator note.
- [ ] Tiers are named and few: e.g. customer > peer > transit (the
      classic Gao–Rexford valley-free preference), each tier one value,
      values documented in one table that every policy references.
      Per-peer ad-hoc values outside the tier table are a finding.
- [ ] LOCAL_PREF is never accepted from, or leaked to, an external peer:
      inbound policies strip/overwrite it, outbound eBGP policies do
      not send it (implementations must not, per §5.1.5 — verify the
      template does not re-add it via a generic community/policy pass).
- [ ] MED is only compared within the neighbouring AS unless
      deterministic-MED / always-compare-MED is set consistently on
      every router in the AS; mixed settings are a finding (they make
      the decision process order-dependent and can loop).
- [ ] Any policy that changes a tier value documents the traffic shift
      it intends; a tier change with no stated intent is treated as a
      typo until proven otherwise.

## 4. Session authentication: TCP-AO over MD5

RFC 2385 TCP MD5 is obsolete cryptography (a keyed MD5 with known
weaknesses, no key agility, no algorithm agility). RFC 5925 TCP-AO is
its replacement: stronger MACs, key derivation, and coordinated key
rollover via MKTs.

- [ ] Every external session is authenticated. An unauthenticated eBGP
      session is a critical finding (session reset / injection is then
      available to anyone on path).
- [ ] New sessions use TCP-AO. MD5 appears only as a documented legacy
      exception naming the peer/platform constraint and an expiry or
      migration trigger — "the peer asked for MD5" without a date is
      not an exception, it is the finding.
- [ ] Keys are referenced by name/ID from the secrets store, never
      literal in a config or runbook in this repo (name only; a literal
      key in an artefact is a security finding on sight).
- [ ] AO key rollover is rehearsed in the runbook: add new MKT, verify
      both sides accept, retire old MKT. A rollover procedure that
      requires a session bounce is documented as such, with the
      maintenance window it needs.
- [ ] GTSM (RFC 5082, TTL/hop-limit 255 check) is enabled for directly
      connected eBGP peers as defence in depth, or its absence is
      justified (multi-hop eBGP is the legitimate case).

## 5. Decision-process spot checks

Beyond the three controls, verify the surrounding policy does not undo
them: AS_PATH loop detection left enabled (§9.3 — never accept own AS),
route-flap damping either absent or set to current operator guidance
(aggressive damping is itself an availability finding), and
default-route handling explicit (a learned default is never silently
preferred over the tier policy in §3).

## 6. Findings format and acceptance

Per session, one line: `peer / AFI / max-prefix (value, derivation) /
LOCAL_PREF tier / auth (AO|MD5-exception|none) / verdict (pass|finding)`.
Findings are filed as focused issues, one per peer or per shared
template defect — never fixed by silently editing a live config from
this audit.

- [ ] Every in-scope session artefact inventoried, or "no artefact"
      recorded.
- [ ] Each session scored against §§2–4 with evidence, not assertion.
- [ ] Every MD5 session carries a dated legacy exception or a finding.
- [ ] Tier table exists in exactly one place and policies reference it.
