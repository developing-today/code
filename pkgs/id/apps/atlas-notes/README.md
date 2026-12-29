# Atlas Notes

Find a remembered note, inspect its match and permitted one-hop links, and open its exact revision. The browser and terminal read one unpacked app manifest and call the same local service. With the `id-atlas-notes-access` helper beside the launcher, the service uses live `DirectoryAuth` sessions and a `GrantSet`; without it, the existing synthetic-reader fixture remains available. The manifest declares its CLI and direct HTTP interfaces. The app uses the local-service launcher; the roster’s Roc platform column consequently has no declared Roc hosts.

## Manifest (`app.toml`)

- **App**: `id = "atlas-notes"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`
- **Program**: `kind = "local-service"`, `source = "serve.py"`
- **CLI Interface**: 34 commands (`reader`, `publish`, `grant`, `revoke`, `search`, `inspect`, `open`, `date`, `save-date`, `cancel-date`, `export`, `graph`, `cite`, `resolve`, `card`, `review`, `confirm`, `cancel`, `cards`, `reveal`, `deck`, `copy-answer`, `forget`, `remember`, `miss`, `day`, `progress`, `challenge`, `answer`, `hint`, `next`, `restart`, `challenge-snapshot`, `challenge-restore`)
- **Web Interface**: `mode = "direct"`, `route = "/atlas-notes"`, `assets = ["web/index.html", "web/ui.js"]`
- **Resources & Platforms**: `files = ["notebook.json", "basic_html.py", "citation.py", "study_transfer.py", "provider.py", "stdio/main.py", "challenge.py"]`, `supported = []`

## Run the app

Use Python 3.11+, the `id-atlas-notes` executable from `id-core`, and its sibling `id-atlas-notes-access` executable from `id-directory`. The real-session mode does not require Atlas Search. Run from the repository root or `pkgs/id`, or set `ID_APPS_DIR` to the directory containing the unpacked app.

```sh
id-atlas-notes --port 18690
```

Open [Atlas Notes](http://127.0.0.1:18690/atlas-notes) in a browser. In a second terminal, run the following command.

```sh
id-atlas-notes text --port 18690
```

In the browser, keep the Reader A ID session selected and choose **Create Reader A sample notes**. In the terminal, enter `publish`. Both actions require a current Reader A session and publish `note-a@r2` and `note-b@r1`. Reader A can grant Reader B access to `note-a@r2` with **Grant note-a@r2 to Reader B** or the terminal command `grant`. Search for `orchard`, inspect the first hit and open it. Reader A sees both revisions. Switch to Reader B and search again: the grant makes `note-a@r2` visible while `note-b@r1` stays hidden. Reader A can revoke the grant in the browser or with the terminal command `revoke`; Reader B's old result then refuses to open, and a fresh search returns no revisions. The opened note reads “The orchard ledger records spring grafts.” Searching for `quasarzz` returns an empty list.

Build the launcher and its session authority with `cargo build --locked -p id-core --bin id-atlas-notes -p id-directory --bin id-atlas-notes-access`. The Atlas workspace builds the optional search service with `cargo build --locked -p atlas-search --bin atlas-search`. To install the launcher from a source checkout, install both `id-atlas-notes` and `id-atlas-notes-access` and retain the unpacked app directory. Run the builds through Fleet when working in this repository.

## Arcade challenge

A local eight-round quiz about the access model above — grants, revocation,
citations, Study Card reveal and plaintext copies. It never touches your
notes, session or grants, so the tool above works exactly as before whether
or not a game is running.

**GOAL: survive all eight rounds.** A wrong answer costs a life (and never
reveals the accepted answer); the last life is flagged `DANGER`. Points
escalate per round plus a streak bonus, and either ending reports a letter
grade (S–F). Winning and typing `challenge` again starts the next level —
fewer lives, points multiplied; losing retries the same level. `restart`
replays the current level at any time.

Hints are capped at three per game. Each hint costs 25 points immediately
(the score can go into debt) and halves that round; the debt carries across
`restart`, retry and rematch, so a hint is never refunded.

Every game view ends with a `Buttons:` row whose labels are the exact typed
commands for that state. In the browser the buttons carry those same labels
(`challenge`, `answer`, `hint`, `next`, `restart`, `challenge-snapshot`,
`challenge-restore`); type your answer in the box and press `answer`. In the
terminal:

    challenge
    answer TEXT
    next
    hint
    restart
    challenge-snapshot
    challenge-restore JSON

Commands are case-insensitive and extra words are refused with a notice
that changes nothing (`restart junk` does not restart); a bare `answer`
costs no life. `challenge-snapshot` writes the game as JSON and
`challenge-restore JSON` resumes it, including legacy snapshots that only
carry `score` (and optionally `round`). Restored snapshots are repaired
into a state a real game could reach, so unearned score, lives or wins do
not survive a restore. Run `python3 verify_challenge.py` for the win, lose,
button-label, invalid-input, hint-cap/debt, snapshot and legacy-restore
checks.

## Write and reopen a local notebook

Opt in with a new filename in an existing private directory. The application keeps both current notes and their ID grant state in that one local JSON file. Start with non-sensitive example text. Anyone with access to this loopback service can select either demo account, including the owner. The file is plaintext and the app retains only the latest revision in each slot.

    id-atlas-notes --notebook "$HOME/my-practice-notes.json" --port 18690

The same option works with <code>--session-atlas-binary /path/to/atlas-search</code>. In the browser, choose **Note A**, enter text and press **Publish revision**. Write **Note B** the same way. Alternatively run <code>id-atlas-notes text --port 18690</code> and enter these commands.

    publish a Orchard café visit
    publish b Orchard packing list
    grant
    reader b
    search orchard
    open 1

Each note holds up to 1,024 UTF-8 bytes. Reader A can grant Reader B the current revision of Note A. Note B stays with Reader A. Publishing a replacement advances its revision, invalidates earlier receipts and leaves the new revision unshared until Reader A grants it. When writing Note B, the grant on Note A stays in place. Restart with the same filename to recover the current revisions and grants. A sibling lock file prevents concurrent writers. Keep sample grants in their separate <code>--state</code> file.

## Search the sample notes with live ID grants and Atlas

Start the same service with the ID access helper installed and the Atlas executable selected.

```sh
id-atlas-notes --port 18690 --session-atlas-binary /path/to/atlas-search
```

Use either host as above. The serial server keeps at most one temporary SQLite FTS database and one Atlas process. It indexes only published, current revisions allowed by ID for this reader. Repeated searches of the same visible content and scope reuse the index. A reader change replaces it at the next search. Publishing or changing grants discards it immediately. Revocation clears outstanding search receipts, so granting access again requires a fresh search. Empty scopes need no database. The Rust contract checks ranked candidates and rechecks access on open and export. Provider failure returns unavailable with no receipt. The next search can rebuild the index. This local example still uses sample notes and demo accounts.

## Identical text in several publications

For two permitted notes containing the same text, the temporary index stores one searchable chunk and retains both publication IDs. The provider expands each ranked chunk in source, revision and publication order. ID checks the candidates before the service applies the ten-hit limit. Each result keeps its own links and exact revision for open and export. An inaccessible copy never enters the index or the occurrence list.

This follows [Atlas occurrence tracking](../../../atlas-search/book/concepts/corpus-and-provenance.md). The synthetic adapter groups exact text and hashes its UTF-8 bytes locally. The hash is not a portable publication identifier. The host verifier exercises duplicate Unicode notes in an isolated copy of the sample notebook.

## Copy and reopen a passage

In a local notebook, publish `Orchard 🍎 café and café share a table`. Search for `orchard`, open the revision, enter `café` in **Exact quotation** and choose **Create citation**. Add `and ` (including the space) in **Immediately before** to select the second occurrence. Use **Copy citation** and paste the JSON into **Citation JSON** in another session, then choose **Open passage**. If clipboard access is unavailable, copy the selected text manually.

The same operations work in the terminal. Use the selector object form for context or to preserve surrounding spaces.

    search orchard
    cite 1 café
    cite 1 {"exact":"café","prefix":"and "}

Copy the one-line object after `Citation: ` and enter `resolve ` followed by the object. Reader B needs a current grant. After revocation or replacement the same citation cannot reopen that revision, even if the phrase still exists in the new one.

The record uses `id.atlas-quote.v1` with source, revision, publication, SHA-256 of the original UTF-8 note and a [TextQuoteSelector](https://www.w3.org/TR/annotation-model/#text-quote-selector). Resolution compares NFC-normalized Unicode, preserving case, spacing and punctuation. Prefix and suffix must touch the quotation. Offsets count Unicode code points from zero in that normalized text, ending just after the match. Overlapping matches count separately.

**Copies disclose the quoted words and any context.** A digest can reveal whether a guess about note contents is correct. Share with care. Local demo IDs can repeat in another notebook, so use the intended notebook. A citation has no signature or credentials and cannot establish authorship. Revocation cannot erase copies.

## Turn a passage into a Study Card

Use a local notebook. The sample and HTML-only views have no card store. In the Atlas Notes terminal, enter these commands as Reader A.

    publish a Check the orchard on 2027-01-09
    grant
    reader b
    search orchard
    cite 1 2027-01-09
    card When should I check the orchard?

Copy the handoff ID into **Review handoff** in Atlas Notes on the same service as Reader B. Check the source, revision, question, answer, context and remaining time. Choose **Save reference only** or **Cancel preview**. To start in the browser instead, create or paste a citation, type the question and choose **Preview card from citation**. In the terminal use `review ID`, `confirm ID` or `cancel ID`. If a reply is lost, retry the **same ID**. A new preview creates a new ID.

- Use `cards`, then `reveal ID` or **List my cards** and **Reveal with current access**. The app checks the current reader and the exact publication, revision, note digest and selector again. Replacing a note even with identical words makes an earlier reference unavailable. It keeps the question and any grade. A previously viewed answer cannot be recalled.
- After revealing a due card, choose **Remembered** or **Missed** within five minutes. In the terminal type `remember` or `miss` after `reveal ID`. The app rechecks access when grading. A restart, revoked grant, replacement or expired review requires a fresh reveal. The last accepted grade survives restart.
- Study days are manual. Use **List my cards** or `cards` to see the day, box and next due day. **Next study day** or `day 1` advances from day zero to one. Use the next consecutive number each time. Each reader has an independent day. Remembering schedules the next review in 1, 2, 4, 7 or 14 days. A miss resets to box zero and schedules tomorrow.
- Export private grades separately with **Download progress** or `progress new-file.json`. Restore this progress in Study Cards after importing the matching reference deck. Export both files again if the cards change. Removing a reference also removes its local grade. There is no automatic sync back to Atlas Notes.
- Use `deck new-file.json` or **Download reference deck** to get a Study Cards v2 deck. In [Study Cards](../study/README.md), back up your existing deck and progress before importing. Import replaces the deck. Keep the Atlas Notes service for authorized reveal. The standalone guest cannot resolve a live reference or grade an unavailable answer.
- To practice one card offline, **Download with answer** or `copy-answer ID new-file.json` creates a separate card with the answer in plaintext. Anyone with the file can read it after revocation. The local reference stays unchanged. Keep private text out of questions. Source identifiers and digests can reveal information about the note.
- Up to 16 previews per reader last five minutes in memory. A service restart drops unconfirmed previews. Revoking a grant clears pending previews. Each reader can save 16 cards with questions up to 256 UTF-8 bytes. **Remove reference** or `forget ID` frees a slot without touching other copies or Study Cards progress. The local database beside the notebook ends in `.study.sqlite3`. Back it up with the corresponding notebook while the service is stopped. Demo accounts share the local machine. Use only practice material.

Run `python3 verify_study.py` for the store checks. The complete `verify_hosts.sh` includes the cross-host Playwright scenario. After building the two Study Cards hosts, `node verify_study_hosts.mjs` exercises real deck export and import at the supported limits.

## Bring one date into Meeting Planner

In a local notebook, write a note such as `Orchard walk on 2028-02-29 or 2028-03-02`.
Search for `orchard`, open the revision and choose one date. The picker appears
only for standalone dates in YYYY-MM-DD format. Repeated dates appear once.
Choose **Preview date**, then **Download date for Meeting Planner** or
**Cancel date preview**. The terminal offers the same workflow after a search.

```text
search orchard
open 1
date 1 2028-02-29
save-date meeting-date.json
```

Use `cancel-date` to discard a preview. Saving requires a new filename.
In a source checkout, run the following from the repository root with the
downloaded file's path before the five-minute preview expires.

```sh
python3 pkgs/id/apps/meeting-planner/planner.py review --selection-file meeting-date.json --date-destinations both
python3 pkgs/id/apps/meeting-planner/planner.py draft --selection-file meeting-date.json --date-destinations both --recipient meeting-planner-utc
```

Atlas reopens the revision with current access at preview and export. Each
session holds one preview in memory, with a service limit of 128. A replacement
note, revoked grant or service restart invalidates pending reviews. The portable
v1 file contains the selected date, format, action and expiration. The original
note, identifiers and session stay in Atlas. Opening a draft is a separate
decision. A copied file remains readable after expiry or revocation.

## Export one revision

After searching, expand the result and choose **Export revision as JSON**. In the terminal, use `export 1 my-note.json` and select a new filename. Both hosts request a fresh permission check and save the same UTF-8 JSON bytes. Each record includes the format identifier `id.atlas-note.v1`, source and revision IDs, publication ID, and the original Unicode text. Downloaded snapshots stay with their recipients if the source grant is later revoked.

The format uses [RFC 8259 JSON](https://www.rfc-editor.org/rfc/rfc8259) and `application/json`. Keep the source, revision and publication identities together. The [Web Annotation Data Model](https://www.w3.org/TR/annotation-model/) distinguishes a source from a more specific target. An annotation exchange adapter would need an explicit identifier and selector mapping.

## Save a revision to a native graph

To enable graph export for the terminal, start it with both paths set to trusted absolute locations.

```sh
ID_GRAPH_BIN=/path/to/id ID_GRAPH_STORE=/path/to/private-collection id-atlas-notes text --port 18690
```

After a search, enter `graph 1` to save the first result. The terminal asks the service for the same fresh export permission as `export`. It checks the selected source and publication, then sends the approved JSON revision and three metadata assertions to [id graph apply](../../scripts/graph/README.md#one-proposal-two-hosts). Use the resulting ID with `id graph --store /path/to/private-collection show ID`.

Choose a separate private destination for each sharing scope. This is an explicit copy. A later grant revocation does not delete an exported copy. The exported text stays searchable by the portable graph companion.

## Retrieval and authority

The default launches the local ID session/grant helper when it is installed beside the app launcher. Its session tokens are checked by `DirectoryAuth` for every search and open; the `note-a@r2` grant is checked by `GrantSet` to construct Reader B's scope. Opaque search receipts bind to the exact session that produced them. In this mode, the service filters the local corpus through ID's exact Rust reader-scoped search/open interfaces. The optional `--atlas-binary /path/to/atlas-search` mode retains the isolated SQLite FTS fixture. The `--fixture` mode exercises ID's exact Rust reference with no Atlas process.

`notebook.json` supplies the two local sample note revisions and their publication IDs. Reader A's session publishes them into the app's visible corpus; Reader B's scope is derived from the exact object grant. Browser and terminal submit a session token, search text, an opaque receipt and a result index. The service resolves current policy before each search and open, and binds each receipt to its session. The helper stores a validated `GrantSetSnapshot` atomically at `--state PATH`; by default, the service uses `$XDG_STATE_HOME/atlas-notes/grants.json` or `~/.local/state/atlas-notes/grants.json`. Restart the service with the same state path to retain grant revocations. A policy file supplied with `--policy PATH` can still narrow the synthetic fixture reader's revision and edge lists.

The app binds to loopback and uses locally generated demo accounts; choosing Reader A or Reader B is a test harness, not account sign-in. The [local authoring scenario](https://github.com/developing-today/code/issues/21887) uses these demo sessions. Production sign-in remains outside its scope.

## Verification

From this app directory run `python3 -B verify_date.py -v` and, with
`playwright-core` and matching browsers installed, `node verify_date_browser.mjs`.
These tests use synthetic grants and search results with the actual Atlas Notes
HTTP service, terminal, web interface and Meeting Planner draft importer.

Run from the repo root with absolute executable paths. The policy oracle starts the real launcher, checks exact text access and links, rejects a forged receipt, changes reader policy, and proves that opening the previous hit fails.

```sh
python3 pkgs/id/apps/atlas-notes/verify_policy.py --binary /path/to/id-atlas-notes --atlas-binary /path/to/atlas-search
python3 pkgs/id/apps/atlas-notes/verify_policy.py --binary /path/to/id-atlas-notes
python3 pkgs/id/apps/atlas-notes/stdio/verify_session.py --port 18690 --binary /path/to/id-atlas-notes
python3 pkgs/id/apps/atlas-notes/verify_grant.py --binary /path/to/id-atlas-notes --access-binary /path/to/id-atlas-notes-access --session-atlas-binary /path/to/atlas-search --receipt /path/to/terminal-receipt.json
python3 pkgs/id/apps/atlas-notes/verify_grant.py --binary /path/to/id-atlas-notes --access-binary /path/to/id-atlas-notes-access --receipt /path/to/terminal-receipt.json
```

The named grant oracle is: Reader B's current session searches and opens exactly `note-a@r2`, and cannot see or open Reader A's unshared `note-b@r1`. The revocation oracle adds that a stale receipt is refused after Reader A revokes, a fresh search returns nothing, and the same denial and `note-b@r1` privacy hold after restart. `verify_hosts.sh` records independent browser and terminal JSON receipts under `target/fleet-output/atlas-notes/`.

With the app listening, the browser smoke runs from `pkgs/id/e2e` with `ATLAS_NOTES_BASE_URL=http://127.0.0.1:18690 npx playwright test -c atlas-notes.config.ts`.

## Manual assistive-device verification

Use the [Atlas Notes assistive-device task card](accessibility-task-card.md)
for a consistent software baseline, single-switch scan, and physical braille
run. The card does not replace the device receipts.

## Search from an HTML-only browser

Open `/atlas-notes`, follow **Search using basic HTML**, choose a local reader and submit the search form. Ranked results include the exact source, revision, match terms, provenance and permitted one-hop links. **Open exact revision** rechecks the current reader grant before displaying the note. This read surface uses native HTML forms and works with JavaScript disabled. The terminal or interactive web host can publish sample notes and manage grants on the same service.

The Playwright case in `e2e/atlas-notes/basic-html.spec.ts` disables JavaScript for the entire browser context. With a running loopback app, published sample notes, and Lynx installed, `ATLAS_NOTES_BASE_URL=http://127.0.0.1:18690 python3 pkgs/id/e2e/atlas-notes/lynx.py` exercises the same search and open operation with the Lynx client.

### Bounded Web Annotation exchange adapter

`web_annotation.export_collection(snapshot, collection_id, records, documents,
namespace=notebook_id)` exports one collection as a single Web Annotation page.
`web_annotation.import_collection(text, records, documents, namespace=notebook_id)`
returns a **new in-memory reference-only shelf snapshot and separate copied citation
records**. Re-export the returned pair to preserve collection/citation IDs, names,
tags and selectors. Use the same stable notebook namespace on both calls.

This is a Python library adapter, not a browser/terminal import command or a
cross-host synchronization service. It accepts only the canonical subset emitted
by this exporter, not arbitrary JSON-LD. Input/output are bounded to 1 MiB UTF-8,
100 annotations and 1,000 tag-body assignments. Unknown properties, duplicate JSON
keys/identities/tags, foreign namespaces, noncanonical IDs, mismatched targets or
selectors, and incomplete or excessive pages are refused as a whole.

The export omits the original citation digest, so the importer requires the
**original citation records separately**; it never fabricates a digest from the
current text. Both calls require documents freshly filtered by the caller's
current session permissions and invoke the existing citation resolver. Neither
call authenticates that caller-provided authority snapshot, writes to the shelf,
imports grants, or fetches remote contexts. Persist only the returned reference
snapshot after the eventual application-level authorization/merge step; citation
records and exchange JSON contain quotation text. Revocation makes new reads and
exports fail when fresh permitted documents exclude the source, but cannot recall
already exported copies. No cross-host or end-to-end authority claim is made here.

Run `python3 pkgs/id/apps/atlas-notes/verify_web_annotation.py` from the repo root
for the synthetic round-trip, boundary, malformed-input and current-access oracles.

### Find a private shelf collection

Run `python3 pkgs/id/apps/atlas-notes/shelf.py PATH --collections` from the repo root to see local
collection names and IDs without reading any source. If the page includes
`next_after`, pass that ID to `--after` for the next page. Use a returned ID
with `--collection ID` (without `--collections`) to list that collection's
opaque citation IDs. This does not grant access to the source or export the
shelf. Collection names are private metadata.

## Scheduled CI coverage

Scheduled and manual verification runs in the
[`id-check.yml`](../../../../.github/workflows/id-check.yml) workflow
(`41 8 * * *` UTC and `workflow_dispatch`):

- `guard` job (`timeout-minutes: 10`, runs on schedule and `workflow_dispatch`):
  runs `python3` on [`verify_shelf.py`](verify_shelf.py) and
  [`verify_web_annotation.py`](verify_web_annotation.py).
- `atlas-notes-hosts` job (`timeout-minutes: 60`, `workflow_dispatch` only):
  runs `bash` on [`verify_hosts.sh`](verify_hosts.sh).

See [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
for the repository-wide schedule inventory.

## Host ABI & Platform Contract

- Declares `[program] kind = "local-service"` (`source = "serve.py"`) with
  `[platforms] supported = []` in `app.toml`, explicitly opting out of the
  world-pane mux's legacy `roc-world` fallback.
- Exposes direct CLI (34 commands) and direct HTTP (`route = "/atlas-notes"`,
  `assets = ["web/index.html", "web/ui.js"]`) interfaces via the `id-atlas-notes`
  local-service launcher rather than a Roc Wasm or stdio guest module.
- Distinct from the Wasm guest contracts in
  [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (Plaza ABI v1)
  and [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)
  (Web Wasm ABI v1).
