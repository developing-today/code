# Class [C] Safety-Stop & External Blocker Ledger (F14)

> **Binding Rule:** Every item in this ledger is **NON-MUTATING** for automated graph hygiene. `scripts/graph-hygiene/` reports live status for these items via `hygiene.py class-c` and **MUST NEVER** close, unhold, merge, re-prioritise, or mutate `ProjectsV2` / `queue/*` state on them.

## 1. All 58 D5-(a) Hardware / Human / Drew-Decision / Held / Operational Gates

|   # | Issue    | Category               | Reason                                                                                            |
| --: | -------- | ---------------------- | ------------------------------------------------------------------------------------------------- |
|   1 | `#194`   | External/Human         | Seitan V2 needs genuine signed accept sample from authenticated Keybase client (`user/escalated`) |
|   2 | `#1054`  | Drew hands-only        | Sign in once at `open-design.ai/cloud/login` in laptop browser                                    |
|   3 | `#1055`  | Drew hands-only        | Manual account/plan verification (Claude reset, Wispr, Bitwarden, Muse plan)                      |
|   4 | `#1080`  | Physical/Drew          | Basement cluster hardware inventory & power-on (root of 10-node cluster component)                |
|   5 | `#1083`  | Physical/Drew          | Basement power & electrician panel work (`#1104`)                                                 |
|   6 | `#1093`  | Deliberately parked    | ESP32 wing unresourced ahead of core cluster                                                      |
|   7 | `#1095`  | Physical/Drew          | Power on core Threadripper machines in Osseo server room                                          |
|   8 | `#1096`  | Physical/Drew          | Inventory non-core machines and boxed HDDs                                                        |
|   9 | `#1097`  | Physical/Drew          | Remaining half: NIC verification on machines on-site                                              |
|  10 | `#1099`  | Physical/Drew          | KVM session to capture BIOS/BMC versions and settings                                             |
|  11 | `#1280`  | Drew hands-only        | Post Deco IPv6 WAN/MTU readings during planned router session                                     |
|  12 | `#1342`  | Operational gate       | Live A/B real task batch execution window (procedure PR `#13419` merged)                          |
|  13 | `#1362`  | Host rollout           | Sandbox CLI build-rev alignment on live hosts (health PR `#14175` merged)                         |
|  14 | `#1377`  | Accepted-risk hold     | Drew deferral (`2026-11-16`) to `~2027-02-16`                                                     |
|  15 | `#1480`  | Operational rollout    | Live multi-repo intake rollout gating (harness PR `#14319` merged)                                |
|  16 | `#1658`  | Flag-held / hard stop  | Drew decision-posture ruling (`2026-11-23`); lanes stood down                                     |
|  17 | `#1943`  | External/DNS           | Live Cloudflare/Pages DNS conflict on `mcpx-docs` custom domain (`user/escalated`)                |
|  18 | `#2170`  | Host verification      | Post-switch receive proof on live host                                                            |
|  19 | `#4904`  | External/Drew          | Oracle Cloud (OCI) tenancy signup stuck in support case                                           |
|  20 | `#5060`  | External credential    | Session-cookie auth cannot terminate at OpenCode server (PR `#16931`)                             |
|  21 | `#5447`  | Upstream nixpkgs       | Waits on upstream `nixpkgs-25` stock `haskellPackages.regex-pcre` build fix                       |
|  22 | `#5690`  | Drew sign-off          | Decommission of Supabase append streams requires Drew sign-off                                    |
|  23 | `#5893`  | Venue gate             | First real server-baseline benchmark run                                                          |
|  24 | `#6070`  | Physical/Drew          | Four unidentified rack items to identify & rack on-site                                           |
|  25 | `#7572`  | Venue gate             | Deployed-environment game-day evidence run (all 5 impl PRs merged)                                |
|  26 | `#8777`  | Host verification      | Host rebuild/restart verification (Slice 1 PR `#17035` merged)                                    |
|  27 | `#8787`  | Drew hands-only        | Host-side `auditd` drill (repo half PR `#11285` merged)                                           |
|  28 | `#8807`  | Drew hands-only        | Cloudflare AI Gateway billing/credit decision & token refresh                                     |
|  29 | `#8809`  | Drew hands-only        | OAuth/PAT logins for GitHub / Atlassian / Datadog MCP servers (`user/escalated`)                  |
|  30 | `#8810`  | Drew hands-only        | Laptop SSH preflight step (`user/escalated`)                                                      |
|  31 | `#9060`  | GitHub API cap         | Blocked by hard 100-sub-issue API cap on `#1184` (HTTP 422; unblocked by P3.1)                    |
|  32 | `#9098`  | Drew provisioning      | Read-only Turso credential + disposable R2 bucket for benchmark                                   |
|  33 | `#9159`  | Owner queue pass       | Internal queue-packet defect (CEN-C07: owner queue pass, not another issue)                       |
|  34 | `#9551`  | Drew hands-only        | Check OpenClaw Android app model picker on phone                                                  |
|  35 | `#9568`  | Owner-reserved         | Owner-reserved programme epic (CEN-C09)                                                           |
|  36 | `#9990`  | External/infra         | Production host is the missing piece (CEN-C09)                                                    |
|  37 | `#10417` | External repo          | Target `dezren39/muse-esp32-screen` has issues disabled & outside fleet queue                     |
|  38 | `#11020` | Sandbox NixOS          | Fix belongs in sandbox-owned NixOS config outside repo access                                     |
|  39 | `#11213` | Venue rollout          | Turso pull replica operational rollout                                                            |
|  40 | `#12200` | Drew hands-only        | Confirm Meta 'My Team' Muse subscription in Meta billing                                          |
|  41 | `#12518` | Drew acceptance        | Hands-only operator verification while laptop is away                                             |
|  42 | `#12520` | Host-side defect       | Laptop git-sync operational defect (no safe small fix)                                            |
|  43 | `#13632` | Hardware-held          | Physical round-panel board (GC9A01 + CST816S) required on desk                                    |
|  44 | `#13643` | Hardware-held          | Physical Tanmatsu ESP32-P4 board required on desk                                                 |
|  45 | `#13646` | Hardware-held          | Physical M5Stack Paper v1.1 e-paper board required on desk                                        |
|  46 | `#13647` | Hardware-held          | Physical rotary-knob ESP32 board required on desk                                                 |
|  47 | `#13920` | Physical/Drew          | Physical switches on-site for integrate & rack slices                                             |
|  48 | `#14199` | Infra deploy gates     | 5 bridge deployment gates on draft PR `#12510`                                                    |
|  49 | `#14200` | Registry digest pin    | Real registry digests gate on draft PR `#12547`                                                   |
|  50 | `#14201` | Repo-admin secrets     | `CF_UPLOAD_*` secrets gate on draft PR `#12553`                                                   |
|  51 | `#14202` | Cloudflare attestation | `migration_tag` v2 + token + env gate on draft PR `#12576`                                        |
|  52 | `#14565` | Infra env gate         | Private staging workflow + prod env gate on draft PR `#12569`                                     |
|  53 | `#14718` | Infra stand-down       | iroh pilot stood down (`2026-11-28`); requires non-Muse seat + host network baseline              |
|  54 | `#15008` | Drew provisioning      | Replacement canonical-store target + ops cutover window                                           |
|  55 | `#15098` | Host daemon            | Activate managed `mcpx.service` on laptop (PR `#15531` merged)                                    |
|  56 | `#15112` | Venue gate             | Live 3-machine demonstration (Actions + Blacksmith + laptop) under `#14862`                       |
|  57 | `#15114` | Drew hands-only        | Re-login to `dev.meta.ai` in laptop browser                                                       |
|  58 | `#15533` | Drew ops window        | Drew confirming `amd` reboot window (code landed, Archer approved drill)                          |

## 2. All 20 Shipped Tracking Homes (DO NOT Auto-Close)

`#8605`, `#8820`, `#8821`, `#8822`, `#8823`, `#8824`, `#8825`, `#8826`, `#8827`, `#8829`, `#8830`, `#8831`, `#8832`, `#8833`, `#8835`, `#8836`, `#8837`, `#8886`, `#8926`, `#8992`.

_(Note: `#8828` closed Nov 27; `#8834` is a PR. Keep these 20 open as permanent tracking homes unless Drew explicitly approves bulk archival.)_

## 3. External & Scope Boundaries

1. **`#16050` — External R2 Secret Sync:** Requires operator/repo-admin secrets update; unblocks `#15539`, `#16207`, `#15501–#15503`.
2. **Private `dezren39/hatch-personal`:** Unattached to integration token (`HTTP 404` / `FORBIDDEN: Resource not accessible by integration`); ~25–33 issues unreachable without granting app + project attachment.
3. **GitHub `ProjectsV2` (`developing-today`, 3 org projects incl. `Developing Today #4`):** GraphQL returns `null` nodes because the token lacks `read:project` / `project` scopes; all `ProjectsV2` operations are explicitly rejected in code (`reject_projects_v2_operation`).

## 4. All 10 Held / `DO NOT MERGE` Pull Requests (DO NOT Merge or Ready-Up)

|       PR | State | Reason                                       |
| -------: | ----- | -------------------------------------------- |
| `#16878` | Ready | `DO NOT MERGE` until gateway token lands     |
| `#12496` | Draft | Negative result, do not merge                |
| `#12348` | Draft | Held (`#2723`)                               |
| `#12510` | Draft | 5 bridge deployment gates (`#14199`)         |
| `#12547` | Draft | Fail-closed registry digest gate (`#14200`)  |
| `#12553` | Draft | `CF_UPLOAD_*` secrets gate (`#14201`)        |
| `#12569` | Draft | Fail-closed staging/prod env gate (`#14565`) |
| `#12576` | Draft | Cloudflare attestation gate (`#14202`)       |
| `#15765` | Draft | Hold (`#5753`)                               |
| `#16409` | Draft | PoC hold (`#2261`)                           |
