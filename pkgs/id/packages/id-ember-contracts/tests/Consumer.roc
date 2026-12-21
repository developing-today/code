import orders.Orders

Consumer := {}.{}

expect match Orders.next(Orders.start({})) {
    [spec] => spec.ingots == 5 and spec.merit == 2 and spec.label == "Harbor lanterns"
    _ => Bool.False
}

expect match Orders.fulfill(Orders.start({}), Orders.Project.Lanterns, 4) {
    Err(Orders.Failure.Shortfall(1)) => Orders.score(Orders.start({})) == 0
    _ => Bool.False
}

expect match Orders.fulfill(Orders.start({}), Orders.Project.Pump, 999) {
    Err(Orders.Failure.OutOfOrder) => Bool.True
    _ => Bool.False
}

expect match Orders.fulfill(Orders.start({}), Orders.Project.Lanterns, 5) {
    Ok(receipt) => receipt.remaining == 0 and receipt.used == 5 and receipt.merit == 2
        and Orders.score(receipt.progress) == 2
    _ => Bool.False
}

expect match Orders.fulfill(Orders.start({}), Orders.Project.Lanterns, 37) {
    Ok(first) => match Orders.fulfill(first.progress, Orders.Project.Pump, first.remaining) {
        Ok(second) => match Orders.fulfill(second.progress, Orders.Project.Observatory, second.remaining) {
            Ok(third) => first.remaining == 32 and Orders.score(second.progress) == 7
                and third.remaining == 0 and third.used == 20 and Orders.score(third.progress) == 16
                and List.len(Orders.next(third.progress)) == 0
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (
    Orders.fulfill(Orders.Progress.LanternsDone, Orders.Project.Lanterns, 999),
    Orders.fulfill(Orders.Progress.OrdersDone, Orders.Project.Observatory, 999)) {
    (Err(Orders.Failure.OutOfOrder), Err(Orders.Failure.Finished)) => Bool.True
    _ => Bool.False
}
