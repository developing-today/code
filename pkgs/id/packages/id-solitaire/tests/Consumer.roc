import sol.Deal
import sol.Stock

Consumer := {}.{}

opening : Try(Deal.Opening, Deal.Failure)
opening = Deal.open(["SA"])

expect match opening {
    Err(Deal.Failure.BadSize(1)) => Bool.True
    _ => Bool.False
}

external_stock : Stock.State
external_stock = Stock.from_deal({ tableau: [], stock: ["H3", "H4"] })

expect match Stock.draw(external_stock) {
    Ok(next) => next.stock == ["H4"] and next.waste == ["H3"] and next.may_recycle
    Err(_) => Bool.False
}
