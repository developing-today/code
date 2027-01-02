## 2025-02-24 - [Avoid O(N) Search Highlight Traversals]

**Learning:** Counting match highlights in ProseMirror search by repeatedly calling `findNext` performs an O(N) document traversal per match, which becomes a severe bottleneck (e.g. 1.7s for 10k matches) when document sizes scale or searches are frequent. `prosemirror-search` already computes a `DecorationSet` internally containing all matches.
**Action:** Always use `getMatchHighlights(view.state).find()` to retrieve search matches in O(1) time instead of iterating manually over the document with `findNext` or `findNextNoWrap`.

## 2026-10-25 - [Cache ProseMirror DOM Coordinate Measurements]

**Learning:** `EditorView.coordsAtPos()` queries DOM layout/geometry and triggers browser reflows. Calling it repeatedly per remote cursor in `createCursorDecorations` (for same-line check, line Y-position grouping, and horizontal overlap clustering) results in redundant layout reads during collaborative editor updates.
**Action:** Cache `view.coordsAtPos` calls per synchronous decoration calculation pass in a `Map<number, Coords | null>` to reduce DOM layout reads by ~75% while keeping calculations strictly scoped to the current render pass.

## 2026-10-27 - [Leverage Sorted Line Starts for O(log N) Range Slicing]

**Learning:** Line start position arrays in editors are strictly monotonically increasing. Using `lineStarts.includes()` or `Array.prototype.filter()` iterates over the entire document's lines (O(N) time and O(N) allocations), and nested calls like `filter` with `indexOf` create O(N^2) bottlenecks.
**Action:** Use binary search to locate line boundaries in O(log N) time and `Array.prototype.slice()` to extract selected line ranges in O(M) time without full array scans.

## 2026-10-31 - [Lazy Subject Kind Resolution in Event Store Searches]

**Learning:** `search_store_terms` eager-loaded `store.event_by_id` for every unique subject in live claims up front even when no `Term::SubjectKind` query term was present. In addition to O(subjects) redundant database reads per search, unrelated unreadable or unindexed events aborted pure name/author searches with errors.
**Action:** Always check whether query terms actually require subject kind resolution before opening store transactions, and lazily resolve and memoize kinds on demand within kind-filtering closures.

## 2026-11-04 - [Per-cell Intl.Segmenter validation dominates the world screen renderer]

**Learning:** `renderWorldSurface` in `pkgs/id/web/src/world-surface.ts` validated every cell of a 120x50 world frame with `Intl.Segmenter.segment()` plus the unicode-width regexes (`\p{Mn}`, `\p{Grapheme_Extend}`) — ~120k segmentations per second at 20 frames/s. On the ASCII path this is pure overhead: a single code unit in U+0020..U+007E is always exactly one grapheme and one column wide. Measured in Bun/JSC, per-frame validation + colour CPU for a full 6000-cell frame fell from 60–169 ms to 2–3 ms (30–55x). Full-render timings in happy-dom are useless for judging this: element creation dominates (hundreds of ms with 4x run-to-run noise) and is unchanged by the fix.
**Action:** In hot render loops, fingerprint the common value class (ASCII / single code unit) and take a constant-time fast path before calling Intl or unicode-regex machinery; keep the general path for everything else. Benchmark the CPU component with `document.createElement` stubbed, not happy-dom's DOM.

## 2026-11-15 - [Single-scalar fast path and O(log n) range lookups in world-surface]

**Learning:** The earlier ASCII fast path left three range tables (`WIDE_RANGES`, `TEXT_PRESENTATION_RANGES`, `EMOJI_PRESENTATION_SEQ_RANGES`) scanned linearly via `.some()` — ~1.5-2 µs per lookup — and left every non-ASCII single scalar (box-drawing borders, accented Latin, CJK, emoji) on the Intl.Segmenter path. A full 120x50 box-drawing frame therefore took ~52 ms instead of ~2 ms. Two invariants make the fix safe: every single Unicode scalar value is exactly one grapheme cluster (verified exhaustively over U+0000..U+10FFFF against Intl.Segmenter), and all three range tables are sorted and disjoint (verified by construction). The single exception is U+200D, whose graphemeWidth shortcut returns 1 while codePointWidth returns 0, so it must stay on the general path. Flattening the tables into `Int32Array` and binary-searching removes the per-comparison array destructuring that made `.some()` so slow.
**Action:** When a range table is sorted and queried per hot cell, flatten it to `Int32Array` and binary-search it; extend single-code-unit fast paths to all single scalars (not just ASCII), excluding only the code points whose width semantics diverge between the fast and general paths. Verify equivalence exhaustively over the full code-point space before shipping.

## 2026-11-16 - [Client-keyed plain objects silently drop `__proto__`]

**Learning:** Count maps keyed by client strings (`probe.foreignSeen[r] = ...` in `pm-stack/aggregator/src/push.ts`) never record a `"__proto__"` key: assignment hits the prototype setter instead of creating an own property, so the count silently vanishes. The sibling `mergeClasses` in `alerts.ts` takes arbitrary client keys the same way and has the same latent trap.
**Action:** When bounding/capping client-keyed `Record<string, number>` maps, explicitly skip `__proto__` (and gate new-key checks on `Object.hasOwn`, not `in`); consider `Map` for new code.

## 2026-11-16 - [Shared laptop checkout: diffs are not all yours]

**Learning:** The dispatch laptop checkout hosts concurrent lanes: `pkgs/id/web/src/image-browser.*` modifications and a `.Jules/palette.md` edit appeared in `git status` mid-run from another lane, after the run started clean.
**Action:** Re-check `git status` right before committing and commit exact file paths only — never `git add .`.

## 2026-11-21 - [Bounded replay windows can still have quadratic admission cost]

**Learning:** `ReplayGuard::accept` scanned its full nonce map both to expire entries and to count one key's entries. The 4,096-entry cap bounded memory but still made filling a window quadratic in accepted requests.
**Action:** For bounded replay windows with per-key limits, keep expirations ordered and maintain per-key counts so normal admission avoids whole-map scans.

## 2026-11-29 - [Provider-table replacement had two world scans, not one]

**Learning:** `ProviderTable::apply_announcement` paid O(hashes in world) twice per complete announcement: the removal loop over every hash map, and the `retain` that dropped empty maps afterwards. Adding a (world, endpoint) reverse index fixed the loop, but the retain alone kept 2,000 announcements over a 20,000-row world at 1.58s (baseline 10.60s, same harness); dropping only the maps the removal emptied brought it to 0.99s, where the remaining cost is the per-announced-hash insert/remove floor.
**Action:** When eliminating a scan, check the same function for sibling whole-collection passes (retain/remove sweeps) — the asymptotic cost hides in the cleanup pass, not just the obvious loop.

## 2026-12-08 - [Concurrent console reads duplicate the store token fetch; batch them instead]

**Learning:** `Ops.queueCounts()` and `Ops.queueList()` each make their own `/v2/pipeline` POST, and each lazily fetches the queue-store token through the fleet binary. `Promise.all` on them would still be two asks and, on a cold `Ops`, two concurrent secret subprocesses. `Ops.reads([...])` already carries several SELECTs in one pipeline, so batching the two statements is one HTTP ask, one token fetch and one ask deadline.
**Action:** When one console screen needs independent queue reads, build their statements and send them in one `Ops.reads` call (see `queuePage`); reserve `Promise.all` for reads that must reach different services.

## 2026-12-09 - [Screen v2 patch apply re-validated a whole surface that was valid by construction]

**Learning:** `applyScreenPatchV2` ran `isValidScreenSurfaceV2` on the previous surface, then applied the patch (validating every incoming cell), then ran `isValidScreenSurfaceV2` again on the result. The second pass rescanned all cells even though the result cannot be invalid: unchanged cells were validated as input, replaced cells were validated individually, and dimensions/version are untouched. That is one full O(width*height) cell-validation pass per patch — ~117 µs → ~59 µs for a 3-cell patch on a 120x50 frame in a Bun microbenchmark, i.e. roughly half the validation cost of every frame update.
**Action:** For a pure transform over an already-validated input plus individually validated replacements, prove the result valid by construction and return it directly; reserve a full re-validation for inputs that are not already validated in the same call.

## 2026-12-13 - [Activity checkpoint timestamps belong at the batch boundary]

**Learning:** `IngestionStore.ingestSerialized` persists once per delivery batch, but formatted `updatedAt` on every accepted or duplicate delivery. On a 2,000-item replay batch, that per-item ISO timestamp work accounted for most benchmark time; moving it to the persistence boundary reduced the same replay benchmark from 48.9 ms to 8.7 ms.
**Action:** In batched ingestion paths that persist one final checkpoint, update touched checkpoints once at the batch boundary instead of formatting a timestamp in the delivery loop.

## 2027-01-02 - [Screen patches rebuilt the whole grid for a few changed cells]

**Learning:** `applyScreenPatchAndRender` applied a (usually tiny) patch to the surface and then called `renderWorldSurface`, which validated and recreated every span of up to 6,000 cells — `createElement`, five inline-style writes and a DOM insert per cell, on every incoming screen frame. In happy-dom the same 3-cell patch cost ~80 ms as a full rebuild versus ~0.05 ms when the affected spans are updated in place; in a real browser the absolute numbers are smaller but the structural cost (6,000 element creations versus zero) is the same. Safe in-place updates require the cached render to be the exact `previous` surface, the grid still attached to the same root, and every touched index to be a one-column cell in both old and new surfaces; any wide glyph, continuation cell or invalid cell must fall back to the full renderer so validation and layout stay exact.

**Action:** When a renderer rebuilds a large DOM for small deltas, cache the element-per-index mapping from the last full render and update only changed nodes whose layout role is unchanged. Keep the full renderer as the fallback for structural changes and unknown roots, and share the per-cell validation helpers between both paths so verdicts cannot drift.

## 2026-12-16 - [Avoid per-cell schema arrays in binary screen decoding]

**Learning:** `decodeCell` and its tagged v2 counterpart run once per decoded screen cell. Building `Object.keys`, a new allowed-key array, and a sliced required-key array for every cell added measurable overhead on a realistic 6,000-cell frame: 3.091 ms median before the change versus 2.292 ms after it on the same local Bun run.
**Action:** In hot record decoders, keep strict unknown-key checks but iterate own enumerable keys without per-record arrays; verify both the golden wire values and rejection of unknown fields, and profile a full-sized frame rather than a single cell.
