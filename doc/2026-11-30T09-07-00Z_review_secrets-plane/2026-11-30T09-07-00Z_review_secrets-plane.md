# Secrets plane review — init, docs, source order, and sync

Author: Archer (Muse seat) · Date: 2026-11-30 · Requested by Drew 2026-11-30 03:06 CST

Drew's stated design: both secret sources supported locally and kept synced
from the beginning; resolution order = fleet daemon brokers locally, then
Cloudflare, then the laptop.

## What init does today (read firsthand: ~/tools/init.sh, ~/tools/init-ensure.sh)

- init.sh itself carries no broker/secrets legs; everything lives in the
  init-ensure.sh prelude.
- Prelude order: laptop-channel heal (tailscaled + 3130 relay + session
  broker) → secrets-broker token fetch from Bitwarden (only when missing) →
  session proxy (`fleet proxy serve`) → `fleet init` → sandbox-local secrets
  broker spawn (loopback 127.0.0.1:4800, refresh via `bws`) → gh cache daemon
  (127.0.0.1:4802) → binary links + gh shim → 1Password reachability proof →
  gitconfig → agent-dir preconditions.
- The 1Password leg is a once-per-boot proof only: it fetches
  `onepassword.service-account-token` from the broker into memory and runs
  `op vault list`. It never writes `~/.config/op/service-account-token`.

## Findings (gaps against the stated design)

1. **No Cloudflare tier for secrets.** The `fleet secrets get` chain is
   local broker → laptop broker → `bws` direct (observed verbatim in the
   2026-11-30 failure envelopes). The gh chain has a Cloudflare tier
   (fleet-gh-cache Worker, PR #16833); secrets never got one. When the
   laptop is down and sandbox egress flaps, secrets resolution has no
   surviving leg — the 2026-11-30 night failure.
2. **Cloudflare is ordered after the laptop where it exists.** The gh
   chain is sandbox daemon → laptop daemon → Cloudflare Worker → direct
   (hatch-personal AGENTS.md + book ch. gh). Drew's stated order puts
   Cloudflare before the laptop.
3. **1Password is not a resolution source.** The secrets broker is a cache
   of Bitwarden Secrets only (fleet book, concepts/secrets.md, firsthand).
   `fleet secrets get` never consults 1Password; OP is a mirror target,
   not a source.
4. **"Both sources locally" is half-provisioned.** Bitwarden is local
   (~/.config/bitwarden/access-token). 1Password is not: verified
   2026-11-30 02:59 CST — no ~/.config/op/service-account-token on this
   seat, `op` reports no accounts. The seat's `op` route depends on the
   broker, so it is not an independent local source.
5. **Sync is neither from-the-beginning nor seat-local.** The
   1Password ↔ Bitwarden reconcile is a 6-hourly job that runs ON THE
   LAPTOP via laptop-ssh; it has failed every run since 2026-11-29
   08:05 CST (transport). The designed end state — dual-write at write
   time (#13948 S5 `put` verb) — is parked (task 21659). A secret minted
   between reconciles (e.g. `fleet.hosted-queue-token`, minted
   2026-11-30 00:52 CST) exists in exactly one store.
6. **Doc drift.** AGENTS.md cites the canonical secrets text at
   ~/TOOLS.d/secrets.md; no such file exists in either hatch checkout
   (~/hatch/TOOLS.d holds only laptop.md). The align-agent install prompt
   describes the fetch route as "broker-first, Bitwarden fallback inside
   the verb" — no local/Cloudflare/laptop ordering, no 1Password source.

## Fix shape (Drew's design, concretized)

- (a) Add a Cloudflare secrets tier between the local broker and the
  laptop broker (the fleet-hosted Worker already runs a tenancy plane;
  a secrets door is the same shape).
- (b) Reorder the gh chain: Cloudflare tier ahead of the laptop leg.
- (c) Init provisions the seat's 1Password service-account token file
  locally (from the broker-held name, 0600) so `op` works on the seat
  from the beginning; keep the reachability proof.
- (d) Ship the #13948 S5 dual-write `put` so writes land in both stores
  at write time; keep the reconcile as backstop and run it from the
  seat as well as the laptop.
- (e) Restore the canonical secrets doc (~/TOOLS.d/secrets.md) and
  update the align-agent prompt's Secrets section to the real order.

Landing: this record lands in developing-today/code doc/ per the
work-product rule when egress recovers; filed as an issue in the same pass.

## Drew's rulings (2026-11-30 03:10 CST, main chat)

- 1Password is set up as a backup resolution path.
- The Workers (Cloudflare) tier is wired in for secrets.
- Sync runs from multiple sources; multiple runners check and sync.
- The dual-write `put` verb (#13948 S5) is picked up.
- Doc drift handled (done same pass: canonical doc restored at
  hatch-personal TOOLS.d/secrets.md, commit 2990fdf56; align-agent
  prompt Secrets section corrected; ~/TOOLS.d/secrets.md symlinked
  to the tracked copy).
- Four implementation issues written (~/workspace/secrets-plane-filings/
  01–04) under #13948; filing attempted 2026-11-30 03:12–03:16 CST —
  all four failed rc=3, no token source resolvable (the outage these
  issues describe). They file first on egress recovery.

## Filing outcome (added at landing, 2026-11-30)

- The four filings succeeded on egress recovery (~04:00 CST) as
  code#17140 (1Password backup path + seat provisioning), code#17141
  (Cloudflare secrets tier + chain order), code#17142 (multi-source
  check-and-sync), code#17143 (dual-write `put`).
- code#17143 has since CLOSED: the dual-write `put` verb shipped via
  PR #17167 (merged 2026-11-30T11:20:48Z). The remaining three are
  open in filing order.
