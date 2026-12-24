# Pure Roc graph-to-journal descriptor fixture wired via `package.roc` to
# `../../packages/id-graph/package.roc` and `../../packages/id-journal/package.roc`.
# Exports no `plaza_*` Wasm ABI symbols directly; host/guest wire boundaries
# belong to platform shells such as `../roc-world/ABI.md` (Plaza guest ABI v1).

import graph.Graph
import journal.Journal

Ledger := {}.{}

Row := { quantity : U8 }.{}

decode : List(U8) -> Try(Row, [InvalidRow])
decode = |bytes| match bytes {
    [quantity] => Ok({ quantity: quantity })
    _ => Err(InvalidRow)
}

# Canonical CBOR encoding for this fixture's single unsigned integer.
encode : Row -> List(U8)
encode = |row| if row.quantity < 24 { [row.quantity] } else { [24, row.quantity] }

query : Graph.GraphQuery(Row)
query = Graph.query([11, 30], decode)

handle : Journal.JournalHandle(Row)
handle = Journal.open("stock-journal", Err(Genesis), encode)

# A graph notification only proposes an append. A receipt, not a proposed
# request, advances the optimistic cursor.
from_notification = |journal, notification| match Graph.decode_delta(query, notification) {
    Ok(Added(row)) => Ok(Journal.append(journal, row))
    Ok(Removed(_)) => Err(Removal)
    Ok(ResetRequired) => Err(NeedsFreshSelection)
    Err(InvalidRow) => Err(InvalidSelection)
}

expect match from_notification(handle, RowAdded([24])) {
    Ok(request) => request.starting_id == "stock-journal" and
        request.previous_id == Err(Genesis) and request.entry_cbor == [24, 24] and
        handle.latest_id == Err(Genesis)
    Err(_) => Bool.False
}

expect {
    absent = match from_notification(handle, RowAdded([])) {
        Err(InvalidSelection) => Bool.True
        _ => Bool.False
    }
    removed = match from_notification(handle, RowRemoved("gone")) {
        Err(Removal) => Bool.True
        _ => Bool.False
    }
    reset = match from_notification(handle, Reset) {
        Err(NeedsFreshSelection) => Bool.True
        _ => Bool.False
    }
    absent and removed and reset
}

expect {
    receipt : Journal.AppendReceipt
    receipt = { starting_id: "stock-journal", previous_id: Err(Genesis), appended_id: "first-entry" }
    match Journal.reopen_at_receipt(handle, receipt) {
        Ok(next) => match from_notification(next, RowAdded([7])) {
            Ok(request) => request.previous_id == Ok("first-entry") and request.entry_cbor == [7] and
                handle.latest_id == Err(Genesis)
            Err(_) => Bool.False
        }
        Err(_) => Bool.False
    }
}
