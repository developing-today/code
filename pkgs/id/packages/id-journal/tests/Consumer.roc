# ABI.md Boundary Note (2026-12-31, Run 214):
# - Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
#   `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
#   and `pkgs/id/examples/roc-stdio/platform.roc`.
# - Pure Roc test module (`Consumer`); declares no FFI exports,
#   host shims, or Roc platform bindings (zero ABI drift).
# - Refs #20792, Refs #20785.
import journal.Journal

Consumer := {}.{}

## Oracle: a request is a projection of the immutable handle plus codec(entry).
## Exhaustive property corpus: every U8 payload x genesis and three heads.
cursors : List(Try(Str, [Genesis]))
cursors = [Err(Genesis), Ok("head-1"), Ok("head-2"), Ok("root")]

check_bytes : Try(Str, [Genesis]), U16 -> Bool
check_bytes = |cursor, value| {
    payload = value.to_u8_wrap()
    byte_handle : Journal.JournalHandle(U8)
    byte_handle = Journal.open("root", cursor, |byte| [byte])
    request : Journal.AppendRequest
    request = Journal.append(byte_handle, payload)
    matches = request.starting_id == "root" and request.previous_id == cursor and
        request.entry_cbor == [payload] and byte_handle.latest_id == cursor
    matches and if value == 255 { Bool.True } else { check_bytes(cursor, value + 1) }
}

expect List.all(cursors, |cursor| check_bytes(cursor, 0))

## Oracle: concrete record codec, not a raw-string/untyped entry escape hatch.
Entry := { title : Str, ordinal : U8 }.{}
encode : Entry -> List(U8)
encode = |entry| List.append(Str.to_utf8(entry.title), entry.ordinal)

handle : Journal.JournalHandle(Entry)
handle = Journal.open("another-root", Ok("existing-head"), encode)

expect {
    request = Journal.append(handle, { title: "hello", ordinal: 7 })
    request.starting_id == "another-root" and
        request.previous_id == Ok("existing-head") and
        request.entry_cbor == [104, 101, 108, 108, 111, 7]
}

## Oracle: descriptor construction does not advance optimistic state.
expect {
    first = Journal.append(handle, { title: "a", ordinal: 1 })
    second = Journal.append(handle, { title: "b", ordinal: 2 })
    first.previous_id == second.previous_id and handle.latest_id == Ok("existing-head")
}

expect {
    sample_receipt : Journal.AppendReceipt
    sample_receipt = { starting_id: "another-root", previous_id: Ok("existing-head"), appended_id: "head-2" }
    match Journal.reopen_at_receipt(handle, sample_receipt) {
        Ok(next) => {
            request = Journal.append(next, { title: "b", ordinal: 2 })
            request.starting_id == "another-root" and request.previous_id == Ok("head-2") and
                request.entry_cbor == [98, 2] and handle.latest_id == Ok("existing-head")
        }
        _ => Bool.False
    }
}

expect {
    sample_receipt : Journal.AppendReceipt
    sample_receipt = { starting_id: "different-root", previous_id: Ok("existing-head"), appended_id: "head-2" }
    match Journal.reopen_at_receipt(handle, sample_receipt) {
        Err(DifferentJournal) => Bool.True
        _ => Bool.False
    }
}

expect {
    sample_receipt : Journal.AppendReceipt
    sample_receipt = { starting_id: "another-root", previous_id: Ok("older-head"), appended_id: "head-2" }
    match Journal.reopen_at_receipt(handle, sample_receipt) {
        Err(StalePredecessor) => Bool.True
        _ => Bool.False
    }
}

receipt : Str, Try(Str, [Genesis]), Str -> Journal.AppendReceipt
receipt = |starting_id, previous_id, appended_id| { starting_id, previous_id, appended_id }

genesis : Journal.JournalHandle(Entry)
genesis = Journal.open("another-root", Err(Genesis), encode)

first_receipt : Journal.AppendReceipt
first_receipt = receipt("another-root", Err(Genesis), "head-1")

second_receipt : Journal.AppendReceipt
second_receipt = receipt("another-root", Ok("head-1"), "head-2")

expect match Journal.reopen_at_receipts(genesis, [first_receipt, second_receipt]) {
    Ok(last) => {
        request = Journal.append(last, { title: "z", ordinal: 8 })
        request.previous_id == Ok("head-2") and request.starting_id == "another-root" and
            request.entry_cbor == [122, 8] and genesis.latest_id == Err(Genesis)
    }
    _ => Bool.False
}

expect match Journal.reopen_at_receipts(handle, []) {
    Ok(last) => last.latest_id == handle.latest_id and last.starting_id == handle.starting_id
    _ => Bool.False
}

expect match Journal.reopen_at_receipts(genesis, [second_receipt, first_receipt]) {
    Err(StalePredecessorAt(0)) => Bool.True
    _ => Bool.False
}

expect {
    wrong = receipt("another-root", Ok("other-head"), "unused")
    match Journal.reopen_at_receipts(genesis, [first_receipt, wrong, second_receipt]) {
        Err(StalePredecessorAt(1)) => genesis.latest_id == Err(Genesis)
        _ => Bool.False
    }
}

expect {
    wrong = receipt("other-root", Ok("head-1"), "unused")
    match Journal.reopen_at_receipts(genesis, [first_receipt, wrong, second_receipt]) {
        Err(DifferentJournalAt(1)) => Bool.True
        _ => Bool.False
    }
}

expect match Journal.reopen_at_receipts(genesis, [first_receipt, second_receipt, second_receipt]) {
    Err(StalePredecessorAt(2)) => Bool.True
    _ => Bool.False
}

expect match Journal.reopen_at_receipts_with_limit(genesis, [first_receipt, second_receipt], 2) {
    Ok(last) => last.latest_id == Ok("head-2") and genesis.latest_id == Err(Genesis)
    _ => Bool.False
}

expect match Journal.reopen_at_receipts_with_limit(genesis, [first_receipt, second_receipt], 1) {
    Err(TooManyReceipts) => genesis.latest_id == Err(Genesis)
    _ => Bool.False
}

expect match Journal.reopen_at_receipts_with_limit(genesis, [second_receipt, first_receipt], 1) {
    Err(TooManyReceipts) => Bool.True
    _ => Bool.False
}

expect match Journal.reopen_at_receipts_with_limit(genesis, [second_receipt, first_receipt], 2) {
    Err(StalePredecessorAt(0)) => Bool.True
    _ => Bool.False
}

expect match Journal.reopen_at_receipts_with_limit(handle, [], 0) {
    Ok(last) => last.latest_id == handle.latest_id and last.starting_id == handle.starting_id
    _ => Bool.False
}

expect {
    wrong = receipt("other-root", Ok("head-1"), "unused")
    match Journal.reopen_at_receipts_with_limit(genesis, [first_receipt, wrong], 2) {
        Err(DifferentJournalAt(1)) => Bool.True
        _ => Bool.False
    }
}

expect match Journal.append_with_limit(handle, { title: "Café", ordinal: 9 }, 6) {
    Ok(request) => request.starting_id == "another-root" and request.previous_id == Ok("existing-head") and
        request.entry_cbor == [67, 97, 102, 195, 169, 9] and handle.latest_id == Ok("existing-head")
    Err(_) => Bool.False
}

expect match Journal.append_with_limit(handle, { title: "Café", ordinal: 9 }, 5) {
    Err(EntryTooLarge(6)) => handle.latest_id == Ok("existing-head")
    _ => Bool.False
}

expect match Journal.append_with_limit(genesis, { title: "", ordinal: 1 }, 0) {
    Err(EntryTooLarge(1)) => genesis.latest_id == Err(Genesis)
    _ => Bool.False
}

expect {
    untouched : Journal.JournalHandle(U8)
    untouched = Journal.open("another-root", Err(Genesis), |_| [])
    match Journal.append_with_limit(untouched, 0.U8, 0) {
        Ok(request) => request.entry_cbor == [] and request.previous_id == Err(Genesis)
        Err(_) => Bool.False
    }
}

expect match Journal.reopen_to_expected_head(genesis, [first_receipt, second_receipt], 2, Ok("head-2")) {
    Ok(last) => (Journal.append(last, { title: "n", ordinal: 9 })).previous_id == Ok("head-2")
    _ => Bool.False
}

expect match Journal.reopen_to_expected_head(genesis, [first_receipt], 2, Ok("head-2")) {
    Err(UnexpectedHead) => genesis.latest_id == Err(Genesis)
    _ => Bool.False
}

expect match Journal.reopen_to_expected_head(genesis, [], 0, Err(Genesis)) {
    Ok(last) => last.latest_id == Err(Genesis)
    _ => Bool.False
}

expect match Journal.reopen_to_expected_head(genesis, [second_receipt, first_receipt], 1, Ok("head-9")) {
    Err(TooManyReceipts) => Bool.True
    _ => Bool.False
}

expect match Journal.reopen_to_expected_head(genesis, [second_receipt], 2, Ok("head-9")) {
    Err(StalePredecessorAt(0)) => Bool.True
    _ => Bool.False
}

expect {
    suffix = [
        receipt("another-root", Ok("existing-head"), "resumed-1"),
        receipt("another-root", Ok("resumed-1"), "resumed-2"),
    ]
    match Journal.reopen_to_expected_head(handle, suffix, 2, Ok("resumed-2")) {
        Ok(last) => {
            before = Journal.append(handle, { title: "Café", ordinal: 19 })
            after = Journal.append(last, { title: "Café", ordinal: 19 })
            before.previous_id == Ok("existing-head") and after.previous_id == Ok("resumed-2") and
                after.starting_id == "another-root" and after.entry_cbor == [67, 97, 102, 195, 169, 19]
        }
        _ => Bool.False
    }
}

expect match Journal.reopen_to_expected_head(handle, [first_receipt, second_receipt], 2, Ok("head-2")) {
    Err(StalePredecessorAt(0)) => handle.latest_id == Ok("existing-head")
    _ => Bool.False
}

expect {
    start_handle = Journal.open("r", Err(Genesis), |value| [value])
    receipts = [
        receipt("r", Err(Genesis), "é"),
        receipt("r", Ok("é"), "final"),
    ]
    match (Journal.reopen_with_limits(start_handle, receipts, { receipts: 2, id_bytes: 11 }),
        Journal.reopen_with_limits(start_handle, receipts, { receipts: 2, id_bytes: 10 }),
        Journal.reopen_with_limits(start_handle, receipts, { receipts: 1, id_bytes: 0 })) {
        (Ok(last), Err(IdentifierBudgetExceeded), Err(TooManyReceipts)) =>
            last.latest_id == Ok("final") and (Journal.append(last, 42.U8)).entry_cbor == [42]
        _ => Bool.False
    }
}

expect {
    start = Journal.open("r", Err(Genesis), |value| [value])
    receipts = [receipt("r", Err(Genesis), "é"), receipt("r", Ok("é"), "final")]
    good = { receipts: 2, id_bytes: 11 }
    match (
        Journal.reopen_to_expected_head_with_limits(start, receipts, good, Ok("final")),
        Journal.reopen_to_expected_head_with_limits(start, receipts, good, Ok("other")),
        Journal.reopen_to_expected_head_with_limits(start, receipts, { ..good, id_bytes: 10 }, Ok("final"))
    ) {
        (Ok(last), Err(UnexpectedHead), Err(IdentifierBudgetExceeded)) =>
            (Journal.append(last, 42.U8)).entry_cbor == [42] and start.latest_id == Err(Genesis)
        _ => Bool.False
    }
}

expect {
    start = Journal.open("r", Err(Genesis), |value| [value])
    wrong = [receipt("other", Err(Genesis), "next")]
    match (
        Journal.reopen_to_expected_head_with_limits(start, wrong, { receipts: 0, id_bytes: 0 }, Ok("next")),
        Journal.reopen_to_expected_head_with_limits(start, wrong, { receipts: 1, id_bytes: 0 }, Ok("next")),
        Journal.reopen_to_expected_head_with_limits(start, wrong, { receipts: 1, id_bytes: 9 }, Ok("next"))
    ) {
        (Err(TooManyReceipts), Err(IdentifierBudgetExceeded), Err(DifferentJournalAt(0))) =>
            (Journal.append(start, 0.U8)).previous_id == Err(Genesis)
        _ => Bool.False
    }
}

expect {
    start = Journal.open("r", Err(Genesis), |value| [value])
    prefix = [receipt("r", Err(Genesis), "aa"), receipt("r", Ok("aa"), "bb")]
    suffix = [receipt("r", Ok("bb"), "cc"), receipt("r", Ok("cc"), "dd")]
    stale = [receipt("r", Ok("bb"), "cc"), receipt("r", Ok("xx"), "dd")]
    good = Journal.reopen_to_expected_head_with_limits(start, List.concat(prefix, suffix),
        { receipts: 4, id_bytes: 18 }, Ok("dd")) ?? crash "complete receipt chain"
    first = Journal.reopen_to_expected_head_with_limits(start, prefix,
        { receipts: 2, id_bytes: 8 }, Ok("bb")) ?? crash "first checkpoint"
    second = Journal.reopen_to_expected_head_with_limits(first, suffix,
        { receipts: 2, id_bytes: 10 }, Ok("dd")) ?? crash "second checkpoint"
    from_whole = Journal.append(good, 8.U8)
    from_chunks = Journal.append(second, 8.U8)
    relative = match Journal.reopen_to_expected_head_with_limits(first, stale,
            { receipts: 2, id_bytes: 10 }, Ok("dd")) {
        Err(StalePredecessorAt(1)) => Bool.True
        _ => Bool.False
    }
    absolute = match Journal.reopen_to_expected_head_with_limits(start, List.concat(prefix, stale),
            { receipts: 4, id_bytes: 18 }, Ok("dd")) {
        Err(StalePredecessorAt(3)) => Bool.True
        _ => Bool.False
    }
    relative and absolute and start.latest_id == Err(Genesis) and first.latest_id == Ok("bb")
        and from_chunks.previous_id == Ok("dd") and from_chunks.previous_id == from_whole.previous_id
        and from_chunks.starting_id == from_whole.starting_id and from_chunks.entry_cbor == from_whole.entry_cbor
}

expect Journal.is_genesis(genesis) and !Journal.is_genesis(handle)

expect {
    r1 = receipt("r", Err(Genesis), "é")
    r2 = receipt("r", Ok("é"), "final")
    Journal.receipt_id_bytes(r1) == 3 and
        Journal.receipt_id_bytes(r2) == 8 and
        Journal.receipt_id_bytes(r1) + Journal.receipt_id_bytes(r2) == 11
}

expect {
    empty_handle : Journal.JournalHandle(U8)
    empty_handle = Journal.open("another-root", Err(Genesis), |_| [])
    match (
        Journal.append_checked(empty_handle, 0.U8, 16),
        Journal.append_checked(handle, { title: "Café", ordinal: 9 }, 6),
        Journal.append_checked(handle, { title: "Café", ordinal: 9 }, 5)
    ) {
        (Err(EmptyEntry), Ok(req), Err(EntryTooLarge(6))) =>
            req.previous_id == Ok("existing-head") and
                req.entry_cbor == [67, 97, 102, 195, 169, 9] and
                handle.latest_id == Ok("existing-head")
        _ => Bool.False
    }
}
