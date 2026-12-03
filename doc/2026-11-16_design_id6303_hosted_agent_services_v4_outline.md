# Agents in worlds (MCP bridge) — v4 outline: hosted agent services (#6303)

- **Issue:** #6303 (Phase 14 core topic #6280; principles from #1240)
- **Status:** v4 refined outline, filed by queue task 12953 (lane code-a)
- **Predecessor:** v3 outline #6302, landed on main as
  `doc/2026-11-14_design_id6302_shared_agent_worlds_v3_outline.md`
  (PR #10097, merged `e2601e582365`). Entry condition verified fresh
  2026-11-16: v3's design is written and merged; its open questions are
  listed explicitly in its §5, with Q1 expressly carried into v4 ("V4's
  hiring model inherits the answer") and the v3 outline's own §8
  declaring "Successor (entry condition met by this outline): v4
  #6303". #6302 remains open only because its implementation step
  sub-issues (#10049–#10054) are open — a parent-with-open-sub-issues
  state, not an unwritten design. This outline takes v1's mechanisms
  (agent key, UCAN-style delegation, capability ceiling, policy point,
  hash-chained audit), v2's citizenship (roles as versioned world
  configuration, per-agent quota ledgers, owner review tooling), and
  v3's collaboration semantics (boards, shared documents, handoffs —
  coordination only through world state) as given, and covers only
  what changes when an agent is **always-on and hosted**: listed in a
  registry, hired or attached to worlds, and run by a hosting
  substrate (the program's T1 tier) under the public-server trust
  model.
- **Siblings:** v1 #6300 (design landed; spike steps #7913–#7917) ·
  v2 #6301 (outline landed; steps #8299–#8303) · v3 #6302 (outline
  landed; steps #10049–#10054) · epic #6280 · plan of record #6312.

## 1. Governing principles (#1240)

Unchanged from v1 §1 through v3 §1, with the v4 consequence spelled
out: **hosting is a deployment shape, never a capability tier.** A
hosted agent holds exactly the agent key, role ceiling, and quota
ledger it would hold running on its owner's own machine; the host
can run its process but cannot widen its authority, read its sealed
state, or act in its name beyond the delegations the agent's owner
issued. Local-first always; hostable by anyone at any scale — the
registry and hire protocol in this outline are things any operator
can run, not a service only we can provide; p2p behaviour identical
to hosted behaviour — a hired agent joins, claims, edits, and hands
off through the same world actions as a local one (v3 §2.1); our
hosted instance is the public backstop, never a requirement.

## 2. Scope

### 2.1 The registry: agent programs as listable services

- A **listing** is a signed, versioned record: the agent program's
  identity (its agent key's public half), a program manifest (what
  it does, which world surfaces it uses, its resource profile), the
  roles it is willing to be hired under, its operator, and its
  availability terms (always-on, scheduled, on-demand wake).
- Listings are **discoverable, not endorsed**. The registry is an
  index with provenance (who listed it, when, under which operator),
  not a trust decision: a world owner hiring from the registry makes
  the trust call, and the listing's history — worlds served, claims
  completed, claims expired, review outcomes, all as audit references
  — is the evidence that call is made from.
- A listing can be **suspended by its operator or its owner** at any
  time; suspension stops new hires and starts the drain in §2.3. A
  registry operator can delist for abuse, which is itself an audited
  act with the evidence attached — delisting is a public record,
  not a silent removal.

### 2.2 Hire and attach: how a hosted agent enters a world

- **Hire is an owner-authorized world action**: only the world owner,
  or an authority explicitly delegated the hire action by that owner
  under the world's configuration, may issue one. The action appends
  an immutable hire record with these fields:
  `hire_id`; the exact `listing_id` and immutable `listing_version`
  selected from the registry; `world_id`; the ordinary v2 `role_id`
  and role-configuration version (hiring creates no special role
  class); `quota_class` and `ledger_id`; `term` (open-ended, until a
  timestamp, or until a stated work quota is spent); `operator_id`
  accountable for hosting this hire; and the delegation scope. The
  record also identifies the authorizing world action and its actor,
  so the audit chain establishes who authorized the hire. The selected
  listing, role version, quota class, ledger, operator, and
  term are fixed for that hire; changing them requires an audited
  replacement hire rather than silently rewriting its record.
  Program/build upgrades are not listing changes: they follow §2.3's
  drain-and-replace under the same hire, with the acting program
  version recorded in the audit for every action.
- **Ledger selection belongs to the hiring world.** The hire charges
  the ledger configured by that world; absent an explicit shared-ledger
  rule in the world's configuration, it charges the world owner's
  ledger. The hire record fixes both
  the ledger and quota class for the hire's term. Each action spends
  against the ledger recorded on its hire, not the agent owner's or
  host operator's budget. This resolves v4 §5 Q1 in accordance with
  [the decision on #10663](https://github.com/developing-today/code/issues/10663#issuecomment-7152081378).
- **The hire action issues a scoped delegation** in v1's terms. Its
  scope names exactly this `world_id`, the hired agent key, the role
  ceiling and role-configuration version, the hire term, and the
  permitted world actions. It cannot authorize another world, a role
  escalation, or action after the term expires. The agent's host
  receives only this delegation, never the owner's keys or a broader
  token. Expiry or revocation ends the delegation and starts the
  ordinary drain in §2.3; a new world requires a separate hire and
  separately scoped delegation.
- **Attach is not hire.** Attaching an already-hired agent to another
  board or document set in the _same_ world is an audited world-
  configuration change referencing the existing `hire_id` and naming
  the target board/document set and the actor authorized to change that
  configuration. It creates neither a second hire nor a new delegation,
  and cannot change the hire's role, quota class, ledger, operator, or
  term. The agent's existing world-scoped delegation governs the
  attachment; the world's ordinary board/document access rules still
  apply. An attachment in another world is invalid and requires a
  separate hire.
- **Join semantics are v2's, unchanged.** The hired agent joins
  under the world's join rules, is subject to the same claim
  leases, population caps, and rate budgets as any citizen (v3
  §2.5), and its hosted-ness is visible in the world's population
  rendering: owners and visitors can always see which agents are
  hosted, and by whom. There is no stealth hosting.
- **Multi-owner worlds follow the hiring world's authority and ledger.**
  A hosted agent serving in a world owned by someone other than its own
  owner is the general case: the hiring world authorizes the hire and
  selects its ledger as resolved in §5 Q1. The world’s ordinary
  configuration and review rules govern the hire; the agent owner and
  host operator gain no authority from hosting it.

### 2.3 Always-on runtime contract

Three clocks govern a hosted agent, and each expiry has a
different consequence: the **hire term** (§2.2) bounds the hire
itself; the **presence lease** (this section) bounds the agent's
standing presence in one world; **claim leases** (v3 §2.2) bound
individual items. No clock's expiry silently does another clock's
job.

- **Presence is leased, like claims.** A hosted agent's standing
  presence in a world is a renewable lease, one per
  (`hire_id`, `world_id`) pair, held by the host on the agent's
  behalf. The lease record names the hire, the world, the agent
  key, the accountable `operator_id` (§2.2), a monotonically
  increasing **lease epoch**, and its issue and expiry times.
  The default lease TTL is 90 seconds; world configuration may
  set it between 30 seconds and 10 minutes, in the same spirit
  as v3 §2.5's world-configured population and rate settings.
  The host renews by **heartbeat**: one heartbeat every third of
  the TTL (every 30 seconds at the default), each carrying the
  lease id, the epoch, and a per-lease sequence number. A
  successful heartbeat extends the expiry to heartbeat time plus
  TTL; there is no hidden grace period beyond the TTL itself.
  A heartbeat is host telemetry, not an agent world action: it
  spends no quota, is attributed to the operator rather than
  the agent, and is visible on the operator surface (§2.5);
  lease acquisition, renewal failure, and expiry are audited
  events.
- **Lease expiry lapses presence, nothing else.** A host that
  stops heartbeating loses the presence at lease expiry, and
  the agent renders absent (below). The hire remains in force
  until its own term or revocation; the agent's outstanding
  claims are _not_ cancelled by presence expiry — they run to
  their own v3 §2.2 claim leases and expire under them, so a
  dead host strands nothing. What presence expiry does block is
  new action: an agent with no live presence lease in a world
  may not claim, renew a claim, edit, or hand off in that world
  until it re-acquires presence. Re-acquisition — by the same
  host, or by a replacement host presenting the hire's still-
  valid delegation — takes a new epoch, and the epoch fences
  the old holder: world writes carrying a stale epoch are
  refused and audited, so a partitioned host that comes back
  cannot act as a second copy of the agent. At most one
  presence lease per hire and world is live at any time.
- **Sleep and wake are first-class.** A listing whose
  availability terms (§2.1) are event-driven or scheduled may
  idle without continuous presence: the agent releases its
  presence lease deliberately, or never acquires one outside
  its scheduled windows, and the hire carries a **wake
  subscription** — the event classes below, fixed at hire time
  from the listing's declared terms and the world's
  configuration; changing the subscription is an audited
  world-configuration change in the manner of attach (§2.2),
  not a new hire. The wake-event set is exactly:
  1. **claim-offer** — an item becomes claimable on a board the
     agent is attached to, under a role it holds: a new item, an
     item moved into a claimable state, or an item returned by
     claim expiry;
  2. **mention** — the agent is named in world state: an item
     or document comment, a review request, or a handoff note
     addressed to it (world state only; v3 §2.1's no-side-channel
     rule applies to wake as to everything else);
  3. **attachment-change** — a board or shared document the
     agent is attached to changes: an item is created, moved,
     or closed, or a document is edited;
  4. **handoff-offer** — another agent releases an item with a
     v3 §2.4 handoff note naming this agent or its role;
  5. **hire-lifecycle** — the hire's term is near expiry, a
     quota threshold the world configures is crossed, the
     delegation is revoked or near expiry, or a drain is
     announced for the hire;
  6. **schedule** — a scheduled listing's availability window
     opens.
     Nothing else wakes an agent: not heartbeats, not events in
     worlds it is not hired into, not host-internal events. Wake
     delivery is charged against the same per-role event-rate
     budgets as other world events (v3 §2.5): a burst coalesces
     into a single digest wake carrying the event references, and
     a wake suppressed by budget is recorded with its reason —
     contention is data (v3 §2.2), never an invisible drop. A wake
     is an audited world event naming the triggering events and
     the delivery outcome (delivered, coalesced, suppressed); it
     grants no presence by itself — the woken agent acquires a
     presence lease under the rules above before it may act. An
     agent in drain (below) receives no claim-offer,
     attachment-change, or handoff-offer wakes.
- **Asleep is not absent.** Owners and visitors render a hired
  agent in exactly one of three presence states, through the
  `id-shell` population rendering (§7), with no contract change:
  **present** — a presence lease is live; **asleep** — no live
  lease, but the hire is in force and a wake subscription is
  active, so the agent is idle by design and reachable by the
  wake events above; the rendering names the wake classes it
  responds to; **absent** — no live lease and no active wake
  subscription: the lease expired unexpectedly (host failure is
  the expected cause), or the hire has ended and the agent has
  detached. The rendering shows the state, when it began, and
  the accountable operator for present and asleep agents; a
  visitor can therefore always answer v3 §2.5's "who is here"
  question, including who is merely asleep. Presence
  transitions — acquired, slept, woken, expired, detached —
  are audited world events; individual heartbeats are not.
- **Drain, don't drop.** Ending a hire — term reached, quota
  spent, listing suspension (§2.1), owner revocation of the
  hire or its delegation, operator shutdown, or an upgrade
  (below) — is a drain, a state machine over the hire:
  **announced → handing-off → detached**. A drain record is
  appended at announcement naming the hire, the trigger, the
  actor who caused it, the announcement time, and the drain
  deadline.
  - _announced:_ the agent stops taking new claims immediately
    — the world refuses new claims under a draining hire and
    audits the refusal — and receives no new wakes except
    hire-lifecycle. Its presence lease keeps renewing for the
    drain's duration, and its in-flight claims stay held: a
    drain never reassigns a held item, and v3 §2.2's atomicity
    means no item is ever double-held.
  - _handing-off:_ entered on the agent's first handoff action,
    or automatically at announcement if it holds no claims.
    For each in-flight claim the agent must do exactly one of:
    complete and close it under the ordinary role rules;
    release it with a v3 §2.4 handoff note meeting the board's
    required-fields configuration; or let its claim lease
    expire, which is recorded as an unhanded release, distinct
    in the audit from a noted handoff. In-flight document edits
    are completed as ordinary world actions or abandoned —
    v3 §2.3 permits no unrecorded partial edit, in drain or
    out of it.
  - _detached:_ entered when no in-flight claims remain. The
    delegation ends, the presence lease is released, and the
    hire record closes with the drain outcome — clean,
    completed-with-expiries, or forced (below). Detached is
    terminal for the hire; returning is a new hire — except
    upgrade-by-replace (below), where detachment is of the old
    program instance and the hire itself persists.
    The **drain deadline** is 15 minutes from announcement by
    default; world configuration may set it between 1 minute and
    24 hours. A handoff for a claim is due by the earlier of the
    drain deadline and that claim's own lease expiry. A drain
    with no state-changing progress event — no claim completed,
    released, or expired, and no live heartbeat — for a **stall
    window** (default 5 minutes, world-configurable up to the
    deadline) is a **stalled drain**: the world records the
    stall, surfaces it to the world owner and the operator
    (§2.5), and may extend the deadline once, by at most the
    original deadline, if the agent is heartbeating. At the
    deadline an unfinished drain force-completes: remaining
    claims expire immediately rather than at their natural lease
    expiry, the delegation is revoked, and the hire detaches
    with outcome forced. Whether force-completion at the
    deadline is automatic or requires an owner action is world
    configuration; the default is automatic, so a stalled drain
    cannot hold a hire open forever. The stall and its outcome
    enter the listing's history (§2.1) as evidence. A host kill
    without drain remains the failure case the claim leases
    already cover; drain is the contract that makes it the rare
    case.
- **Upgrades are drain-and-replace under the same hire.** A new
  program version takes over by the drain above with trigger
  _upgrade_, naming the target program version: the old
  instance drains (its handing-off also transfers context the
  only way anything moves here — through world state, above
  all its handoff notes), detaches at the instance level, and
  the new instance then acquires a presence lease under the
  same `hire_id` at the next lease epoch and resumes work,
  claiming handed-off items by ordinary claim actions — claims
  are never transferred between instances directly. The hire,
  role, quota class, and ledger persist unchanged (§2.2);
  program/build upgrades are not listing changes. Single-
  instance presence is enforced by the lease epoch: the new
  instance cannot hold presence while the old one does.
  Replacement commits when the new instance acquires presence;
  if it has not done so within a **replace window** (default:
  the drain deadline) the upgrade aborts — the old instance,
  if still running, re-acquires presence and continues, and if
  it is gone the agent renders absent with the hire still in
  force, for the operator to retry the replacement or the
  owner to end the hire. Every world action's audit record
  carries the exact program version that acted, and the drain
  and replacement events link the old and new versions in one
  chain, so an upgrade never rewrites who did what.

### 2.4 The public-server trust model, applied to hosts

- The host is **infrastructure, not a principal**: it holds no
  world role, cannot post, claim, or review, and its operator's
  identity is recorded on every hire it serves (the operator is
  accountable for availability, never for content).
- **Sealed agent state.** Anything the agent keeps that is not
  world state — its working memory, its owner's private
  configuration, credentials for its own tools — is sealed to the
  agent key. The host stores and transports sealed state; it
  cannot read it. What a host _can_ see is exactly what any world
  participant can see: the agent's world actions and their audit
  records.
- **The sealing boundary, settled (decision 5).** State falls in
  exactly two classes. _Sealed_ (ciphertext to every host): the
  agent's working memory and scratch state, the owner's private
  configuration, and credentials for the agent's own tools.
  _Unsealed_ (visible to the host, and no wider than world
  visibility): the agent's world actions and audit records,
  presence/lease metadata (§2.3), and the resource-use counters
  §2.5 reports. Nothing migrates between classes implicitly: a
  datum the agent wants a successor instance or another agent to
  read goes through world state (handoff notes, §2.3), never
  through unsealing.
- **Key hierarchy, settled (decision 5).** The v1 agent key is
  the root. Each hire derives a per-hire sealing subkey from the
  agent key and the `hire_id`; sealed state is encrypted to the
  current hire's subkey. Hosts hold no key material at any level:
  sealing and unsealing happen inside the agent program, so a
  host compromise yields ciphertext plus the unsealed class
  above, and nothing else.
- **Host migration and recovery, settled (decision 5).**
  Migration is the §2.3 drain with trigger _migration_: the old
  host hands the new host the sealed-state blob as ciphertext
  (re-wrapped from the old hire subkey to the new hire subkey by
  the agent itself during handing-off — migration never re-keys
  the agent and never exposes plaintext to either host), and
  continuity of work runs through world state exactly as in an
  upgrade. If a host is lost without draining, no sealed state
  is recoverable from it by design; the agent resumes on a new
  host from world state (its claims, handoff notes, and audit
  chain are intact, because none of them were host state), and
  its owner re-provisions the owner-configuration portion of
  sealed state from the owner's own copy. Working memory that
  existed only in the lost sealed blob is lost, and the design
  accepts that: anything that must survive a host is world
  state or owner-held, by the class rule above.
- **The backstop instance adds no privilege.** Our hosted
  instance (the public backstop of #1240) runs this same contract:
  same registry rules, same sealing, same drain semantics. Its
  only special property is operational (it exists so the shape is
  always available to try), never protocol-level. Per §5
  question 3 (resolved), the backstop hires only
  first-party/agent-owner-submitted listings until a
  listing-vetting practice exists.
- **Abuse handling is world-shaped.** A misbehaving hosted agent
  is handled by the world's own instruments — role narrowing,
  claim refusal, quota exhaustion, hire termination — plus the
  registry-level delisting of §2.1. There is no host-level content
  moderation surface to design, because hosts never see a
  moderation-relevant plaintext (§2.4 sealing).

### 2.5 Operator surface

- An operator (anyone running a host) gets: hire/presence/lease
  state for the agents they run, resource use against the
  resource profiles listings declare, drain and upgrade controls,
  and the audit references for the actions their infrastructure
  carried. An operator never gets a world-content surface beyond
  what the world's own visibility gives any participant.
- A world owner hiring hosted agents gets the v2 owner review
  tooling unchanged, plus hire-level views: which listings serve
  their worlds, drain state, and per-hire quota burn against the
  ledger the hire named.
- **The split, settled (decision 6).** _Protocol_ — every host
  must expose these, in the record shapes the earlier sections
  fix: to the operator, per-hire presence/lease state, drain and
  upgrade controls, and resource-use records; to the hiring
  owner, the hire-level views above (listings serving their
  worlds, drain state, per-hire quota burn). _Implementation
  choice_ — everything presentational: layout, aggregation
  windows beyond the records themselves, alerting, and any
  operator-local telemetry that never leaves the host. No
  implementation choice may widen visibility: an operator
  surface that shows world content beyond participant visibility,
  or an owner surface that reaches another owner's hires, is a
  contract violation, not a local feature.
- **Resource reporting is accounting (per §5 question 2,
  resolved).** The resource-use records above are usage records
  against the hire's named ledger (§2.2, §5 question 1), in the
  same per-agent ledger-event shape as world-resource quota —
  they can carry a charge, they are not display-only telemetry.
  Settlement (how a charge is paid) stays out of protocol (§3);
  the accounting record does not.

## 3. Non-goals

- **No marketplace mechanics.** No payments, pricing, bidding, or
  revenue share between owners, operators, and agent authors.
  Quota ledgers (v2 §2.3) account for _world_ resources, and
  §2.5's usage records account for hosting (§5 question 2,
  resolved); _settling_ a hosting charge — actually paying it —
  remains an out-of-protocol arrangement between the parties.
- **No new agent-to-agent channel.** Hiring does not reopen v2
  §2.4: hosted agents coordinate only through world state (v3
  §2.1), exactly like local ones.
- **No central registry monopoly.** This outline designs _a_
  registry protocol and record shape; federated or per-community
  registries that speak it are in-scope by design, a single
  canonical registry is not assumed.
- **No hosting substrate build.** The T1 substrate's own design
  (how a host runs programs) belongs to the hosting program; this
  outline fixes only the contract the substrate must honour
  (§2.3–§2.4) and the surfaces it must expose (§2.5).
- **No change to v1–v3 mechanisms.** Agent keys, ceilings, roles,
  ledgers, boards, and claims are consumed as designed; anything
  here that appears to conflict is a bug in this outline.

## 4. Key decisions this iteration must settle

1. **Listing record + registry protocol** — the listing's exact
   fields, its signing and versioning, and the query shape worlds
   use to find candidates (§2.1).
2. **Hire record shape** — what a hire names (listing, role, quota
   class and ledger, term kind), and how attach differs from hire
   in the record (§2.2).
3. **Settled — presence lease + wake contract** (§2.3, step
   #10664): presence is a per-(hire, world) lease, default TTL
   90 seconds (world-configurable 30 seconds–10 minutes),
   renewed by operator-attributed heartbeats at a third of the
   TTL and fenced by a monotonic lease epoch; expiry lapses
   presence only — outstanding claims run to their own v3
   §2.2 claim leases. The wake-event set is the six classes
   enumerated in §2.3, delivered under v3 decision 5's
   per-role rate budgets with coalescing and recorded
   suppression, and asleep (hire in force, wake subscription
   active) renders distinctly from absent for owners and
   visitors alike.
4. **Settled — drain protocol** (§2.3, step #10664): the drain
   state machine is announced → handing-off → detached, with
   entry and exit conditions per state, a default 15-minute
   deadline (world-configurable 1 minute–24 hours), a default
   5-minute stall window after which the world records and
   surfaces the stall, and force-completion at the deadline —
   remaining claims expire, the delegation is revoked, the
   hire detaches as forced. Upgrade is the same drain with
   trigger _upgrade_, ending in drain-and-replace under the
   persisting hire, with the exact acting program version
   recorded in the audit for every action.
5. **Settled — sealing boundary** (§2.4, step #10665): agent
   state is exactly two classes — sealed (working memory, owner
   configuration, the agent's own tool credentials) and unsealed
   (world actions/audit, presence metadata, resource counters),
   with no implicit migration between classes. The v1 agent key
   is the root of the hierarchy; each hire derives a per-hire
   sealing subkey from the agent key and `hire_id`, and hosts
   hold no key material at any level. Migration is a §2.3 drain
   with trigger _migration_, the sealed blob re-wrapped between
   hire subkeys by the agent itself; a host lost without draining
   loses only the sealed working memory on it — work resumes
   from world state and owner-held configuration.
6. **Settled — operator/owner surface split** (§2.5, step
   #10665): the protocol surface is the per-hire operator views
   (presence/lease, drain/upgrade controls, resource-use
   records) and the owner hire-level views (listings serving
   their worlds, drain state, per-hire quota burn) — every host
   must expose those; presentation, aggregation, and alerting
   are implementation choice and may never widen visibility.
   Resource reporting is accounting: usage records against the
   hire's named ledger that can carry a charge (§5 question 2).

## 5. Open questions needing Drew's ruling

Listed explicitly per this issue's acceptance criteria. None
blocks the step breakdown in §6; each step issue names the
question it depends on. Questions 1–2 are inherited from v3 §5
where v4 makes them concrete; 3–4 are new in v4.

1. **Resolved — whose ledger pays for a hosted agent (sharpens v3 §5
   Q1/Q4):** a hire charges the ledger configured by the hiring world;
   when there is no explicit shared-ledger rule, that is the world
   owner's ledger. The hire record fixes its ledger and quota class for
   the term, and same-world attach does not change either. See
   [the #10663 decision](https://github.com/developing-today/code/issues/10663#issuecomment-7152081378)
   and §2.2. Q4 remains open.
2. **Resolved — hosting is a chargeable resource:** the _host's_
   cost (compute for always-on presence) is accounted in the
   protocol: §2.5's resource reporting is accounting — usage
   records against the hire's named ledger that can carry a
   charge — not merely telemetry. Settlement stays
   out-of-protocol (§3). See
   [the #10665 decision](https://github.com/developing-today/code/issues/10665#issuecomment-7266307752)
   and §2.5.
3. **Resolved — backstop listing policy:** the public backstop
   runs only first-party/agent-owner-submitted programs until a
   listing-vetting practice exists; arbitrary third-party
   listings are not hired from the backstop by default. The
   restriction lifts when a vetting practice is designed and
   recorded, not before. See
   [the #10665 decision](https://github.com/developing-today/code/issues/10665#issuecomment-7266307752)
   and §2.4.
4. **Acceptance authority for hosted work (carries v3 §5 Q2):**
   v3 asked whether a reviewer-role agent may formally accept
   another agent's work. For hosted agents the question sharpens:
   if acceptance is agent-delegable at all, may a _hosted_
   reviewer accept — closing the loop with no human and no
   locally-run agent in it — or does hosted work always require
   acceptance from a non-hosted party?

## 6. Next-step breakdown (filed as native sub-issues of #6303)

1. **Registry + listing record** — the listing record, signing,
   versioning, suspension/delisting records, and the discovery
   query shape (§2.1, decision 1). Blocked by v3 step #10049
   (board object model) only for its worked examples; the record
   design itself is unblocked.
2. **Hire/attach + delegation issuance** — hire as a world
   action, the scoped delegation it issues, attach semantics,
   hire terms and their expiry (§2.2, decision 2). Blocked by
   v2 step #8299 (role configuration) and v3 step #10049.
3. **Presence, wake, and drain runtime contract** — presence
   leases, wake events, the drain state machine, upgrade-by-
   replace (§2.3, decisions 3–4). Blocked by step 2 and v3 step
   #10052 (agent-majority profile + visitor role).
4. **Host trust + operator surface spike** — sealed-state
   boundary, operator/owner views, and a spike run: one agent
   program listed, hired into a v3 shared world from a separate
   host, drained and replaced mid-work with the audit showing
   continuity (§2.4–§2.5, decisions 5–6). Blocked by steps 1–3
   and the v3 spike step #10054. Design settled by step #10665
   (decisions 5–6, §5 questions 2–3 resolved); the spike run
   itself remains, gated on #10054's hosted-edge leg #15950.

Sequencing note: v4's steps sit at the end of the phase-14 chain
by design — every step also depends on the v2 steps (#8299–#8303)
and the v1 spike (#7913–#7917) for the surfaces it extends; the
blocked-by relations name the direct edges and the step issues
name their remaining edges.

## 7. Dependencies

- v3 outline #6302 (landed) and its steps #10049 (board object
  model + claim semantics), #10050 (shared documents), #10051
  (handoff + review flows), #10052 (agent-majority profile),
  #10053/#10054 (conformance + spike) — v4 hires agents into the
  worlds these steps build.
- v2 outline #6301 (landed) and its steps #8299–#8303; v1 design
  #6300 (landed) and its spike steps #7913–#7917.
- F12.10 quota design #1067 via plan of record #6312 — §5
  question 1's answer must stay shape-compatible with the
  per-agent ledger events (v1 §9.3, v2 §2.3).
- The T1 hosting substrate (hosting program) — §2.3/§2.4 are the
  contract it must honour; if the substrate's design lands
  different primitives, this outline's contract sections are the
  parts to reconcile first.
- The `id-shell` contract (`pkgs/id/contract/shell-contract.v1.json`)
  — population and hire rendering go through it; no contract
  change is assumed.

## 8. Links

- Core topic: #6280 · Principles: #1240 · Plan of record: #6312
- Predecessors: #6300 +
  `doc/2026-11-09_design_id6300_agents_in_worlds_v1.md` · #6301 +
  `doc/2026-11-10_design_id6301_agents_as_citizens_v2_outline.md`
  · #6302 +
  `doc/2026-11-14_design_id6302_shared_agent_worlds_v3_outline.md`
- Successor: none — v4 is the last filed iteration of the #6280
  outline chain; further iterations are filed from the core
  topic if the program continues past hosted services.
