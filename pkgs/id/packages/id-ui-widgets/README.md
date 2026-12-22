# Semantic UI widgets

Meter.project gives game and app renderers a shared resource reading
without deciding how to draw it. It retains the raw value and capacity,
reports any over-capacity amount, and caps visual fullness at 100%.
Hosts choose 1–128 segments; the return includes the number of full
segments and the fractional fill of the next segment in basis points.

An empty or full resource has its own band. Otherwise critical and
warning limits are inclusive and compared before display rounding. A
tiny positive value may round down visually, so use the raw value for
accessible text instead of interpreting an empty-looking bar as zero.
No color, time, game rules, labels, or rendering side effects are chosen
by the package.

QuestLog.project produces a bounded page of visible quest rows and
stable counts of current, ready and completed quests. Hidden rows are
not returned and do not affect these counts. A current filter includes
ready-to-turn-in quests; a completed filter includes done quests. Pinned
rows come first and original order is retained within each group.
Hosts choose visibility and quest progression themselves. This is a
presentation helper, not an authorization boundary or renderer.

Dialogue.project supplies stable semantic focus for up to 12 game choices.
Disabled choices remain present with their reason, but navigation skips
them and wraps among enabled choices. Missing or stale focus restarts at
the first enabled choice; all-disabled or empty choices have no focus.
Dialogue.choose validates the current choice table and returns a selected
identifier without sending any message or executing game effects. The
host owns visibility, rules, presentation, and authorization.

### Turn order

`TurnOrder.project(round, entries, active_id)` projects up to 64 entries in
the encounter's existing order. It retains waiting and out rows, counts
ready entries, and marks only an explicitly selected ready row as active.
Pass an empty ID for a phase with no actor. Stale, waiting, or out IDs are
rejected rather than picking a replacement. This helper does not sort
initiative, advance rounds, or apply actions.

### Message composer

`Composer.project(draft, max_bytes, access)` reports draft size and the
reason the compose button is not ready. Budget is 1–4096 UTF-8 bytes and
counts newlines and spaces as entered. Host states such as read-only or
an in-flight send take precedence. The result has no transport permission,
does not retain a draft, and never sends anything.

### Fictional inventory exchange review

`TradeReview.review` keeps the terms displayed for a nonempty two-sided
offer of up to 16 different items per side. `confirm` compares those terms
with the host's current offer, including trade ID, revision, direction,
item IDs and quantities. Changing display order alone is harmless.
This is a UI check, not acceptance authority: balance, inventory,
identity and atomic transaction checks still belong to the host.

### Equipment slots

`Equipment.project` makes a paper-doll panel from ordered slots, the
supplied gear, and equipped assignments. It keeps empty slots visible
and lists only compatible alternatives in supplied order. Invalid,
duplicate, or stale assignments are refused. It doesn't equip an item,
infer ownership, or change inventory.

`Dialogue.choose_row(prompt, choices, row, shown_id)` lets a host
resolve a numbered option against freshly supplied choices. Rows are
one-based and disabled rows retain their numbers. Pass the option ID
actually shown for that number: if a refreshed list moved or disabled
that choice, the helper refuses instead of selecting a different one.
It returns an ID only and does not bind keys or run game effects.

`QuestLog.page_containing(entries, filter, id, limit)` locates the
standard page containing a visible matching quest. It applies the
same filtering and pinned ordering as `project` and returns the
aligned offset with the page. A hidden, filtered-out or absent ID all
return `NotVisible`. This helps a host restore focus after a list update.

`TurnOrder.upcoming_ready(panel)` previews participants marked Ready
in projected order starting after the active row and wrapping once.
It omits the active, Waiting and Out rows. An idle panel keeps its
existing Ready order. Use this for display only; it does not advance
the turn or decide who can act.

`TradeReview.difference(review, current)` explains a revised fictional
inventory offer. It reports revision changes and per-side item quantity
changes, with zero representing a missing item. Modified and removed
lines follow the reviewed order, then new lines follow the current
order. Reordering alone produces no change. This is for display and
does not authorize or execute an exchange.

`Equipment.preview(row, Selection.Equip(gear_id))` or
`Selection.Unequip` reports the proposed before/after occupants for
one projected paper-doll slot. Missing and wrong-slot alternatives
are refused; selecting the current gear or clearing an empty slot
is unchanged. This is a display preview, not an equipment operation.

`QuestLog.project_index(entries, filter, index, limit)` is a zero-based
page projection for navigation controls. It clamps a stale page index
to the last matching page after a filter or list change. An empty result
has page count, index and offset zero. Its page summary retains visible
counts across filters. The original offset-based `project` is unchanged.

`Composer.replacement_budget(draft, start, end, insertion, max_bytes)`
previews the byte count, remaining capacity and overflow for a half-open
selection. Use UTF-8 byte offsets on codepoint boundaries, not UTF-16
indices or grapheme counts. It never constructs the edited draft and
does not imply the draft can be sent; keep using `project` for host
access and readiness.

`Meter.project_segments(value, capacity, thresholds, segments)`
adds renderer-ready fill values in basis points (0–10,000) to the
same meter projection. Full segments come first, at most one is
partially filled, and unfilled segments remain present as zeros.
Rendering style and accessibility labels still belong to the host.

`TurnOrder.transition(before, after)` summarizes two projected panels
for display or accessibility announcements. It notices round and active
participant changes, participant additions/removals and status changes.
Pure reorder and label edits are not turn transitions. Neither panel nor
the underlying encounter is changed.

`Dialogue.focused_row(panel)` returns the one-based displayed index for
the focused enabled choice. Disabled entries keep their display position.
This reports focus only; use `choose_row` with fresh choices to activate.

`Meter.transition(before, after)` reports the signed change in displayed
fill basis points and separate changes in semantic band, overflow, and
display scale. A capacity or segment change is flagged so a renderer may
reset rather than animate against the old scale.

`QuestLog.adjacent(entries, filter, anchor, direction)` moves one row in
the same pinned-first order as projected pages, without wrapping. Hidden,
filtered-out, and missing anchors return the same `NotVisible` error.
`Boundary` means the visible anchor has no adjacent row in the requested
direction. The helper does not choose which quests a caller may see.
## Exported constants, helpers, and nominal types

The prose above covers the primary projection and transition entry points. Each
module also exports the following helpers, constants, and nominal types:

- `Meter`
  - Types: `Thresholds := { critical_bps, warning_bps }`, `Band := [Empty, Critical, Low, Normal, Full]`, `Projection`, `Failure := [BadCapacity, BadThresholds, BadSegments]`, `Segmented := { meter, fills }`, `Transition := { change_bps, band_changed, overflow_changed, scale_changed }`.
- `QuestLog`
  - Constants: `max_entries : U64`, `max_page_size : U64`.
  - Helpers: `has_more : Page -> Bool`, `visible_total : Page -> U64`, `is_empty_page : Page -> Bool`, `objectives_complete : Entry -> Bool`.
  - Types: `Status := [Hidden, Active, Ready, Done]`, `Filter := [Current, Completed, All]`, `Entry`, `Page`, `Failure := [TooManyEntries, BadPageSize, BadEntry, DuplicateId]`, `LocatedPage := { offset, page }`, `LocateFailure := [Projection(Failure), NotVisible]`, `IndexedPage := { index, page_count, offset, page }`, `Direction := [Next, Previous]`, `NavigateFailure := [Projection(Failure), NotVisible, Boundary]`.
- `Dialogue`
  - Constants: `max_choices : U64`.
  - Helpers: `enabled_count : Panel -> U64`, `disabled_count : Panel -> U64`, `has_enabled_choices : Panel -> Bool`, `focused_id : Panel -> Try(Str, [NoFocus])`.
  - Types: `Availability := [Enabled, Disabled(Str)]`, `Choice := { id, label, availability }`, `Cursor := [Stay, Next, Previous]`, `Focus := [None, On(Str)]`, `Panel := { prompt, choices, focus }`, `Failure := [BadPrompt, TooManyChoices, BadChoice, DuplicateId, Unavailable]`.
- `TurnOrder`
  - Constants: `max_entries : U64`.
  - Helpers: `has_active : Panel -> Bool`, `active_entry : Panel -> Try(Entry, [NoActive])`, `waiting_count : Panel -> U64`, `out_count : Panel -> U64`.
  - Types: `Status := [Ready, Waiting, Out]`, `Entry := { id, label, status }`, `Row`, `Panel := { round, rows, ready }`, `Failure := [BadRound, TooManyEntries, BadEntry, DuplicateId, InvalidActive]`, `StatusChange := { id, before, after }`, `Transition`.
- `Composer`
  - Constants: `max_limit : U64`.
  - Helpers: `can_send : Panel -> Bool`, `is_blocked : Panel -> Bool`, `is_overflowing : Panel -> Bool`.
  - Types: `Access := [Writable, NoConversation, ReadOnly, Sending]`, `Status := [Ready, NoConversation, ReadOnly, AlreadySending, Empty, TooLong]`, `Panel := { bytes, remaining, overflow, status }`, `Failure := [BadLimit]`, `ReplacementBudget := { bytes, remaining, overflow }`, `ReplacementFailure := [BadLimit, InvalidRange, SplitCodepoint]`.
- `TradeReview`
  - Helpers: `total_units : List(Line) -> U64`, `give_units : Offer -> U64`, `receive_units : Offer -> U64`, `line_count : Offer -> U64`, `matches : Review, Offer -> Bool`.
  - Types: `Line := { item, units }`, `Offer := { trade_id, revision, give, receive }`, `Review`, `Failure := [BadTradeId, EmptySide, TooManyItems, BadLine, DuplicateItem, ChangedOffer]`, `Change := { item, previous, current }`, `Difference := { revision_changed, give, receive }`.
- `Equipment`
  - Helpers: `is_equipped : Row -> Bool`, `has_alternatives : Row -> Bool`, `equipped_count : List(Row) -> U64`, `empty_slot_count : List(Row) -> U64`, `find_row : List(Row), Str -> Try(Row, [NotFound])`.
  - Types: `Slot := { id, label }`, `Gear := { id, label, slot }`, `Assignment := { slot, gear }`, `Occupant := [Empty, Equipped(Gear)]`, `Row`, `Failure := [TooManyRows, BadText, DuplicateSlot, DuplicateGear, InvalidAssignment]`, `Selection`, `Preview := { slot, before, after }`, `PreviewFailure := [Unchanged, MissingAlternative]`.
