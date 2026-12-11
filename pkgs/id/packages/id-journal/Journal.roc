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

    ## Bind an entry type through its encoder; no reflection is required.
    open : Str, Try(Str, [Genesis]), (entry -> List(U8)) -> JournalHandle(entry)
    open = |starting_id, latest_id, encode_cbor| { starting_id, latest_id, encode_cbor }

    ## Does not advance latest_id. Only an authenticated host response may
    ## supply the cursor for a subsequently opened handle.
    append : JournalHandle(entry), entry -> AppendRequest
    append = |handle, entry| {
        starting_id: handle.starting_id,
        previous_id: handle.latest_id,
        entry_cbor: (handle.encode_cbor)(entry),
    }
}
