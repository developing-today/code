import dice.Scorecard

Consumer := {}.{}

slot : Scorecard.Category
slot = Scorecard.Category.FullHouse

filled : Try(Scorecard.State, Scorecard.Failure)
filled = Scorecard.record(Scorecard.empty, slot, [4, 2, 4, 2, 4])

expect match filled {
    Err(_) => Bool.False
    Ok(state) => {
        summary = Scorecard.totals(state)
        summary.upper == 0 and summary.lower == 25 and summary.bonus == 0 and
        summary.total == 25 and !summary.complete
    }
}
