---
created: 2026-12-02
last-modified: 2026-12-27
revision: 5
---

# Design register: new-design intake and repair items

This is the human protocol for the design register (#8986), slice 2 of the
[design record](../2026-11-25_design_8986-design-register.md) §5. It uses
the field names of the
[register schema and exception ledger](../2026-11-27_design_8986-register-schema.md)
(slice 1). GitHub issues are the tracking homes. Project #4's
`Design Register` view is a mirror of them, and nothing here writes to it
automatically.

## 1. New-design intake checklist

Work through this list when a new design enters the register: a design
issue filed fresh, or an existing issue that turns out to be a design.
Each line names the schema field it fills.

1. **One tracking home (`tracking_issue`).** Search the open and closed
   issues for the design's title and its doc's path. If a tracking issue
   already exists, use it and stop filing. A second issue for the same
   design is a duplicate tracking home, and the register forbids it.
2. **Source link (`canonical_doc`).** The issue body links the committed
   design record: a dated `doc/` record, a `doc/living/` document, or a
   `pm-stack/` record on `main`. If no record exists yet, the body says so
   in one line ("doc-gap: design not yet written"). The register then
   counts it as a doc finding, not as clean.
3. **Labels (`labels`).** `design`, `epic/design-register`, and the area
   epic label of the programme it belongs to (for example `epic/storage`).
   `kind/design` is usual but is not the register selector.
4. **Native parent (`native_parent`).** Exactly one native parent.
   - Ordinary member: make it a sub-issue of #8986.
   - Cross-epic member: if the design already belongs natively to another
     epic, keep that parent and follow step 5. Never move an existing
     parent to make the register tidy.
5. **Exception record (`exception`), cross-epic members only.** Add one
   line to the "Linking exceptions" paragraph of the #8986 body naming the
   issue, its native parent and the reason. Add a matching line to the
   native parent's body naming the issue, #8986 and the same reason, as
   #8988's body does for #8833. Add the same row to the exception ledger
   in the next ledger or audit pass.
6. **Board (`board_eligible`, `board_expected`).**
   - Eligible: the issue lives in a repository that Project #4 can hold
     (today every member is in `developing-today/code`). An issue in a
     personal repository is recorded as not eligible, with no board
     finding.
   - Expected: the issue carries the `design` label, which is the
     `Design Register` view's selector. Add the issue to Project #4 if it
     is not already there.
7. **Body checklist.** Add `- [ ] #N` to the #8986 checklist under the
   right heading, so the body list and the native sub-issues agree.

An intake is done when every line above is true and nothing was filed
twice.

## 2. Repair items

A repair item is how anyone, a person or a later audit slice, reports
that a register member breaks one of the rules in §1. A repair item
reports the problem and suggests a fix. It never changes labels,
parents, Project fields or issue state by itself.

Post it as a comment on the member issue, or as a queue packet that
names the member issue. Use this shape:

```markdown
<!-- design-register-repair:v1 issue=<N> invariant=<invariant> -->

**Design register repair: #<N>, <invariant>**

- **Invariant:** <the §1 rule, in a few words>
- **Expected:** <what the schema says this member should show>
- **Observed:** <what it shows now, read live on <YYYY-MM-DD>>
- **Evidence:** <links: the issue, the doc path on main, the ledger row>
- **Suggested action:** <one human step, and who owns it>
- **Owner route:** <the owning issue or queue packet that will carry the fix>
```

`invariant` is one of these keys. Audit slices use the same keys, so a
finding is deduplicated by `issue` + `invariant`:

| Key                | Rule broken                                                                                   |
| ------------------ | --------------------------------------------------------------------------------------------- |
| `duplicate-home`   | Two open issues track the same design.                                                        |
| `doc-gap`          | No committed design record is linked, and the body does not say why.                          |
| `doc-missing`      | The linked record is not on `main`.                                                           |
| `backlink-missing` | No linked record on `main` links back to the issue.                                           |
| `label-missing`    | `design`, `epic/design-register` or the area epic label is absent.                            |
| `parent-link`      | Listed on #8986 but not a native sub-issue, with no exception row.                            |
| `wrong-parent`     | The native parent is neither #8986 nor the recorded exception.                                |
| `exception-gap`    | Cross-epic exception not recorded on both #8986 ("Linking exceptions") and its native parent. |
| `mirror-gap`       | Board-eligible and expected, but not in the `Design Register` view.                           |
| `checklist-gap`    | A native sub-issue is missing from the #8986 body checklist.                                  |

The fix goes through the owner route: the member's own issue, or a queue
packet that names it. A second repair item for the same `issue` +
`invariant` updates the first one instead of being posted again.

The read-only audit oracle (`pm-stack/aggregator/src/design-register-audit.ts`,
slice 3) checks these keys. It reports unreadable, partial, stale or
unfilterable inputs as an incomplete run, never as a clean run or a false
`mirror-gap`, and skips `mirror-gap` for issues that cannot be placed on
Project #4.

The weekly unit (slice 5) is `design-register-audit.timer`; it runs the
one-shot `design-register-audit.service` on Sundays at 03:45 local, with up to
10 minutes of randomized delay (`Persistent=true`, `TimeoutStartSec=20min`;
cataloged in the [fleet schedule registry](../fleet-schedule-registry.md)). The
NixOS unit reads the cached fleet feed and
the Projector App environment, and writes dated reports outside the checkout:
`~/.local/state/pm-aggregator/design-register-audits/`.

To run it by hand with the same environment and paths:

```
systemctl --user start design-register-audit.service
systemctl --user status design-register-audit.service
journalctl --user -u design-register-audit.service -n 40 --no-pager
```

The collector reads the #8986 body, its native sub-issues and every issue
labelled `epic/design-register`, plus the exception ledger and the linked
docs from the checkout. It writes only the report; it posts nothing and
changes no issue or board. `clean` and complete `findings` runs exit 0.
`incomplete` writes an inspectable report, exits 1, and leaves the one-shot
unit failed so the scheduler cannot report a clean run. Invalid or unknown
arguments exit 2 before any input read or report write.

For a direct CLI run, supply the same feed and main checkout plus a read-only
`GITHUB_TOKEN`/`GH_TOKEN`, or the Projector App environment already used by
the service:

```
cd pm-stack/aggregator
bun scripts/design-register-audit.ts \
  --feed ~/.local/state/pm-aggregator/fleet-feed.json \
  --repo-root ../.. \
  --out-dir ~/.local/state/pm-aggregator/design-register-audits
```

The output names include the UTC run date and audit state (`clean`,
`findings`, or `incomplete`). Re-running the same state on the same day
overwrites that report pair; a recovered run with a different state retains
the previous incomplete report for comparison.

### Recovering an incomplete run

- **Missing or stale fleet feed:** check `pm-aggregator.service` and the
  modification time of `~/.local/state/pm-aggregator/fleet-feed.json`; restore
  the feed collector, then rerun the audit.
- **Board unavailable or stale:** confirm the feed contains a fresh Project
  #4 `designBoards` snapshot; the audit reports the gap and does not infer an
  empty board.
- **GitHub unavailable or token expired:** check the Projector App credentials
  in the existing PM projector environment file through the secret-management
  workflow, repair them by name, and rerun. Do not put token values in the
  report or journal.
- **Incomplete result:** keep the report, repair the named source, and run
  `systemctl --user start design-register-audit.service` again. The same-day
  report path for that status is reused, so retries do not create duplicate
  reports.

## 3. Dry-run, 2026-12-02

Both members were read live on 2026-12-02 (issue body, labels and native
parent through the REST API, and doc paths checked on `main`). Nothing was
written to either issue, to #8986 or to Project #4.

### #8820, ordinary path

| Step                | Finding                                                                                                   | Result         |
| ------------------- | --------------------------------------------------------------------------------------------------------- | -------------- |
| 1. One home         | #8820 is the only tracking issue for the Cloudflare credential architecture.                              | Pass           |
| 2. Source link      | The body links `doc/living/cloudflare-credential-architecture.md`, which is present on `main`.            | Pass           |
| 3. Labels           | `design`, `epic/design-register`, `epic/turso-cloudflare`, plus `kind/design`.                            | Pass           |
| 4. Native parent    | #8986.                                                                                                    | Pass           |
| 5. Exception record | Not needed for an ordinary member.                                                                        | Not applicable |
| 6. Board            | Eligible (org repository); expected (`design` label). Project #4 membership not read: see the note below. | Expected       |
| 7. Body checklist   | `- [ ] #8820` is on the #8986 checklist.                                                                  | Pass           |

No repair item is needed.

### #8833, cross-epic exception path

| Step                | Finding                                                                                                                                                           | Result   |
| ------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------- |
| 1. One home         | #8833 is the only tracking issue for the cold-store backup design.                                                                                                | Pass     |
| 2. Source link      | The body links `doc/living/cold-store-backup.md` and `doc/living/cold-store-r2-layout-design-2026-10-25.md`, both on `main`.                                      | Pass     |
| 3. Labels           | `design`, `epic/design-register`, `epic/storage`, plus `kind/design`.                                                                                             | Pass     |
| 4. Native parent    | #8988 (the storage epic). Kept as is: the design belongs natively to storage.                                                                                     | Pass     |
| 5. Exception record | #8986's "Linking exceptions" line names #8833 and its storage-epic parent, #8988's body records the cross-listing, and the slice 1 ledger has its cross-epic row. | Pass     |
| 6. Board            | Eligible and expected, as for #8820. Project #4 membership not read.                                                                                              | Expected |
| 7. Body checklist   | `- [ ] #8833` is on the #8986 checklist.                                                                                                                          | Pass     |

No repair item is needed, and no second tracking home was created: #8833
stays under #8988 and appears on #8986 only through its checklist line and
exception record.

Note on step 6: Project #4 is an organization Projects (v2) board, which
the REST API used for this dry-run cannot read. The audit oracle (slice 3)
reads the board snapshot and reports a missing or stale snapshot as
`incomplete`, never as clean.

## Change log

- r1 (2026-12-02): Intake checklist, repair-item format and invariant keys,
  and the #8820 / #8833 dry-run (#8986 slice 2).
- r2 (2026-12-02): Added `backlink-missing`, widened `exception-gap` to both
  surfaces (intake step 5 now records the native parent too), and linked
  the slice 3 audit oracle.
- r3 (2026-12-02): How to run the audit by hand with the slice 4 collector
  and report CLI.
- r4 (2026-12-04): Registered the weekly PM-stack user timer, documented its
  incomplete exit behavior and recovery path, and moved scheduled reports to
  the aggregator state directory.
- r5 (2026-12-27): Linked `design-register-audit.timer` to the fleet schedule
  registry, recorded `Persistent=true` and `TimeoutStartSec=20min`, and synced
  frontmatter revision metadata.
