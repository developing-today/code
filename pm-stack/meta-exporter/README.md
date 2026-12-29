# Meta quota exporter — Phase 1 (code#1301)

Laptop-side exporter for the Meta "Muse Code High Usage" plan quota,
built on the #1167 investigation (report: usage-billing-hub goal,
`hidden_files/meta-console-investigation-2026-10-26.md`). Part of the
Stage-2 quota plane (epic #1149, gatherer #1151 — originally on the
sandbox, now retired under #3362/#8570 in favor of the in-process
15-minute quota scheduler inside `pm-aggregator.service` on the
laptop).

## Why laptop-side

The dev.meta.ai console is cookie-auth only; the session
(`llama_dev_sess`, expires 2027-10-27) lives in the laptop Helium
browser and Meta exposes a `sessionBindingId`, so Phase 1 replays the
console's own API calls **from the laptop session's own context**:
the exporter talks CDP (127.0.0.1:19222 on the laptop) and evaluates
`fetch()` inside the open dev.meta.ai page. Requests therefore carry
the session cookie and leave from the laptop's egress/device. The
cookie value never enters the exporter process, a file, or a log.

Endpoints read per tick (both cookie-auth GETs, JSON):

- `/api/portal/teams/{team_id}/subscription-quota` — both windows
  (weighted used/limit + reset epochs; % = used/limit).
- `/api/portal/teams/{team_id}/billing-banner` — remaining free
  credits (minor units).
- Best-effort: the PAYG "Current balance" is read from the billing
  iframe's DOM text when a billing tab is open (the balance itself is
  behind a GraphQL/embed flow). Absent tab → `paygBalanceUsd: null`,
  never an invented 0.

## Export format (the gatherer file-export convention)

This exporter defines the file-export ingest convention used by the
quota gatherer (#1151):

- Location (on the laptop):
  `~/atlas/meta-quota-export/latest.json` (written atomically,
  tmp + rename) plus an append-only `history.jsonl` of every run.
  `pm-aggregator.service` reads `~/atlas/meta-quota-export/latest.json`
  locally on its 15-minute in-process quota tick (`startPmCoreSchedulers`,
  #8570; the earlier sandbox SSH reader was retired under #3362).
- Success document:

```json
{
  "service": "meta",
  "source": "file-export/meta-laptop",
  "status": "ok",
  "measuredAt": "<ISO run time>",
  "consoleAsOf": "<ISO from payload as_of>",
  "tier": "Muse Code High Usage",
  "windows": [
    { "name": "5h", "usedPct": 1.02, "resetAt": "<ISO>" },
    { "name": "weekly", "usedPct": 8.83, "resetAt": "<ISO>" }
  ],
  "freeCreditsUsd": 148.57,
  "paygBalanceUsd": 0
}
```

## Failure states (fail-closed)

A failed tick writes a failure document to `latest.json` (and
`history.jsonl`) with `status`, `attemptedAt`, `detail`, and
`measuredAt: null` — and **no** windows or values, so nothing stale
can render as a current reading:

| status            | meaning                                                                                                                                                                                      | exit |
| ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| `session-expired` | API answered 401/403 or bounced to auth — laptop session needs a human re-login                                                                                                              | 3    |
| `page-not-ready`  | helium-cdp answers CDP but its renderer is wedged (readiness probe: target never navigates/evaluates, or a created tab never finishes loading) — names the browser, not the tab              | 8    |
| `cdp-unavailable` | browser debug port did not answer                                                                                                                                                            | 4    |
| `no-console-page` | browser up, no dev.meta.ai tab open                                                                                                                                                          | 5    |
| `unparseable`     | endpoint answered an unrecognised shape                                                                                                                                                      | 6    |
| `fetch-failed`    | network/other error inside the page                                                                                                                                                          | 7    |
| `no-subscription` | the team has no active Muse Code subscription: subscription-quota answers `{}` and the billing banner is the subscription upsell (seen 2026-11-21). Nothing to measure, so the unit succeeds | 0    |

## Readiness probe + bounded recovery (issue #5487)

Before exporting, the exporter probes the browser: it creates a
throwaway target, navigates it to a `data:` URL, and evaluates `1`,
each step timeout-raced. CDP answering `/json/list` is not proof a
page can load — a wedged renderer passes every cheap health signal
while `Page.navigate` hangs forever (2026-11-04: ~30 h of lost Meta
quota measurement). On a wedge the exporter attempts ONE
`systemctl --user restart helium-cdp.service` — at most once per
15 minutes, with the attempt persisted in
`<out-dir>/.helium-restart.json` and recorded as `recovery` in the
export document — then re-probes. Still wedged (or restart on
cooldown) → the tick fails as `page-not-ready` (exit 8).
`session-expired` stays a separate state: a restart never fixes a
session that needs a human re-login.

`laptop-unreachable` is a consumer-side derivation, by design: if the
laptop is down nothing runs, so the gatherer/hub treats a
`latest.json` older than 2 ticks (> 30 min) as laptop-unreachable.

## Install / schedule (laptop)

```sh
bash pm-stack/meta-exporter/install-laptop.sh   # run ON the laptop
```

Installs the script to `~/atlas/meta-quota-export/`, renders
`meta-quota-export.service` (with the laptop's node path) +
`meta-quota-export.timer` into `~/.config/systemd/user/`, and enables
a user timer firing every 15 minutes (`OnCalendar=*:0/15`,
`RandomizedDelaySec=20`, `Persistent=true`; registered in
`doc/fleet-schedule-registry.md` Surface 2b as repo-shipped, not
installed on the laptop as of 2026-12-03). Note: user timers run while
the user has a
session; `loginctl enable-linger user` (needs sudo) would make them
fully boot-persistent — the laptop's graphical session is the normal
state, and staleness is visible via the age rule above either way.

Manual run / debugging:

```sh
node ~/atlas/meta-quota-export/meta-quota-export.mjs
journalctl --user -u meta-quota-export.service
```

## Tests

```sh
node --test pm-stack/meta-exporter/meta-quota-export.test.mjs
```

## Schedule Registry & Nightly CI

- **Laptop timer (Surface 2b):** `meta-quota-export.timer` (`OnCalendar=*:0/15`,
  `RandomizedDelaySec=20`, `Persistent=true`, triggering `meta-quota-export.service`)
  is tracked in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md)
  under **Surface 2b** as repo-shipped (not installed on the laptop as of 2026-12-03).
- **Nightly CI (Surface 4):** [`.github/workflows/pm-stack-tests.yml`](../../.github/workflows/pm-stack-tests.yml)
  runs `node --test pm-stack/meta-exporter/meta-quota-export.test.mjs` on Node 24
  (job `test`, step `Test meta-exporter suite`, #6344) daily at `17 7 * * *`
  (07:17 UTC) plus `workflow_dispatch`, tracked under **Surface 4** of
  [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md).

Update [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md)
in the same pass whenever these schedules, test entrypoints, or deployment states change.
