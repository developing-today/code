import ember.Engine
Consumer := {}.{}

start = Engine.start({})
ready = Engine.gather(Engine.gather(start))
kiln = Engine.build_kiln(ready) ?? start
stock = Engine.gather(Engine.gather(kiln))
heated = Engine.fuel(stock) ?? start
first = Engine.advance(heated, 4) ?? start
bellows = Engine.build_bellows(first) ?? start
more = Engine.fuel(Engine.gather(Engine.gather(bellows))) ?? start

expect start.ore == 0 and start.ticks == 0 and !start.kiln
expect ready.ore == 6 and ready.wood == 4
expect match Engine.build_kiln(start) {
    Err(Engine.Failure.InsufficientOre) => Bool.True
    _ => Bool.False
}
expect match Engine.build_kiln(heated) {
    Err(Engine.Failure.AlreadyBuilt) => Bool.True
    _ => Bool.False
}
expect match Engine.fuel(start) {
    Err(Engine.Failure.InsufficientWood) => Bool.True
    _ => Bool.False
}
expect kiln.kiln and kiln.ore == 0 and kiln.wood == 0
expect heated.fuel == 4 and heated.wood == 3
expect first.ingots == 4 and first.fuel == 0 and first.total == 4 and first.ore == 2
expect (Engine.advance(heated, 8) ?? start).ingots == 4
expect (Engine.advance(stock, 60) ?? start).ore == 6 and (Engine.advance(stock, 60) ?? start).ticks == 60
expect match Engine.advance(heated, 61) {
    Err(Engine.Failure.BadDuration) => Bool.True
    _ => Bool.False
}
expect match Engine.advance(heated, 0) {
    Err(Engine.Failure.BadDuration) => Bool.True
    _ => Bool.False
}
expect match Engine.build_bellows(start) {
    Err(Engine.Failure.NeedKiln) => Bool.True
    _ => Bool.False
}
expect match Engine.build_bellows(heated) {
    Err(Engine.Failure.NeedIngots) => Bool.True
    _ => Bool.False
}
expect bellows.bellows and bellows.ingots == 0 and bellows.total == 4
expect {
    next = Engine.advance(more, 2) ?? start
    next.ingots == 4 and next.fuel == 2 and next.ore == 4 and next.total == 8 and next.ticks == 6
}
expect {
    almost : Engine.State
    almost = { ..more, ingots: 998, total: 19 }
    full = Engine.advance(almost, 2) ?? start
    full.ingots == 999 and full.fuel == 3 and full.total == 20 and Engine.milestone(full)
}
expect {
    a = Engine.advance(more, 3) ?? start
    b = Engine.advance((Engine.advance(more, 1) ?? start), 2) ?? start
    a.ore == b.ore and a.fuel == b.fuel and a.ingots == b.ingots and a.total == b.total and a.ticks == b.ticks
}

invalid : Str -> Bool
invalid = |token| match Engine.restore(token) {
    Err(_) => Bool.True
    Ok(_) => Bool.False
}

expect (Engine.snapshot(start) ?? "") == "EE1:0:0:0:0:0:0:0"
expect (Engine.snapshot(first) ?? "") == "EE1:2:3:0:4:4:4:1"
expect (Engine.snapshot(more) ?? "") == "EE1:8:6:4:0:4:4:2"
expect {
    token = Engine.snapshot(more) ?? ""
    restored = Engine.restore(token) ?? start
    next = Engine.advance(restored, 2) ?? start
    (Engine.snapshot(restored) ?? "") == token and (Engine.snapshot(next) ?? "") == "EE1:4:6:2:4:8:6:2"
}
expect {
    full = Engine.restore("EE1:0:0:999:999:1003:18446744073709551615:2") ?? start
    full.ingots == 999 and full.total == 1003 and full.ticks == 18446744073709551615 and Engine.milestone(full)
}
expect invalid("EE2:0:0:0:0:0:0:0") and invalid("EE1:0:0:0:0:0:0:3")
expect invalid("EE1:00:0:0:0:0:0:0") and invalid("EE1:0:0:0:0:0:+1:0")
expect invalid("EE1:0:0:0:0:0:18446744073709551616:0") and invalid("EE1:0:0:0:0:0::0")
expect invalid("EE1:1000:0:0:0:0:0:0") and invalid("EE1:0:0:0:1000:1000:1000:1")
expect invalid("EE1:0:0:0:1:1:1:0") and invalid("EE1:0:0:0:1:2:2:1")
expect invalid("EE1:0:0:0:2:2:1:1") and invalid("EE1:0:0:0:1:5:4:2")
expect match Engine.snapshot({ ..start, bellows: Bool.True }) {
    Err(_) => Bool.True
    Ok(_) => Bool.False
}
