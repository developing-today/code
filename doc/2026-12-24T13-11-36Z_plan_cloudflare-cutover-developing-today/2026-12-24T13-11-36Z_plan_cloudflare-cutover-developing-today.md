# Cutover plan — developing.today + developing-today.com to Cloudflare DNS

- **Status: PLAN ONLY.** Nothing in this record changes DNS. The
  nameserver flip executes only after Drew approves this plan.
- Prepared 2026-12-24 (plan preparation approved by Drew 2026-12-21;
  completion ordered 2026-12-24). Decision of record: the 2026-12-14
  PKI decision record — both domains move to Cloudflare; `pki.` is
  path-pinned and never redirects.
- All facts below were read live on 2026-12-24 between 12:47 and
  13:11 UTC from the Cloudflare API, DNS-over-HTTPS against the
  Porkbun delegation, and HTTPS probes. Raw evidence is in
  `supplements/inventory/`; plan outputs in `supplements/tofu/`;
  staged code in `supplements/staged-code/`.

## 1. State of play — most of the cutover is already done

The 2026-12-21 check found both Cloudflare zones empty. That is no
longer true: the `infra/cloudflare` root has since been written and
applied. What remains is the delegation flip and its post-flip
applies — plus one hazard (DNSSEC, §4) and one prerequisite (the
Porkbun API allowlist, §5) that gate it.

| Piece                | State (verified 2026-12-24)                                                                                                                                                                                                                                                                                                                                                                                  |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Cloudflare zones     | Both exist (created 2026-12-14), both `pending`, never activated. Assigned nameservers for **both**: `eva.ns.cloudflare.com`, `robert.ns.cloudflare.com`.                                                                                                                                                                                                                                                    |
| Zone IDs             | developing.today `8c2b73848a55fdda0291aabb9fd5d4f5`; developing-today.com `6b678e8383852b0c872e87539eea2f2c`; account `234b866b99ce2b142d7963d8d139cbfa`.                                                                                                                                                                                                                                                    |
| Records in zones     | developing.today: 6. developing-today.com: 20. Both match `infra/cloudflare` on main exactly (MX, SPF, GitHub Pages CNAMEs, challenge TXTs, proxied AAAA `100::` placeholders).                                                                                                                                                                                                                              |
| Redirect rulesets    | Live. .today: 1 catch-all rule. .com: 5 rules.                                                                                                                                                                                                                                                                                                                                                               |
| Zone settings        | `ssl = full`, `always_use_https = off`, `automatic_https_rewrites = off` on both — as the code declares.                                                                                                                                                                                                                                                                                                     |
| IaC drift            | **None.** Authoritative plan via `.github/workflows/tofu-cloudflare.yml`, run [51589809200](https://github.com/developing-today/code/actions/runs/51589809200) (mode=plan, production, remote R2 state), verdict `safe`: **37 no-op, 1 create, 0 destructive**. The single outstanding change is `cloudflare_r2_custom_domain.pki_primary`. Evidence: `supplements/tofu/tofu-plan-existing-root-summary.md`. |
| State backend        | `fleet-tofu-state` R2 bucket (created 2026-12-23); `infra/cloudflare/versions.tf` uses the S3-compatible backend on main.                                                                                                                                                                                                                                                                                    |
| R2                   | Bucket `pki-artifacts` exists (created 2026-12-24T05:15Z). Custom domains attached: **none** — the R2 custom domain cannot attach until the zone is active (§7).                                                                                                                                                                                                                                             |
| Registrar delegation | Still Porkbun on both domains: `curitiba` / `fortaleza` / `maceio` / `salvador.ns.porkbun.com`. Delegation NS TTL is 21600 (6 h) on both.                                                                                                                                                                                                                                                                    |

## 2. Authoritative inventory — live Porkbun side

Read via DNS-over-HTTPS (dns.google) against the live delegation;
this seat's plain `dig` returns synthetic proxy answers and was not
trusted. Raw: `supplements/inventory/doh-live-inventory.json`.

### Both domains (identical shape)

| Record           | Value                                                                                             | TTL |
| ---------------- | ------------------------------------------------------------------------------------------------- | --- |
| MX               | `10 monday.mxrouting.net`, `20 monday-relay.mxrouting.net`                                        | 600 |
| TXT (SPF)        | `v=spf1 include:mxlogin.com -all`                                                                 | 600 |
| Apex A           | Porkbun forwarder pool `207.207.210.23` / `.36` / `.50`, via wildcard ALIAS → `uixie.porkbun.com` | —   |
| DMARC (`_dmarc`) | **does not exist**                                                                                | —   |
| DKIM             | **no records found** on either domain                                                             | —   |

Mail authentication today is **SPF only**. MXroute is the mail host;
there is no DKIM signing record and no DMARC policy to preserve —
the flip must reproduce MX + SPF exactly (it does, §3), and nothing
else. Adding DMARC is an optional post-flip improvement (§8), not a
parity requirement.

### developing-today.com — real hosts under the wildcard

| Host                | Record                 | Target                           |
| ------------------- | ---------------------- | -------------------------------- |
| `news`              | CNAME                  | `dt.smol.pub`                    |
| `static`            | CNAME                  | `developing-today.github.io`     |
| `zettel`            | CNAME                  | `developing-today.github.io`     |
| `archive.zulip`     | CNAME                  | `developing-today.github.io`     |
| `pki`               | CNAME                  | `developing-today.github.io`     |
| `zettel` TXT        | GitHub Pages challenge | `cc887eecc305202ad8c44465de9d1a` |
| `archive.zulip` TXT | GitHub Pages challenge | `cc748fb6c3246405abb50cbdc1fa9b` |

Every other host on both domains — `www`, `mail`, `autoconfig`,
`autodiscover`, arbitrary names — is answered **only** by the
Porkbun wildcard forwarder. Verified live behaviour (curl,
2026-12-24):

- developing-today.com: **every** host → `307 https://news.developing-today.com/`
- developing.today: **every** host (incl. `pki`) → `307 http://developing-today.com[/path]` (query dropped)

### developing.today

No real hosts at all today: the entire domain is the forwarder.

## 3. Parity analysis — Cloudflare side vs live behaviour

The applied IaC reproduces the live behaviour for every named host,
with two deliberate exceptions (§6) and **one gap this plan fixes**:

- ✅ MX / SPF identical on both domains (TTL 600 both sides).
- ✅ .com CNAMEs and challenge TXTs identical.
- ✅ .com named-host redirects: `code`/`git` → the GitHub repo,
  `zk` → zettel, `zulip` → Zulip, `www` → news, apex → news+path.
- ✅ .today catch-all redirect to .com, `pki` carved out.
- ⚠️ **Gap — .com wildcard:** the Cloudflare zone has placeholders
  for `@ www code git zk zulip` and their `*.` children, but **no
  single-label wildcard**. Post-flip, `mail.`, `autoconfig.`,
  `autodiscover.` and every other .com host would return NXDOMAIN
  instead of today's 307 → news. Fixed by **Amendment 2** (§6):
  a `*` AAAA `100::` placeholder plus a catch-all redirect rule
  placed last, excluding every known host and the four `*.`
  sub-wildcards — the same single-label semantics as the Porkbun
  ALIAS. (`mail.` etc. are not used for mail transport — MX points
  at MXroute — so the user-visible stakes are low, but parity is
  parity.)
- Note on .today: it has a true `*` placeholder, so unknown .today
  hosts keep forwarder behaviour post-flip.

## 4. Critical path hazard — DNSSEC on developing.today

**developing.today has DNSSEC switched on at Porkbun**: a DS record
sits at the .today registry — key tag **2371**, algorithm 13, digest
type 2, digest
`5FD3CAC1D991FD6C4B783B8389B396EF252BD3C63F3B174142A41DBAA7C14374`.
Cloudflare's DNSSEC status is `disabled` on **both** zones, and
developing-today.com has **no** DS record (no hazard there).

Flipping developing.today's nameservers while Cloudflare serves no
matching DNSKEY/DS makes every validating resolver return SERVFAIL —
the domain goes dark for much of the internet even though the zone
contents are perfect. The flip therefore uses the standard
multi-signer rollover (RFC 8901 shape), sequenced in the runbook
(§7, phases 0–3):

1. Enable DNSSEC on the Cloudflare zone **before** the flip; take
   Cloudflare's DS parameters.
2. Add Cloudflare's DS at Porkbun **alongside** the existing DS.
3. Wait for registry propagation (≥ 24 h) before flipping.
4. Flip. Both DS records validate against their own signers
   throughout.
5. Remove the Porkbun DS only after the delegation TTL (6 h) has
   fully drained plus margin (phase 3), and record both DS sets in
   the flip log — a rollback after DS removal must restore the
   Porkbun DS and remove Cloudflare's (§7, rollback).

## 5. Prerequisite — Porkbun API key allowlist

The fleet's staged Porkbun API key pair is allow-listed for
**security.cab only**. Verified twice on 2026-12-24: `dns/retrieve`
for both domains returns `403 DOMAIN_NOT_ALLOWED` (raw responses:
`supplements/inventory/porkbun-api-records-*-error.json`).

**Before the flip, one of:**

- (preferred) add `developing.today` and `developing-today.com` to
  the API key's allowed domains at porkbun.com/account/api — a
  one-minute account action, owner: Drew or whoever holds the
  Porkbun account session; or
- run the nameserver and DS steps by hand in the Porkbun web UI
  (the runbook names the exact screens' operations; the switcher
  pair then serves as the record and the read-back checker).

The API endpoints the switcher uses were confirmed against
Porkbun's published mock API: `POST /domain/updateNs/{domain}`,
`POST /domain/getNs/{domain}`, `POST /dns/createDnssecRecord/{domain}`,
`POST /dns/getDnssecRecords/{domain}`,
`POST /dns/deleteDnssecRecord/{domain}/{keytag}`.

## 6. Code staged by this plan

All code is in `supplements/staged-code/` and lands via one flip PR
when Drew approves the plan. Nothing is applied by this plan.

### 6.1 The switcher pair — new root `infra/dns-cutover/`

The `cullenmcdermott/porkbun` provider (v0.3.0, latest; used by
`infra/dns`) exposes only `porkbun_dns_record` — **no nameserver
resource exists in any Porkbun provider** — so the pair is:

- `porkbun-ns/` — two `terraform_data` resources (one per domain)
  whose local-exec runs the checked-in `update_ns.py` (Porkbun API
  `updateNs`, then `getNs` poll-verification; strict CLI, named
  errors, credentials from the environment only). One variable is
  the whole switch: `-var target=cloudflare` flips, `-var
target=porkbun` rolls back. State is local; the Porkbun zone
  contents are never touched by this root.
- `cloudflare-gate/` — reads both zones and **fails its apply**
  until both report `status = "active"`. Every post-flip apply
  waits on this gate. Verified live 2026-12-24: its plan fails
  closed today with `status is "pending"` on both zones
  (`supplements/tofu/tofu-plan-gate.txt`).

Scratch plans: `supplements/tofu/tofu-plan-porkbun-ns.txt`
(2 creates, target output = the Cloudflare pair) and the gate
output above. Full design note: `supplements/staged-code/amendments.md`
covers the two ruleset amendments below; the pair's own README is
in `supplements/staged-code/dns-cutover/`.

### 6.2 `infra/cloudflare/workers.tf` — worker custom domains

23 `cloudflare_workers_custom_domain` resources grant
`<name>.developing.today` (full table in §8). Plan-verified in the
full-root scratch plan (`supplements/tofu/tofu-plan-delta.txt`):
exactly 23 creates, nothing else new. Custom domains require an
**active** zone, so this file applies only post-flip (runbook
phase 2). Workers' existing `*.workers.dev` addresses keep working;
the grants are purely additive.

### 6.3 Amendment 1 — redirect carve-out for worker hosts (.today)

The live .today catch-all redirect would fire before any Worker
custom domain is served. The amendment replaces its expression
with `not (http.host in {pki + the 23 worker hosts})`. CF-side
only; safe to apply pre-flip; **must** be applied no later than the
workers.tf apply. Amended file:
`supplements/staged-code/developing_today.tf`.

### 6.4 Amendment 2 — .com wildcard parity

As §3: adds `"*"` to the placeholder `for_each` and a last-position
catch-all redirect rule on .com. Amended file:
`supplements/staged-code/developing_today_com.tf`. The scratch plan
shows the amended rulesets carrying 1 (.today) and 6 (.com) rules.

## 7. Flip runbook

Execution requires Drew's approval of this plan. Operator runs the
steps in order; every gate must pass before the next phase. Times
are elapsed operator time, excluding waits.

### Phase 0 — preparation (T-7d to T-1d)

1. Resolve the §5 prerequisite (API allowlist or UI decision).
2. Land the flip PR: `infra/dns-cutover/` (new),
   `infra/cloudflare/workers.tf` (new), Amendments 1–2 (edits to
   the two zone files). No applies yet except, optionally,
   Amendments 1–2 via the workflow (CF-side, pre-flip safe).
3. Re-run the workflow plan for `infra/cloudflare`; require the
   same verdict shape as run 51589809200 (no destructive changes).
4. **DNSSEC step 1 (developing.today only):** enable DNSSEC on the
   Cloudflare zone (API `PATCH /zones/{id}/dnssec` → `active`);
   record Cloudflare's DS (key tag, algorithm, digest) in the flip
   log.
5. **DNSSEC step 2:** add Cloudflare's DS at Porkbun alongside the
   existing DS 2371 (`createDnssecRecord`, or the UI). Verify with
   `getDnssecRecords`: exactly 2 DS records.
6. Wait ≥ 24 h (registry DS propagation).
7. Pre-flip probes — record the baseline: HTTPS status for `news`,
   `static`, `zettel`, `archive.zulip`, `pki`, `www` on .com; apex
   of both domains; one nonsense host per domain; a send/receive
   mail test through MXroute on each domain. Expected values are
   the §2 tables.
8. Confirm the Porkbun zones will be left **completely untouched**
   — they are the rollback path.

### Phase 1 — the flip (~15 min per domain + observation)

Order matters: **developing-today.com first** (no DNSSEC anchor —
the low-risk canary), developing.today second.

Per domain:

1. `tofu -chdir=infra/dns-cutover/porkbun-ns apply -var target=cloudflare`
   (one apply covers both domains; to flip one at a time, use
   `-target` per resource), or the equivalent `updateNs` in the UI.
2. Gate checks, all must pass:
   - `cloudflare-gate` root: the domain's zone reports `active`.
   - DoH: NS for the domain = `eva` + `robert.ns.cloudflare.com`.
   - DoH against a Cloudflare resolver: MX/SPF answers identical
     to §2; .com CNAMEs resolve to their §2 targets.
   - HTTPS probes match the post-flip expectations: named hosts as
     §2/§3; `pki.developing-today.com` now serves GitHub Pages
     (§6 deliberate change — verify the Pages site answers 200 for
     the `developing-today/pki` repo's published content);
     a nonsense .com host → 307 to news (Amendment 2 live);
     a nonsense .today host → 307 to .com.
   - Mail test: send to an address on the flipped domain from an
     external account; confirm MXroute delivery and SPF pass.
   - developing.today only: DNS validation check — a validating
     resolver (e.g. 1.1.1.1) returns answers with the AD flag, no
     SERVFAIL, after the flip.
3. Only when .com passes every gate, repeat for developing.today.

**Propagation note:** resolvers holding the old delegation keep
asking Porkbun for up to the 6 h NS TTL — and get correct answers,
because the Porkbun zone was never modified. There is no window in
which the two sides disagree about mail or the named hosts.

### Phase 2 — post-flip applies (after the gate root passes for both zones)

1. Workflow apply of `infra/cloudflare` (production, main-only,
   zero-destroy guard). Expected plan at this point: the standing
   1 create (`cloudflare_r2_custom_domain.pki_primary`) + 23 worker
   custom-domain creates + 2 ruleset updates + 1 wildcard record
   create (the last three only if the flip PR merged them after
   the last plan — re-plan first and read the summary).
2. Verify: `https://pki.developing.today/` serves the R2 bucket
   (the PKI host is live); two or three worker hostnames from §8
   answer (e.g. `nix-cache.developing.today`,
   `webhook-gateway.developing.today`); `pki` on both domains does
   not redirect.

### Phase 3 — settle (T+24h to T+48h)

1. After the 6 h delegation TTL has drained with margin and phase
   1–2 checks are clean: remove the **Porkbun** DS for
   developing.today (`deleteDnssecRecord` key tag 2371, or UI).
   Record the removal in the flip log next to both DS digests.
2. Optional hardening, Drew's call at the time: enable DNSSEC
   end-to-end for developing-today.com (Cloudflare DNSSEC on +
   DS at Porkbun).
3. Keep both Porkbun zones intact for ≥ 30 days. Do not delete
   records there; they cost nothing and remain rollback fuel.
4. Close out: flip log (times, DS values, probe results) appended
   to this record via a follow-up dated supplement.

### Rollback (any phase)

1. `tofu -chdir=infra/dns-cutover/porkbun-ns apply -var target=porkbun`
   (or UI `updateNs` back to the four Porkbun nameservers).
   Registry change takes minutes; caches drain within the 6 h TTL;
   the untouched Porkbun zone serves everything exactly as before
   the flip.
2. DNSSEC: if rollback happens **before** phase 3 step 1, no DS
   action is needed — the Porkbun DS never left the registry, and
   Cloudflare's extra DS is inert once delegation returns (remove
   it at leisure). If rollback happens **after** phase 3 step 1,
   first re-add the Porkbun DS (key tag 2371, digest in §4) and
   remove Cloudflare's DS, wait for registry propagation, **then**
   flip the nameservers — reversing the order re-creates the
   SERVFAIL hazard in the other direction.
3. The phase 2 applies need no rollback: worker custom domains and
   the R2 custom domain are inert while delegation points at
   Porkbun.

### Timing / TTL summary

No TTL lowering is needed or useful: zone records are 600 on both
sides and identical, so record caches cannot strand anyone on stale
data. The only long clock is the registry-set 21600 delegation TTL,
and parity — not TTL — is what makes it harmless. DS changes get a
24 h soak in both directions.

## 8. Worker custom domains — disposition of all 37 live workers

Live scripts read from the Cloudflare API 2026-12-24 (37); registry
of record `pm-stack/platform/workers.json` (33 entries, checked
2026-11-23; its `id-mail` is the live script `mail`). Raw:
`supplements/inventory/cf-workers-scripts.json`,
`cf-workers-domains.json`, `workers-registry.json`.

**Get `<name>.developing.today` (23)** — staged in workers.tf:
agent-inbox, atlas-search, bedside-and-away-backend,
cold-store-rehydrator, d1-gateway, decision-events,
developing-today-backup, drive-door, fleet-conductor-hosted,
fleet-hosted, github-ci, id-explorer, id-hosted-worker,
id-launchpad, lab-ops-hub, muse-agent-handoff, nix-cache, pkarr,
pm-dispatch-hosted, pm-notify, pm-service, voice-line,
webhook-gateway.

**Keep security.cab domains only (7)** — production entrances that
already have a home: pm-console-edge (`pm`), message-bridge
(`bridge`), mcpx, desktop-commander (`commander`),
fleet-git-rehost (`git`), mail (`mail`, `mail.id`, `id-mail`,
`mail-id` on security.cab), fleet-gh-cache (`gh-cache`).

**Get none (7)**: ledger-svc (bindings only, no HTTP surface),
cold-store-reaper, queue-transport-alert, webhook-gateway-sink
(interim), cf-container-hello (test), message-bridge-cf11-drill-20261125-a1
(drill leftover), private-laptop-bridge-smoke (smoke test).

Follow-up check for phase 2 (not a blocker): any worker fronted by
a Cloudflare Access policy bound to its `*.workers.dev` hostname
needs the policy extended to the new hostname before the new name
is used for anything real; the domains are additive and unused
until referenced.

## 9. Deliberate behaviour changes at the flip

From the 2026-12-14 PKI decision record — expected, not surprises:

- `pki.developing-today.com`: Porkbun forwarder → GitHub Pages
  (the `developing-today/pki` repo). Phase 1 gate verifies Pages
  actually serves it.
- `pki.developing.today`: forwarder → the R2 `pki-artifacts` PKI
  host, once phase 2 attaches the custom domain.
- `pki` on both domains never redirects (path pinning for
  certificate / CRL fetches) — already carved out of both rulesets.

## 10. Risks and open items

| #   | Item                                                                                             | Handling                                                                                                                                           |
| --- | ------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Porkbun API key allow-listed to security.cab only (§5)                                           | Blocks switcher automation only; Drew-side one-minute fix, UI fallback in the runbook.                                                             |
| 2   | DNSSEC DS on developing.today (§4)                                                               | Multi-signer rollover in the runbook; the flip does not proceed without phases 0.4–0.6.                                                            |
| 3   | No DKIM / DMARC exists to preserve                                                               | Noted in §2 so nobody "fixes" it mid-flip; optional post-flip DMARC add is Drew's call in phase 3.                                                 |
| 4   | Cloudflare Access policies possibly bound to workers.dev hostnames                               | Phase 2 follow-up check (§8); additive domains are inert until used.                                                                               |
| 5   | Zone plan limits                                                                                 | Ruleset sizes after amendments (1 and 6 rules) are within the zones' current plan entitlements as observed live.                                   |
| 6   | `~/tools/bin/tofu` on this seat is a broken dispatcher stub (same defect as the git/cargo stubs) | Scratch plans ran on a downloaded OpenTofu 1.13.12 matching the workflow pin; production plans/applies run through the GitHub workflow regardless. |

## 11. Evidence index

- `supplements/inventory/` — DoH live inventory (raw JSON + the
  sweep scripts), Cloudflare zone/record/ruleset/settings/DNSSEC
  API responses, R2 bucket + custom-domain responses, worker
  scripts/domains, the Porkbun `DOMAIN_NOT_ALLOWED` responses, the
  worker registry copy.
- `supplements/tofu/` — workflow plan summary for the existing root
  (run 51589809200), the full-root scratch plan delta (23 worker
  domains, amended rulesets, wildcard record), the activation
  gate's fail-closed plan output, the switcher plan output.
- `supplements/staged-code/` — `workers.tf`, the two amended zone
  files, `amendments.md`, and the complete `infra/dns-cutover/`
  pair (README, `porkbun-ns/main.tf` + `update_ns.py`,
  `cloudflare-gate/main.tf`), ready to move into `infra/` in the
  flip PR.
