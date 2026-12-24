app [program] {
    pf: platform "../roc-stdio/platform.roc",
    auction: "../../packages/id-auction-view/package.roc",
}

import auction.BidTable

## Pure Roc stdio guest for `../roc-stdio/platform.roc` (`roc_init`, `roc_update`,
## `roc_view` over `x64musl`; see `../roc-stdio/README.md` and `../roc-world/ABI.md`).
## Ignores the host `U64` seed/mode code in `init`, parses `|`-delimited rows with
## `u32`-bounded numbers (`<= 4294967295`), and emits plain text from `view`.

Model : { bids : List(BidTable.Bid), offset : U64, limit : U64, reply : Str }
program = { init, update, view }

init : U64 -> Model
init = |_| { bids: [], offset: 0, limit: 4, reply: "Paste snapshot rows. Type help for the local format." }

update : Model, Str -> Model
update = |model, raw| match Str.split_on(Str.trim(raw), "|") {
    [""] | ["look"] => model
    ["quit"] => { ..model, reply: "BYE auction-inspector" }
    ["clear"] => { ..model, bids: [], offset: 0, reply: "CLEARED local snapshot" }
    ["help"] => { ..model, reply: "row|ID|label|amount|sequence; page|offset|limit; clear; look; quit. No bid is placed." }
    ["page", offset, limit] => match (read_number(offset), read_number(limit)) {
        (Ok(begin), Ok(size)) => match BidTable.project(model.bids, begin, size) {
            Err(_) => { ..model, reply: "ERROR invalid page size" }
            Ok(_) => { ..model, offset: begin, limit: size, reply: "PAGE" }
        }
        _ => { ..model, reply: "ERROR invalid page number" }
    }
    ["row", id, label, amount, sequence] => match (read_number(amount), read_number(sequence)) {
        (Ok(price), Ok(receipt)) => {
            candidate : BidTable.Bid
            candidate = { id, label, amount: price, sequence: receipt }
            bids = List.append(model.bids, candidate)
            match BidTable.project(bids, model.offset, model.limit) {
                Err(reason) => { ..model, reply: failure(reason) }
                Ok(_) => { ..model, bids, reply: "ROW IMPORTED" }
            }
        }
        _ => { ..model, reply: "ERROR invalid amount or sequence" }
    }
    _ => { ..model, reply: "ERROR unknown command" }
}

failure : BidTable.Failure -> Str
failure = |reason| match reason {
    BidTable.Failure.TooManyBids => "ERROR snapshot capacity reached"
    BidTable.Failure.BadBid => "ERROR invalid snapshot row"
    BidTable.Failure.DuplicateId => "ERROR duplicate bid ID"
    BidTable.Failure.DuplicateSequence => "ERROR duplicate receipt sequence"
    BidTable.Failure.BadLimit => "ERROR invalid page size"
}

view : Model -> Str
view = |model| match BidTable.project(model.bids, model.offset, model.limit) {
    Err(_) => "AUCTION ERROR invalid snapshot"
    Ok(page) => {
        header = Str.join_with(["AUCTION total=", U64.to_str(page.total), " offset=", U64.to_str(model.offset),
            " more=", if page.more { "yes" } else { "no" }], "")
        rows = List.map(page.rows, |row| Str.join_with([U64.to_str(row.rank), ". ", row.bid.label, " ",
            U64.to_str(row.bid.amount), if row.leading { " (leading)" } else { "" }], ""))
        Str.join_with(List.append(List.prepend(rows, header), model.reply), "\n")
    }
}

read_number : Str -> Try(U64, [Invalid])
read_number = |value| {
    bytes = Str.to_utf8(value)
    if List.len(bytes) == 0 or List.len(bytes) > 10 { Err(Invalid) }
    else {
        parsed = List.fold(bytes, Ok(0.U64), |prior, byte| match prior {
            Err(_) => Err(Invalid)
            Ok(n) => if byte >= 48 and byte <= 57 { Ok(n * 10 + U8.to_u64(byte - 48)) } else { Err(Invalid) }
        })
        match parsed {
            Ok(n) => if n <= 4294967295 and U64.to_str(n) == value { Ok(n) } else { Err(Invalid) }
            Err(_) => Err(Invalid)
        }
    }
}
