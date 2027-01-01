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

### Fictional auction ticker

`AuctionTicker.project(phase, rows)` projects up to 64 host-selected
fictional inventory offers. Rows stay in the order supplied. The
highest positive amount is displayed as the lead; ties retain the
first row in that same order. A closed snapshot can still display its
lead, and an empty snapshot has no lead.

Use `AuctionTicker.leading_rows(panel)` to show every visible row tied
for the highest amount, still in host order. An empty panel returns an
empty list; a closed panel still shows its tied rows. Use this list to
label a tie, not to infer winners or change inventory.

If the host decides who wins by submission time, pass that order
explicitly. The projection does not infer time, visibility, or who is
allowed to act. Use the host's authoritative result for any inventory
change; displaying a leading bid does not reserve or transfer anything.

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

### Announce turn-order changes

After a new encounter snapshot validates, compare it with the last
displayed panel using `TurnOrder.transition(previous, current)`.
Announce the current round or active participant when their change
flags are set. Resolve a newly active participant from the current
panel; an empty active entry means nobody has the turn.

Join additions and status changes to rows in the current snapshot.
For removals, use labels from the previous snapshot, since they no
longer exist in the current one. A label edit or reorder alone does
not produce these events: redraw the rows without announcing a turn
or status change. This is a comparison of two snapshots, not a log
of any intervening actions.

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

### Module constants and panel queries

- `Composer`: `max_limit` (`4096` UTF-8 bytes); `can_send(panel)` is true only
  for `Status.Ready`; `is_blocked(panel)` is true for `NoConversation`,
  `ReadOnly`, and `AlreadySending`; `is_overflowing(panel)` checks
  `panel.overflow > 0`.
- `Dialogue`: `max_choices` (`12`); `enabled_count(panel)`,
  `disabled_count(panel)`, and `has_enabled_choices(panel)` inspect choice
  availability; `focused_id(panel)` returns `Try(Str, [NoFocus])`.
- `Equipment`: `is_equipped(row)` and `has_alternatives(row)` inspect one
  projected slot; `equipped_count(rows)` and `empty_slot_count(rows)` summarize
  a slot list; `find_row(rows, slot_id)` returns `Try(Row, [NotFound])`.
- `QuestLog`: `max_entries` (`256`) and `max_page_size` (`64`);
  `has_more(page)` checks `page.remaining > 0`; `visible_total(page)` sums
  `page.current + page.completed`; `is_empty_page(page)` checks for zero rows;
  `objectives_complete(entry)` checks `objectives_total > 0` and
  `objectives_done == objectives_total`.
- `TradeReview`: `total_units(lines)`, `give_units(offer)`,
  `receive_units(offer)`, and `line_count(offer)` summarize offer quantities
  and line counts; `matches(review, current)` returns a boolean equivalent of
  `confirm`.
- `TurnOrder`: `max_entries` (`64`); `has_active(panel)` and
  `active_entry(panel)` (`Try(Entry, [NoActive])`) inspect the active actor;
  `waiting_count(panel)` and `out_count(panel)` count `Waiting` and `Out` rows.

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

### Preserve quest focus across updates

Store the selected quest ID independently of the page index. After
changing a filter, refreshing quest data, or reordering pinned rows,
call `page_containing` with the current list and filter. On success,
render the returned page and keep focus on that ID, even if its page
changed. When a key press also needs the destination page, call
`QuestLog.adjacent_page(entries, filter, anchor, direction, limit)`.
It validates and orders the visible quests once, then returns the selected
row, its aligned page offset, and the page to render. Use `adjacent` if
you only need the new row. In either case, `Boundary` leaves the current
focus in place, and `NotVisible` means the anchor is no longer selectable.

If the old ID is no longer visible, use `project_index` to clamp the
requested page. Clear the stale selection and let the host decide
whether to focus the first visible row or the filter controls. For
an empty result, keep focus on the controls. A projection error is
different from a missing selection; do not treat malformed data as
an empty successful page.

### Character creation draft

`CharacterCard.project(draft)` reports ordered missing fields (name,
archetype, appearance) for a draft that can still be displayed. Pass
`CharacterCard.Choice.Unpicked` until a choice exists. A picked label
cannot be empty or ASCII-space-only. A name may be blank while editing,
but it does not count toward readiness. Names are limited to 80 UTF-8
bytes and picked labels to 96; ASCII control characters are refused.

Use the returned `ready` to control the visual state of a create button,
not to authorize creation. The host still verifies availability, avatar
and class rules, and confirmation. The card renders no content itself.

### Refresh an equipment preview

Keep the slot ID and selected gear ID in view state, not indices from the
previous list. After gear or assignments change, call `Equipment.project`
again and recover the slot with `Equipment.find_row`. Pass only that
fresh row to `Equipment.preview`. If the row or alternative disappeared,
discard the preview and ask the player to choose again. An unchanged
preview needs no equipment command.

On confirmation, use the same stable IDs with the host's equipment
command and render its result. The preview does not reserve the item or
check whether the host can still equip it.

## Exported Module Surface

- **[`Meter`](Meter.roc)** (types: `Thresholds`, `Band`, `Projection`, `Failure`, `Segmented`, `Transition`): `max_capacity`, `max_segments`, `project`, `project_segments`, `transition`, `is_empty`, `is_full`, `is_overflowing`, `needs_attention`, `remaining`, `fill_percent`.
- **[`QuestLog`](QuestLog.roc)** (types: `Status`, `Filter`, `Entry`, `Page`, `Failure`, `LocatedPage`, `LocateFailure`, `IndexedPage`, `Direction`, `NavigateFailure`, `FocusedPage`): `max_entries`, `max_page_size`, `max_id_bytes` (`64`), `max_title_bytes` (`160`), `max_objectives` (`99`), `project`, `page_containing`, `project_index`, `adjacent`, `adjacent_page`, `has_more`, `visible_total`, `is_empty_page`, `pinned_count`, `find_on_page` (`NotFound`), `objectives_complete`, `objectives_remaining`, `remaining_objectives`, `total_pages`, `progress_percent`, `is_ready`, `is_hidden`.
- **[`Dialogue`](Dialogue.roc)** (types: `Availability`, `Choice`, `Cursor`, `Focus`, `Panel`, `Failure`): `max_choices`, `project`, `choose`, `choose_row`, `choice_count`, `enabled_count`, `disabled_count`, `enabled_ids`, `has_enabled_choices`, `is_focused`, `focused_id` (`NoFocus`), `focused_row`, `row_for_id` (`NotFound`).
- **[`TurnOrder`](TurnOrder.roc)** (types: `Status`, `Entry`, `Row`, `Panel`, `Failure`, `StatusChange`, `Transition`): `max_entries`, `max_id_bytes` (`48`), `max_label_bytes` (`160`), `project`, `upcoming_ready`, `transition`, `has_active`, `is_idle`, `active_entry` (`NoActive`), `waiting_count`, `out_count`, `total_count`, `is_empty`, `find_row`, `next_ready` (`NoUpcoming`).
- **[`Composer`](Composer.roc)** (types: `Access`, `Status`, `Panel`, `Failure`, `ReplacementBudget`, `ReplacementFailure`): `max_limit`, `project`, `replacement_budget`, `can_send`, `is_blocked`, `is_overflowing`, `is_empty`, `is_writable`, `is_valid_limit`, `used_bps`.
- **[`TradeReview`](TradeReview.roc)** (types: `Line`, `Offer`, `Review`, `Failure`, `Change`, `Difference`): `max_id_bytes` (`48`), `max_items_per_side` (`16`), `max_units_per_line` (`999`), `review`, `confirm`, `difference`, `total_units`, `give_units`, `receive_units`, `line_count`, `find_line` (`NotFound`), `units_for_item`, `has_item`, `same_terms`, `matches`, `is_unchanged`, `change_count`, `has_side_changes`, `is_added`, `is_removed`.
- **[`Equipment`](Equipment.roc)** (types: `Slot`, `Gear`, `Assignment`, `Occupant`, `Row`, `Failure`, `Selection`, `Preview`, `PreviewFailure`): `max_slots` (`12`), `max_inventory` (`48`), `max_id_bytes` (`48`), `max_label_bytes` (`160`), `project`, `preview`, `find_row`, `is_equipped`, `has_alternatives`, `equipped_count`, `empty_slot_count`, `equipped_gear` (`NotEquipped`), `alternative_count`, `total_alternatives`, `is_preview_swap`.
- **[`CharacterCard`](CharacterCard.roc)** (types: `Choice`, `Field`, `Draft`, `Card`, `Failure`): `project`.
- **[`AuctionTicker`](AuctionTicker.roc)** (types: `Phase`, `Row`, `Lead`, `Panel`, `Failure`): `project`, `leading_rows`.

## Testing

From the repository root with the pinned Roc toolchain:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-ui-widgets/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-ui-widgets/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-ui-widgets/tests/package.roc
```

The [package manifest](package.roc) includes 17 inline `expect` checks across the 9 library modules ([`TradeReview.roc`](TradeReview.roc) 5, [`Equipment.roc`](Equipment.roc) 3, [`QuestLog.roc`](QuestLog.roc) 3, [`Dialogue.roc`](Dialogue.roc) 2, [`TurnOrder.roc`](TurnOrder.roc) 2, [`Composer.roc`](Composer.roc) 1, [`Meter.roc`](Meter.roc) 1, and 0 in [`CharacterCard.roc`](CharacterCard.roc) and [`AuctionTicker.roc`](AuctionTicker.roc)), and the [consumer suite](tests/package.roc) (`widgets: "../package.roc"`) exposes 9 test modules with 76 `expect`s (93 total):

- [`tests/Consumer.roc`](tests/Consumer.roc) (11 `expect`s)
- [`tests/QuestConsumer.roc`](tests/QuestConsumer.roc) (14 `expect`s)
- [`tests/DialogueConsumer.roc`](tests/DialogueConsumer.roc) (10 `expect`s)
- [`tests/TurnConsumer.roc`](tests/TurnConsumer.roc) (9 `expect`s)
- [`tests/ComposerConsumer.roc`](tests/ComposerConsumer.roc) (8 `expect`s)
- [`tests/TradeConsumer.roc`](tests/TradeConsumer.roc) (8 `expect`s)
- [`tests/EquipmentConsumer.roc`](tests/EquipmentConsumer.roc) (8 `expect`s)
- [`tests/CharacterConsumer.roc`](tests/CharacterConsumer.roc) (4 `expect`s)
- [`tests/AuctionConsumer.roc`](tests/AuctionConsumer.roc) (4 `expect`s)

## Host ABI & Platform Contract

`id-ui-widgets` is a pure Roc library package declared in [`package.roc`](./package.roc) with exported modules `[Meter, QuestLog, Dialogue, TurnOrder, Composer, TradeReview, Equipment, CharacterCard, AuctionTicker]` and an empty dependency map (`{}`). It imports no host platform, declares no runtime capabilities or `wants` manifest entries, and performs no direct host I/O.

Any guest application that depends on this package remains responsible for its own `app.toml` capability declarations and host ABI wiring as specified in [`ABI.md`](../../examples/roc-world/ABI.md) and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).

## Scheduled CI & Fleet Registry

Recurring CI checks for `pkgs/id` packages are cataloged in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — daily at `07:17 UTC` (`17 7 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — daily at `08:41 UTC` (`41 8 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`60` min).
