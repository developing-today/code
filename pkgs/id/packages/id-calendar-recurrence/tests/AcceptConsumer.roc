# ABI drift audit (2026-12-27): pure Roc consumer test module (`AcceptConsumer`) importing
# `cal.Icalendar`, `cal.ImportAccept`, `cal.ImportPreview`, and `cal.Journal` with `expect`
# suites covering import preview/accept/replay, 128-selection capacity, and duplicate/stale
# refusal; defines no Roc `platform` header, FFI exports, or host ABI shims.
# Checked against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
# and `pkgs/id/examples/roc-stdio/platform.roc`; zero ABI drift observed (Refs #20792, Refs #20785).
import cal.Icalendar
import cal.ImportAccept
import cal.ImportPreview
import cal.Journal

AcceptConsumer := {}.{}

works : Icalendar.Stamp, Icalendar.Event -> Bool
works = |stamp, incoming| match Icalendar.export(stamp, [incoming]) {
    Err(_) => Bool.False
    Ok(wire) => match ImportPreview.preview(Journal.empty, wire) {
        Err(_) => Bool.False
        Ok(plan) => match List.first(plan.proposed_additions) {
            Ok(Journal.Edit.Add(event)) => match ImportAccept.accept(Journal.empty, wire, [event]) {
                Err(_) => Bool.False
                Ok(applied) => applied.added_ids == ["demo@example"] and applied.state.sequence == 1 and
                    List.map(applied.state.events, |item| item.title) == ["Team coffee"]
            }
            _ => Bool.False
        }
    }
}

expect works({ date: { year: 2026, month: 12, day: 4 }, hour: 1, minute: 2, second: 3 }, {
    uid: "demo@example", title: "Team coffee", start: { year: 2026, month: 12, day: 5 }, end: Icalendar.End.NoEnd,
})

expect {
    stamp = { date: { year: 2026, month: 12, day: 4 }, hour: 1, minute: 2, second: 3 }
    date = { year: 2026, month: 12, day: 5 }
    wire = Icalendar.export(stamp, [
        { uid: "fresh@example", title: "Keep selected", start: date, end: Icalendar.End.NoEnd },
        { uid: "stale@example", title: "Earlier preview", start: date, end: Icalendar.End.NoEnd },
    ]) ?? crash "portable calendar fixture"
    preview = ImportPreview.preview(Journal.empty, wire) ?? crash "accepted preview"
    match preview.proposed_additions {
        [Journal.Edit.Add(fresh), Journal.Edit.Add(stale)] => {
            concurrent = { ..stale, title: "Independent local edit" }
            latest = Journal.apply(Journal.empty, Journal.Edit.Add(concurrent)) ?? crash "independent local edit"
            stale_batch_refused = match ImportAccept.accept(latest, wire, [fresh, stale]) {
                Err(ImportAccept.Failure.NotAnAddition(id)) => id == "stale@example"
                _ => Bool.False
            }
            fresh_only = ImportAccept.accept(latest, wire, [fresh]) ?? crash "explicit fresh retry"
            duplicate_refused = match ImportAccept.accept(fresh_only.state, wire, [fresh]) {
                Err(ImportAccept.Failure.NotAnAddition(id)) => id == "fresh@example"
                _ => Bool.False
            }
            stale_batch_refused and duplicate_refused
                and fresh_only.added_ids == ["fresh@example"]
                and fresh_only.state.sequence == 2
                and latest.sequence == 1
                and List.map(latest.events, |item| item.title) == ["Independent local edit"]
                and List.map(fresh_only.state.events, |item| item.title) == ["Independent local edit", "Keep selected"]
        }
        _ => Bool.False
    }
}

expect {
    stamp = { date: { year: 2026, month: 12, day: 4 }, hour: 1, minute: 2, second: 3 }
    date = { year: 2026, month: 12, day: 5 }
    ids = List.map_with_index(List.repeat(0.U64, 128), |_, i| "selected-${i.to_str()}@example")
    incoming = List.map(ids, |uid| { uid, title: "Portable appointment", start: date, end: Icalendar.End.NoEnd })
    wire = Icalendar.export(stamp, incoming) ?? crash "128 calendar events"
    current = Journal.empty
    preview = ImportPreview.preview(current, wire) ?? crash "preview at capacity"
    chosen = List.fold(preview.proposed_additions, [], |picks, edit| match edit {
        Journal.Edit.Add(item) => List.concat([item], picks)
        _ => picks
    })
    match List.first(chosen) {
        Err(_) => Bool.False
        Ok(first) => {
            refused = match ImportAccept.accept(current, wire, List.append(chosen, first)) {
                Err(ImportAccept.Failure.TooManySelections) => Bool.True
                _ => Bool.False
            }
            accepted = ImportAccept.accept(current, wire, chosen) ?? crash "128 selections must be accepted"
            refused and List.len(chosen) == 128 and first.id == "selected-127@example"
                and accepted.added_ids == ids
                and List.map(accepted.state.events, |item| item.id) == ids
                and accepted.state.sequence == 128 and current.sequence == 0
        }
    }
}

one_off_facts = |event| match event.schedule {
    Journal.Schedule.OneOff(date) => (event.id, event.title, date.year, date.month, date.day)
    Journal.Schedule.Repeating(_) => (event.id, event.title, 0, 0, 0)
}

expect {
    stamp = { date: { year: 2026, month: 12, day: 4 }, hour: 1, minute: 2, second: 3 }
    date = { year: 2026, month: 12, day: 5 }
    initial = Journal.Edit.Add({ id: "local", title: "Keep", schedule: Journal.Schedule.OneOff(date) })
    current = Journal.replay([initial]) ?? crash "original journal"
    wire = Icalendar.export(stamp, List.map(["beta", "skip", "alpha"], |uid|
        { uid, title: "Portable appointment", start: date, end: Icalendar.End.NoEnd }
    )) ?? crash "portable file"
    plan = ImportPreview.preview(current, wire) ?? crash "preview"
    match plan.proposed_additions {
        [Journal.Edit.Add(beta), Journal.Edit.Add(_), Journal.Edit.Add(alpha)] => {
            accepted = ImportAccept.accept_edits(current, wire, [alpha, beta]) ?? crash "explicit picks"
            legacy = ImportAccept.accept(current, wire, [alpha, beta]) ?? crash "legacy projection"
            rebuilt = Journal.replay(List.concat([initial], accepted.edits)) ?? crash "accepted journal edits"
            match (ImportAccept.accept_edits(rebuilt, wire, [alpha, beta]), ImportAccept.accept_edits(rebuilt, wire, [])) {
                (Err(ImportAccept.Failure.NotAnAddition(id)), Ok(noop)) =>
                    id == "alpha" and accepted.added_ids == ["beta", "alpha"]
                    and match accepted.edits {
                        [Journal.Edit.Add(first), Journal.Edit.Add(second)] =>
                            one_off_facts(first) == one_off_facts(beta) and one_off_facts(second) == one_off_facts(alpha)
                        _ => Bool.False
                    }
                    and List.is_empty(noop.edits) and noop.state.sequence == 3
                    and rebuilt.sequence == accepted.state.sequence and legacy.state.sequence == rebuilt.sequence
                    and List.map(rebuilt.events, one_off_facts) == List.map(accepted.state.events, one_off_facts)
                    and List.map(legacy.state.events, one_off_facts) == List.map(rebuilt.events, one_off_facts)
                    and legacy.added_ids == accepted.added_ids
                    and List.map(rebuilt.events, |event| event.id) == ["local", "beta", "alpha"]
                    and current.sequence == 1
                _ => Bool.False
            }
        }
        _ => Bool.False
    }
}

expect {
    stamp = { date: { year: 2026, month: 12, day: 4 }, hour: 1, minute: 2, second: 3 }
    date = { year: 2026, month: 12, day: 5 }
    wire = Icalendar.export(stamp, [
        { uid: "dup", title: "Appointment", start: date, end: Icalendar.End.NoEnd },
    ]) ?? crash "portable appointment"
    plan = ImportPreview.preview(Journal.empty, wire) ?? crash "preview"
    match plan.proposed_additions {
        [Journal.Edit.Add(valid)] => {
            missing = { ..valid, id: "missing" }
            stale = { ..valid, title: "Earlier title" }
            match (
                ImportAccept.accept_edits(Journal.empty, wire, [valid, stale, missing]),
                ImportAccept.accept_edits(Journal.empty, wire, [missing, valid, stale]),
                ImportAccept.accept_edits(Journal.empty, wire, [stale, valid, missing]),
            ) {
                (Err(ImportAccept.Failure.DuplicateSelection("dup")), Err(ImportAccept.Failure.NotAnAddition("missing")),
                    Err(ImportAccept.Failure.SelectionChanged("dup"))) => Bool.True
                _ => Bool.False
            }
        }
        _ => Bool.False
    }
}
