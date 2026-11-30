# Design: one public URL for the pm-stack dashboard behind Cloudflare Access (#1182)

- **Date:** 2026-11-24
- **Status:** design only. Implementation is GATED: it does not start until Drew's explicit go is recorded on the source issue.
- **Issue:** [#1182](https://github.com/developing-today/code/issues/1182) — settled access model (Drew 2026-10-25), not yet implemented. This doc is the design record the issue's acceptance criteria call for.
- **Tracking / queue:** design-gaps audit [#13873](https://github.com/developing-today/code/issues/13873); queue task 21678 (slice 1).
- **Precedent:** kaneo.security.cab proves the pattern (pm-tunnel + its own auth); `pm-stack/README.md`, `pm-stack/PORTS.md`.

## 1. Problem + context (what breaks today, with evidence)

Drew's settled rule (2026-10-25): the aggregator may be public ONLY behind a password/auth gate (e.g. Cloudflare Access). Today the aggregator binds loopback+tailnet only, so his "single URL" works only on-tailnet. Kaneo already proves the public pattern (kaneo.security.cab via pm-tunnel + its own auth). The decision is made; the implementation for the aggregator was never filed. Evidence: issue body + #1046-era access decision (2026-10-25).

## 2. Goals and explicit non-goals

**Goals:** (a) a single public hostname (e.g. pm.security.cab) serving the dashboard via the existing pm-tunnel with Cloudflare Access in front (identity = Drew's Google SSO); (b) aggregator itself unchanged (still binds loopback+tailnet; tunnel reaches loopback); (c) documented auth model + break-glass (tailnet path unaffected).
**Non-goals:** no change to the aggregator's bind surface; no new identity provider (Google SSO only); no per-user ACLs beyond Drew in v1; implementation itself (gated on Drew's go).

## 3. Alternatives considered (with honest tradeoffs, including do-nothing)

- **Do nothing (tailnet-only forever):** Pro: zero new surface. Con: no off-tailnet URL; Drew's "single URL" request unmet. Rejected as the steady state, kept as the break-glass path.
- **Expose aggregator directly (no Access):** Pro: simplest. Con: violates the settled 2026-10-25 rule. Rejected outright.
- **Tailscale Serve/Funnel instead of pm-tunnel:** Pro: no Cloudflare dependency. Con: second mechanism to operate; kaneo precedent is pm-tunnel. Rejected — reuse the proven path.
- **Chosen: pm-tunnel hostname + Cloudflare Access (Google SSO), aggregator untouched.** Pro: matches kaneo precedent and the settled rule; tailnet path survives as break-glass. Con: depends on Cloudflare + tunnel liveness (documented as failure modes below).

## 4. Chosen approach — interfaces, data model, security/capability

- **Hostname:** e.g. `pm.security.cab` (final name confirmed at implementation; doc records the proposal). DNS → Cloudflare; Cloudflare Access policy: allow Drew's Google SSO identity only, deny all else; tunnel origin = existing pm-tunnel reaching the aggregator's loopback port.
- **Aggregator:** unchanged — binds loopback+tailnet only. The tunnel dials loopback; no new listen socket on the aggregator.
- **Auth model:** every off-tailnet request hits Access first (SSO login), then the tunnel, then the aggregator (which trusts the tunnel origin, not the end user). On-tailnet break-glass bypasses Access entirely and is unaffected by Access/tunnel outages.
- **Data model:** no new data; configuration is the Access policy (identity, session TTL) + tunnel route. Secrets: none new (SSO via Google; no service tokens in v1).
- **Failure modes:** (a) Access outage → off-tailnet denied, tailnet works; (b) tunnel down → off-tailnet 502, tailnet works; (c) aggregator down → both paths fail (same as today); (d) SSO misconfig (wrong identity) → self-lockout off-tailnet, tailnet break-glass recovers. Each mode is distinguishable from the dashboard URL's error surface (Access login page vs 502 vs connection refused).

## 5. Dependency-ordered build slices (each with acceptance)

- **S1 (this design): record hostname, Access policy, failure modes.** Acceptance: this doc exists, linked from #1182. DONE by this task.
- **S2 (GATED — needs Drew's go on #1182): tunnel route + Access policy.** Acceptance: URL serves the dashboard post-Access-login; rejects unauthenticated requests (verified from off-tailnet); aggregator still binds loopback+tailnet only; tailnet break-glass documented and verified.
- **S3 (follow-up): runbook + TTL/rotation notes.** Acceptance: break-glass procedure in `pm-stack/` docs; Access session TTL recorded.

## 6. Rollout + rollback

Rollout (post-go): create hostname + Access policy (deny-by-default, allow Drew), bring up tunnel route, verify off-tailnet allow/deny, document break-glass. Rollback: remove DNS/tunnel route (one change); off-tailnet goes dark, tailnet path never changed so it cannot regress. No migration.

## 7. Verification plan (how we prove it works)

- Design (now): 9-point readback of this doc from the #1182 link.
- Post-go (S2): from off-tailnet — unauthenticated request rejected (Access login/403); post-SSO request serves the dashboard; aggregator bind surface re-checked (loopback+tailnet only); tailnet URL still serves without Access.

## 8. Open questions (each with a named decider)

1. Final hostname (`pm.security.cab` vs alternative)? — **Decider: Drew** (at go-time).
2. Access session TTL + whether to add any second identity later? — **Decider: Drew**.
3. Go/no-go for S2 implementation? — **Decider: Drew, recorded explicitly on #1182** (gate; absence of a go = no implementation).

## 9. Record

This dated doc (`doc/2026-11-24_design_id1182_pm-public-url.md`) + source issue #1182 (link back from the issue) + queue task 21678 (complete on link + 9-point confirmation). Implementation is out of scope until Drew's go.
