## Pure request descriptors, not a storage, signature, or capability verifier.
## Object IDs are opaque host identifiers. The caller supplies CBOR encoding.
Journal := {}.{
    JournalHandle(entry) := {
        starting_id : Str,
        latest_id : Try(Str, [Genesis]),
        encode_cbor : (entry -> List(U8)),
    }.{}

    AppendRequest := {
        starting_id : Str,
        previous_id : Try(Str, [Genesis]),
        entry_cbor : List(U8),
    }.{}

    AppendReceipt := {
        starting_id : Str,
        previous_id : Try(Str, [Genesis]),
        appended_id : Str,
    }.{}

    ## Bind an entry type through its encoder; no reflection is required.
    open : Str, Try(Str, [Genesis]), (entry -> List(U8)) -> JournalHandle(entry)
    open = |starting_id, latest_id, encode_cbor| { starting_id, latest_id, encode_cbor }

    ## Return True when the handle has no appended head yet (`Err(Genesis)`).
    is_genesis : JournalHandle(entry) -> Bool
    is_genesis = |handle| match handle.latest_id {
        Err(Genesis) => Bool.True
        Ok(_) => Bool.False
    }

    ## Total UTF-8 byte length of the identifier fields carried by a receipt,
    ## matching the exact per-receipt accounting used by `reopen_with_limits`.
    receipt_id_bytes : AppendReceipt -> U64
    receipt_id_bytes = |receipt| {
        previous = match receipt.previous_id {
            Err(Genesis) => 0
            Ok(id) => Str.count_utf8_bytes(id)
        }
        Str.count_utf8_bytes(receipt.starting_id) + previous + Str.count_utf8_bytes(receipt.appended_id)
    }

    ## Total UTF-8 byte length of all identifier fields across a batch of receipts,
    ## matching the cumulative `id_bytes` budget checked by `reopen_with_limits`.
    batch_id_bytes : List(AppendReceipt) -> U64
    batch_id_bytes = |receipts| List.fold(receipts, 0, |acc, item| acc + receipt_id_bytes(item))

    ## True when `receipt` belongs to `handle`'s journal and continues directly
    ## from `handle.latest_id`.
    receipt_matches_handle : JournalHandle(entry), AppendReceipt -> Bool
    receipt_matches_handle = |handle, receipt|
        receipt.starting_id == handle.starting_id and receipt.previous_id == handle.latest_id

    ## Encoded CBOR payload length in bytes for an `AppendRequest`.
    request_size : AppendRequest -> U64
    request_size = |request| List.len(request.entry_cbor)

    ## True when an `AppendRequest` carries a zero-byte encoded payload.
    is_empty_request : AppendRequest -> Bool
    is_empty_request = |request| List.is_empty(request.entry_cbor)

    ## Does not advance latest_id. Only an authenticated host response may
    ## supply the cursor for a subsequently opened handle.
    append : JournalHandle(entry), entry -> AppendRequest
    append = |handle, entry| {
        starting_id: handle.starting_id,
        previous_id: handle.latest_id,
        entry_cbor: (handle.encode_cbor)(entry),
    }

    ## Check the encoded payload's byte budget before returning a descriptor.
    ## This still calls the encoder first. It does not cap encoding work,
    ## validate CBOR, mutate the handle, authenticate a host or perform I/O.
    append_with_limit : JournalHandle(entry), entry, U64 -> Try(AppendRequest, [EntryTooLarge(U64)])
    append_with_limit = |handle, entry, max_bytes| {
        request = append(handle, entry)
        size = List.len(request.entry_cbor)
        if size > max_bytes { Err(EntryTooLarge(size)) } else { Ok(request) }
    }

    ## Encode and validate that the payload is both non-empty and within `max_bytes`.
    ## Rejects 0-byte encodings with `EmptyEntry` before returning a descriptor.
    append_checked : JournalHandle(entry), entry, U64 -> Try(AppendRequest, [EmptyEntry, EntryTooLarge(U64)])
    append_checked = |handle, entry, max_bytes| {
        request = append(handle, entry)
        size = List.len(request.entry_cbor)
        if size == 0 {
            Err(EmptyEntry)
        } else if size > max_bytes {
            Err(EntryTooLarge(size))
        } else {
            Ok(request)
        }
    }

    ## Call only with an already authenticated and validated host receipt.
    ## This is a cursor comparison, not signature or authority validation.
    reopen_at_receipt : JournalHandle(entry), AppendReceipt -> Try(JournalHandle(entry), [DifferentJournal, StalePredecessor])
    reopen_at_receipt = |handle, receipt| {
        if receipt.starting_id != handle.starting_id {
            Err(DifferentJournal)
        } else if receipt.previous_id != handle.latest_id {
            Err(StalePredecessor)
        } else {
            Ok(open(handle.starting_id, Ok(receipt.appended_id), handle.encode_cbor))
        }
    }

    ## Compare an already authenticated and validated batch in supplied order.
    ## Return only the final handle, or the first mismatching zero-based index.
    ## An empty batch returns the original handle. This does not authenticate,
    ## validate content identity, or execute any append.
    reopen_at_receipts : JournalHandle(entry), List(AppendReceipt) -> Try(JournalHandle(entry), [DifferentJournalAt(U64), StalePredecessorAt(U64)])
    reopen_at_receipts = |handle, receipts| compare_receipts(handle, receipts, 0)

    ## Compare at most the caller's receipt budget. Refuse an oversized
    ## batch before inspecting any predecessor; no prefix handle escapes.
    ## This is not host receipt authentication or content validation.
    reopen_at_receipts_with_limit : JournalHandle(entry), List(AppendReceipt), U64 -> Try(JournalHandle(entry),
        [TooManyReceipts, DifferentJournalAt(U64), StalePredecessorAt(U64)])
    reopen_at_receipts_with_limit = |handle, receipts, max_receipts| {
        if List.len(receipts) > max_receipts {
            Err(TooManyReceipts)
        } else {
            match reopen_at_receipts(handle, receipts) {
                Ok(last) => Ok(last)
                Err(DifferentJournalAt(index)) => Err(DifferentJournalAt(index))
                Err(StalePredecessorAt(index)) => Err(StalePredecessorAt(index))
            }
        }
    }

    ## Limit receipt count and total UTF-8 identifier material before
    ## interpreting the chain. Repeated IDs are charged each time supplied.
    reopen_with_limits : JournalHandle(entry), List(AppendReceipt), { receipts : U64, id_bytes : U64 } ->
        Try(JournalHandle(entry), [TooManyReceipts, IdentifierBudgetExceeded, DifferentJournalAt(U64), StalePredecessorAt(U64)])
    reopen_with_limits = |handle, receipts, limits| {
        if List.len(receipts) > limits.receipts { Err(TooManyReceipts) }
        else {
            remaining = List.fold_until(receipts, Ok(limits.id_bytes), |progress, item| match progress {
                Err(IdentifierBudgetExceeded) => Break(Err(IdentifierBudgetExceeded))
                Ok(left) => {
                    previous = match item.previous_id {
                        Err(Genesis) => 0
                        Ok(id) => Str.count_utf8_bytes(id)
                    }
                    start = Str.count_utf8_bytes(item.starting_id)
                    appended = Str.count_utf8_bytes(item.appended_id)
                    if start > left or previous > left - start or appended > left - start - previous {
                        Break(Err(IdentifierBudgetExceeded))
                    } else {
                        Continue(Ok(left - start - previous - appended))
                    }
                }
            })
            match remaining {
                Err(IdentifierBudgetExceeded) => Err(IdentifierBudgetExceeded)
                Ok(_) => match reopen_at_receipts(handle, receipts) {
                    Err(DifferentJournalAt(index)) => Err(DifferentJournalAt(index))
                    Err(StalePredecessorAt(index)) => Err(StalePredecessorAt(index))
                    Ok(last) => Ok(last)
                }
            }
        }
    }

    ## Check both chain continuity and the caller's independently expected
    ## final cursor. A valid prefix is not sufficient. The caller must still
    ## authenticate the receipts and expected head.
    reopen_to_expected_head : JournalHandle(entry), List(AppendReceipt), U64, Try(Str, [Genesis]) ->
        Try(JournalHandle(entry), [TooManyReceipts, DifferentJournalAt(U64), StalePredecessorAt(U64), UnexpectedHead])
    reopen_to_expected_head = |handle, receipts, max_receipts, expected| {
        match reopen_at_receipts_with_limit(handle, receipts, max_receipts) {
            Err(TooManyReceipts) => Err(TooManyReceipts)
            Err(DifferentJournalAt(index)) => Err(DifferentJournalAt(index))
            Err(StalePredecessorAt(index)) => Err(StalePredecessorAt(index))
            Ok(last) => if last.latest_id == expected { Ok(last) } else { Err(UnexpectedHead) }
        }
    }

    ## Combine the bounded receipt comparison with an independently expected
    ## final head. No prefix handle is returned if the expected head differs.
    ## The caller is still responsible for authenticating all host evidence.
    reopen_to_expected_head_with_limits : JournalHandle(entry), List(AppendReceipt), { receipts : U64, id_bytes : U64 }, Try(Str, [Genesis]) ->
        Try(JournalHandle(entry), [TooManyReceipts, IdentifierBudgetExceeded, DifferentJournalAt(U64), StalePredecessorAt(U64), UnexpectedHead])
    reopen_to_expected_head_with_limits = |handle, receipts, limits, expected| {
        match reopen_with_limits(handle, receipts, limits) {
            Err(TooManyReceipts) => Err(TooManyReceipts)
            Err(IdentifierBudgetExceeded) => Err(IdentifierBudgetExceeded)
            Err(DifferentJournalAt(index)) => Err(DifferentJournalAt(index))
            Err(StalePredecessorAt(index)) => Err(StalePredecessorAt(index))
            Ok(last) => if last.latest_id == expected { Ok(last) } else { Err(UnexpectedHead) }
        }
    }

    compare_receipts : JournalHandle(entry), List(AppendReceipt), U64 -> Try(JournalHandle(entry), [DifferentJournalAt(U64), StalePredecessorAt(U64)])
    compare_receipts = |current, receipts, index| match List.get(receipts, index) {
        Err(_) => Ok(current)
        Ok(receipt) => match reopen_at_receipt(current, receipt) {
            Err(DifferentJournal) => Err(DifferentJournalAt(index))
            Err(StalePredecessor) => Err(StalePredecessorAt(index))
            Ok(next) => compare_receipts(next, receipts, index + 1)
        }
    }
}

expect {
    handle = Journal.open("j1", Err(Genesis), |s| Str.to_utf8(s))
    req = Journal.append(handle, "hi")
    empty_req = Journal.append(handle, "")
    r1 : Journal.AppendReceipt
    r1 = { starting_id: "j1", previous_id: Err(Genesis), appended_id: "e1" }
    r2 : Journal.AppendReceipt
    r2 = { starting_id: "j1", previous_id: Ok("e1"), appended_id: "e2" }
    Journal.is_genesis(handle) == Bool.True
    and Journal.request_size(req) == 2
    and Journal.is_empty_request(req) == Bool.False
    and Journal.is_empty_request(empty_req) == Bool.True
    and Journal.receipt_matches_handle(handle, r1) == Bool.True
    and Journal.receipt_matches_handle(handle, r2) == Bool.False
    and Journal.receipt_id_bytes(r1) == 4
    and Journal.batch_id_bytes([r1, r2]) == 10
}
