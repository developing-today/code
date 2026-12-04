import sol.Deal

Consumer := {}.{}

opening : Try(Deal.Opening, Deal.Failure)
opening = Deal.open(["SA"])

expect match opening {
    Err(Deal.Failure.BadSize(1)) => Bool.True
    _ => Bool.False
}
