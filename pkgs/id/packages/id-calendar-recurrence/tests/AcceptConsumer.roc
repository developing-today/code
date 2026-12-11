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
