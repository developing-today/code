app [program] {
    pf: platform "../roc-stdio/platform.roc",
    widgets: "../../packages/id-ui-widgets/package.roc",
    inn: "../../packages/id-dragon-inn/package.roc",
}

import inn.Inn
import widgets.QuestLog
import widgets.Dialogue

# Host ABI contract: targets `../roc-stdio/platform.roc` (native `x64musl`
# 3-callback stdio ABI: `roc_init`, `roc_update`, `roc_view`), driven by
# `../roc-stdio/host/src/stdio_host.zig` with escape-free stdout framing.
# Distinct from the 8-callback Wasm32 Plaza ABI v1 in `../roc-world/ABI.md`.

Model : { state : Inn.State, reply : Str, conversation : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| { state: Inn.start({}), conversation: "", reply: "Restore the inn. Earn four renown to open the cellar. Type help." }

update : Model, Str -> Model
update = |model, raw| match Str.trim(raw) {
    "forage" => perform(model, Inn.Action.Forage, "FORAGED two wood and one herb, space permitting.")
    "batch" => perform(model, Inn.Action.Batch, "BREWED a batch for four coins.")
    "repair" => perform(model, Inn.Action.Repair, "REPAIRED the inn for three coins and two renown.")
    "story" => perform(model, Inn.Action.Story, "HOSTED a story night for one renown.")
    "tomorrow" => resolve(model, Inn.tomorrow(model.state), "The next day begins.")
    "cellar" => if Inn.cellar_open(model.state) {
        { ..model, reply: "CELLAR OPEN. The inn can store provisions again." }
    } else { { ..model, reply: "CELLAR LOCKED. Reach four renown." } }
    "help" => { ..model, reply: "forage; batch (1 herb); repair (2 wood); story (2 coins); tomorrow; cellar; journal; talk; talk next; talk previous; talk choose; orders; dispatch <provisions|preserves|crates>; look; save; load <DI1 token>; restart; quit. Repair and story once per day." }
    "talk" => talk(model, Dialogue.Cursor.Stay)
    "talk next" => talk(model, Dialogue.Cursor.Next)
    "talk previous" => talk(model, Dialogue.Cursor.Previous)
    "talk choose" => choose_talk(model)
    "journal" => { ..model, reply: journal(model.state) }
    "orders" => if Inn.cellar_open(model.state) {
        { ..model, reply: order_board }
    } else { { ..model, reply: "CELLAR LOCKED. Reach four renown before dispatching orders." } }
    "save" => match Inn.snapshot(model.state) {
        Err(_) => { ..model, reply: "ERROR invalid inn state." }
        Ok(token) => { ..model, reply: token }
    }
    "look" => { ..model, reply: "Current inn." }
    "" => model
    "restart" => init(0)
    "quit" => { ..model, reply: "BYE dragon-inn" }
    _ => match Str.split_on(Str.trim(raw), " ") {
        ["dispatch", name] => match read_order(name) {
            Ok(order) => dispatch(model, order)
            Err(_) => { ..model, reply: "ERROR choose provisions, preserves, or crates." }
        }
        ["load", token] => match Inn.restore(token) {
            Err(_) => { ..model, reply: "ERROR invalid DI1 checkpoint." }
            Ok(state) => { state, conversation: "", reply: "LOADED DI1" }
        }
        _ => { ..model, reply: "Unknown command. Type help." }
    }
}

counter_prompt : Str
counter_prompt = "COUNTER: What shall we do for the inn?"

counter_choices : Inn.State -> List(Dialogue.Choice)
counter_choices = |state| [
    { id: "repair", label: "Repair the inn", availability: availability(state, Inn.Action.Repair, state.repaired, "Needs two wood") },
    { id: "story", label: "Host a story night", availability: availability(state, Inn.Action.Story, state.story_done, "Needs two coins") },
]

availability : Inn.State, Inn.Action, Bool, Str -> Dialogue.Availability
availability = |state, action, done, need| {
    if done { Dialogue.Availability.Disabled("Already done today") }
    else if state.turns == 0 { Dialogue.Availability.Disabled("No turns left") }
    else { match Inn.act(state, action) {
        Ok(_) => Dialogue.Availability.Enabled
        Err(_) => Dialogue.Availability.Disabled(need)
    } }
}

talk : Model, Dialogue.Cursor -> Model
talk = |model, cursor| match Dialogue.project(counter_prompt, counter_choices(model.state), model.conversation, cursor) {
    Err(_) => { ..model, reply: "ERROR invalid counter conversation." }
    Ok(panel) => {
        focused = match panel.focus {
            Dialogue.Focus.On(id) => id
            Dialogue.Focus.None => ""
        }
        labels = List.map(panel.choices, |choice| match choice.availability {
            Dialogue.Availability.Enabled => if choice.id == focused { Str.join_with(["> ", choice.label], "") } else { choice.label }
            Dialogue.Availability.Disabled(reason) => Str.join_with([choice.label, " (", reason, ")"], "")
        })
        { ..model, conversation: focused, reply: Str.join_with([panel.prompt, Str.join_with(labels, "; ")], " ") }
    }
}

choose_talk : Model -> Model
choose_talk = |model| match Dialogue.choose(counter_prompt, counter_choices(model.state), model.conversation) {
    Ok("repair") => perform({ ..model, conversation: "" }, Inn.Action.Repair, "REPAIRED the inn for three coins and two renown.")
    Ok("story") => perform({ ..model, conversation: "" }, Inn.Action.Story, "HOSTED a story night for one renown.")
    _ => { ..model, conversation: "", reply: "Counter choice unavailable. Type talk." }
}

journal : Inn.State -> Str
journal = |state| {
    cellar_open = Inn.cellar_open(state)
    count = if cellar_open {
        List.len(List.keep_if([Inn.Order.Provisions, Inn.Order.Preserves, Inn.Order.Crates], |order|
            match Inn.dispatch_order(state, order) {
                Ok(_) => Bool.True
                _ => Bool.False
            }))
    } else { 0 }
    cellar_status = if cellar_open { QuestLog.Status.Done } else { QuestLog.Status.Active }
    repairs = daily_status(state, Inn.Action.Repair, state.repaired)
    story = daily_status(state, Inn.Action.Story, state.story_done)
    commissions = if !cellar_open { QuestLog.Status.Hidden }
        else if count == 0 { QuestLog.Status.Active } else { QuestLog.Status.Ready }
    entries : List(QuestLog.Entry)
    entries = [
        { id: "cellar", title: "Cellar renown", status: cellar_status, pinned: Bool.True,
            objectives_done: if state.renown > 4 { 4 } else { state.renown }, objectives_total: 4 },
        { id: "repair", title: "Repair today", status: repairs, pinned: Bool.False,
            objectives_done: if state.repaired { 1 } else { 0 }, objectives_total: 1 },
        { id: "story", title: "Story tonight", status: story, pinned: Bool.False,
            objectives_done: if state.story_done { 1 } else { 0 }, objectives_total: 1 },
        { id: "orders", title: "Fillable commissions", status: commissions, pinned: Bool.False,
            objectives_done: count, objectives_total: 3 },
    ]
    match QuestLog.project(entries, QuestLog.Filter.All, 0, 4) {
        Err(_) => "ERROR invalid journal."
        Ok(page) => Str.join_with(["JOURNAL: ", Str.join_with(List.map(page.rows, journal_line), "; ")], "")
    }
}

daily_status : Inn.State, Inn.Action, Bool -> QuestLog.Status
daily_status = |state, action, done| {
    if done { QuestLog.Status.Done }
    else { match Inn.act(state, action) {
        Ok(_) => QuestLog.Status.Ready
        _ => QuestLog.Status.Active
    } }
}

journal_line : QuestLog.Entry -> Str
journal_line = |entry| {
    status = match entry.status {
        QuestLog.Status.Hidden => "hidden"
        QuestLog.Status.Active => "active"
        QuestLog.Status.Ready => "ready"
        QuestLog.Status.Done => "done"
    }
    Str.join_with([entry.title, " ", U64.to_str(entry.objectives_done), "/", U64.to_str(entry.objectives_total), " ", status], "")
}

read_order : Str -> Try(Inn.Order, [Invalid])
read_order = |name| match name {
    "provisions" => Ok(Inn.Order.Provisions)
    "preserves" => Ok(Inn.Order.Preserves)
    "crates" => Ok(Inn.Order.Crates)
    _ => Err(Invalid)
}

order_board : Str
order_board = Str.join_with(["ORDERS (one turn each):", order_line("provisions", Inn.Order.Provisions),
    order_line("preserves", Inn.Order.Preserves), order_line("crates", Inn.Order.Crates)], " ")

order_line : Str, Inn.Order -> Str
order_line = |name, order| {
    quote = Inn.quote_order(order)
    Str.join_with([name, " ", U64.to_str(quote.wood), " wood + ", U64.to_str(quote.herbs),
        " herbs -> ", U64.to_str(quote.coins), " coins."], "")
}

dispatch : Model, Inn.Order -> Model
dispatch = |model, order| match Inn.dispatch_order(model.state, order) {
    Ok(state) => { ..model, state, reply: "ORDER SENT." }
    Err(reason) => {
        reply = match reason {
            Inn.OrderFailure.BadState => "ERROR invalid inn state."
            Inn.OrderFailure.CellarLocked => "CELLAR LOCKED. Reach four renown before dispatching orders."
            Inn.OrderFailure.NoTurns => "No turns left. Type tomorrow."
            Inn.OrderFailure.NotEnoughStock => "Not enough supplies for that order."
            Inn.OrderFailure.CoinLimit => "The order would exceed the coin limit."
        }
        { ..model, reply }
    }
}

perform : Model, Inn.Action, Str -> Model
perform = |model, action, message| resolve(model, Inn.act(model.state, action), message)

resolve : Model, Try(Inn.State, Inn.Failure), Str -> Model
resolve = |model, result, message| match result {
    Ok(state) => { ..model, state, reply: message }
    Err(reason) => {
        reply = match reason {
            Inn.Failure.BadState => "ERROR invalid inn state."
            Inn.Failure.NoTurns => "No turns left. Type tomorrow."
            Inn.Failure.NeedWood => "Repair needs two wood."
            Inn.Failure.NeedHerbs => "A batch needs an herb."
            Inn.Failure.NeedCoins => "Story night needs two coins."
            Inn.Failure.AlreadyToday => "Already done today."
            Inn.Failure.TurnsRemain => "Use your remaining turns first."
            Inn.Failure.FinalDay => "This calendar has ended. Start another game to continue."
        }
        { ..model, reply }
    }
}

view : Model -> Str
view = |model| {
    s = model.state
    cellar = if Inn.cellar_open(s) { "open" } else { "locked" }
    repaired = if s.repaired { "used" } else { "ready" }
    story_done = if s.story_done { "used" } else { "ready" }
    header = Str.join_with(["DRAGON INN day=", U64.to_str(s.day), " turns=", U64.to_str(s.turns), " cellar=", cellar], "")
    supplies = Str.join_with(["coins=", U64.to_str(s.coins), " wood=", U64.to_str(s.wood), " herbs=", U64.to_str(s.herbs),
        " renown=", U64.to_str(s.renown)], "")
    actions = Str.join_with(["repair=", repaired, " story=", story_done], "")
    Str.join_with([header, supplies, actions, model.reply], "\n")
}
