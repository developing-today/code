import ui.FocusRing

## Public package regression tests for `ui.FocusRing`.
FocusRing0014z := {}.{}

## All-disabled ring starts unfocused, and enabling an item automatically focuses it.
expect {
    ring = FocusRing.init([
        { id: "one", enabled: Bool.False },
        { id: "two", enabled: Bool.False },
    ])
    enabled = FocusRing.set_enabled(ring, "two", Bool.True)
    FocusRing.len(ring) == 2
        and FocusRing.enabled_count(ring) == 0
        and FocusRing.current(ring) == Err(NoFocus)
        and !FocusRing.is_enabled(ring, "one")
        and FocusRing.current(enabled) == Ok("two")
        and FocusRing.enabled_count(enabled) == 1
        and FocusRing.is_enabled(enabled, "two")
}

## `focus_id`, `clear_focus`, and wrapping `next` / `prev` across skipped disabled entries.
expect {
    ring = FocusRing.init([
        { id: "first", enabled: Bool.True },
        { id: "skip", enabled: Bool.False },
        { id: "mid", enabled: Bool.True },
        { id: "last", enabled: Bool.True },
    ])
    cleared = FocusRing.clear_focus(ring)
    match (
        FocusRing.focus_id(ring, "mid"),
        FocusRing.focus_id(ring, "skip"),
        FocusRing.focus_id(ring, ""),
        FocusRing.focus_id(ring, "missing"),
    ) {
        (Ok(at_mid), Err(NotFocusable), Err(NotFocusable), Err(NotFocusable)) =>
            FocusRing.current(at_mid) == Ok("mid")
                and FocusRing.current(FocusRing.next(at_mid)) == Ok("last")
                and FocusRing.current(FocusRing.prev(at_mid)) == Ok("first")
                and FocusRing.current(FocusRing.prev(ring)) == Ok("last")
                and FocusRing.current(cleared) == Err(NoFocus)
        _ => Bool.False
    }
}

## Disabling the only remaining enabled item leaves focus at `Err(NoFocus)`.
expect {
    ring = FocusRing.init([
        { id: "solo", enabled: Bool.True },
        { id: "off", enabled: Bool.False },
    ])
    all_off = FocusRing.set_enabled(ring, "solo", Bool.False)
    FocusRing.enabled_count(all_off) == 0
        and FocusRing.current(all_off) == Err(NoFocus)
        and FocusRing.current(FocusRing.next(all_off)) == Err(NoFocus)
        and FocusRing.current(FocusRing.prev(all_off)) == Err(NoFocus)
}
