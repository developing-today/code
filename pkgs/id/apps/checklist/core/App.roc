import primitives.Primitives
import productivity_api.ProductivityApi
import lib.RocNum
import lib.Ui
import lib.Line
import sync.OrderedLog
import lib.RocJson
import cal.Icalendar
import cal.Recurrence
import lib.RocText

## checklist: offline shared checklists that merge without a server.
##
## Everyday utility gap suite, first app (#21554). Pure and deterministic:
## the app never reads a clock, and the same commands give the same lists on
## every platform.
##
## - Every change is an operation in an append-only log. Each writer keeps a
##   replica and works offline; `sync` merges two replicas by set union, so
##   any order of syncs reaches the same lists (a state-based CRDT).
## - Operations carry a Lamport clock and are kept in one total order:
##   clock, then writer, then the writer's sequence number.
## - An item's text, its done mark and its place in the list are separate
##   multi-value registers. An edit names the heads its writer had seen, so
##   two writers who tick and untick the same item, or reword it, without
##   seeing each other leave two heads. The list shows the later head and
##   marks the conflict; the next edit by anyone who has seen both heads
##   settles it. Nothing is dropped silently.
## - Order is a rank per item. New items go to the bottom; `move` picks a
##   rank between the neighbours, and equal ranks fall back to the item id,
##   so every replica shows the same order.
## - A delete wins over concurrent edits of the same item. `clear` deletes
##   the done items of the current list in one step.
## - Several named lists share one log; item ids are unique across them.

Op : {
    writer : Str,
    seq : U64,
    lamport : U64,
    uid : Str,
    kind : Str,
    list : Str,
    rank : U64,
    flag : U64,
    text : Str,
    prev : List(Str),
}

Replica : { name : Str, ops : List(Op), seq : U64 }

Model : {
    oversized : Str,
    replicas : List(Replica),
    current : Str,
    list : Str,
    show_done : Bool,
    selected_uid : Str,
    editing : Bool,
    steps : U64,
    last_msg : Str,
    locale : Str,
    challenge_active : Bool,
    challenge_set : U64,
    challenge_round : U64,
    challenge_score : I64,
    challenge_banked : I64,
    challenge_tries : U64,
    challenge_streak : U64,
    challenge_hint_used : Bool,
}

Register : { value : Op, heads : List(Op) }

Item : {
    uid : Str,
    list : Str,
    author : Str,
    text : Str,
    done : Bool,
    rank : U64,
    text_conflict : Bool,
    done_conflict : Bool,
    rank_conflict : Bool,
    deleted : Bool,
}

App := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

default_writer : Str
default_writer = "alice"

default_list : Str
default_list = "todo"

## Ranks start high so items can move above the first one.
first_rank : U64
first_rank = 1099511627776

rank_gap : U64
rank_gap = 1048576

max_items : U64
max_items = 500

init : U64 -> Model
init = |_seed| {
    oversized: "",
    replicas: [{ name: default_writer, ops: [], seq: 1 }],
    current: default_writer,
    list: default_list,
    show_done: Bool.True,
    selected_uid: "",
    editing: Bool.False,
    steps: 0,
    last_msg: "READY checklist replica=alice list=todo",
    locale: base_locale,
    challenge_active: Bool.False,
    challenge_set: 0,
    challenge_round: 0,
    challenge_score: 0,
    challenge_banked: 0,
    challenge_tries: 3,
    challenge_streak: 0,
    challenge_hint_used: Bool.False,
}

wants : Model -> Str
wants = |_model| "{}"

# --- Command dispatch ------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    if model.oversized != "" { model } else { dispatch(model, raw_ev) }
}

dispatch : Model, Str -> Model
dispatch = |model, raw_ev| {
    if Str.starts_with(raw_ev, "{") {
        next = handle_form_result(model, raw_ev)
        { ..next, steps: next.steps + 1 }
    } else {
        cmd = Line.parse_line(raw_ev)
        next = match cmd.command {
            "" => model
            "as" => handle_as(model, cmd.args)
            "list" => handle_list(model, cmd.args)
            "lists" => { ..model, last_msg: lists_report(current_ops(model)) }
            "add" => handle_add(model, cmd.args)
            "edit" => handle_edit(model, cmd.args)
            "select" => handle_select(model, cmd.args)
            "begin_edit" => begin_edit(model)
            "cancel_edit" => cancel_edit(model)
            "check" => handle_mark(model, cmd.args, 1)
            "uncheck" => handle_mark(model, cmd.args, 0)
            "move" => handle_move(model, cmd.args)
            "delete" => handle_delete(model, cmd.args)
            "clear" => handle_clear(model)
            "filter" => handle_filter(model, cmd.args)
            "locale" => handle_locale(model, cmd.args)
            "export_vtodo" => handle_export_vtodo(model, cmd.args)
            "graph" => handle_graph(model, cmd.args)
            "sync" => handle_sync(model, cmd.args)
            "syncall" => sync_all(model)
            "conflicts" => { ..model, last_msg: conflict_report(current_ops(model)) }
            "challenge" => start_challenge(model)
            "answer" => handle_answer(model, cmd.args)
            "hint" => handle_hint(model)
            "next" => handle_next(model)
            "help" => { ..model, last_msg: help_text }
            "quit" => { ..model, last_msg: "BYE checklist" }
            _ =>
                if model.challenge_active and List.is_empty(cmd.args) and (parse_u64(cmd.command)).ok {
                    handle_answer(model, [cmd.command])
                } else {
                    { ..model, last_msg: "ERROR: unknown_command ${cmd.command}" }
                }
        }
        if cmd.command == "" {
            next
        } else {
            # A deleted or out-of-list selection cannot be reopened from
            # a snapshot. Never carry an edit into another writer's copy.
            keep = next.current == model.current and (next.selected_uid == "" or (
                match find_create(current_ops(next), next.selected_uid) {
                    Ok(item) => item.list == next.list and !is_deleted(current_ops(next), item.uid)
                    Err(_) => Bool.False
                }
            ))
            if keep {
                { ..next, steps: next.steps + 1 }
            } else {
                { ..next, steps: next.steps + 1, selected_uid: "", editing: Bool.False }
            }
        }
    }
}

handle_form_result : Model, Str -> Model
handle_form_result = |model, raw| match RocJson.decode(raw) {
    Err(_) => model
    Ok(doc) => {
        form_id = RocJson.get_string_or(doc, "form_id", "")
        action_id = RocJson.get_string_or(doc, "action_id", "")
        values = json_field(doc, "values")
        if form_id == "add_task" and action_id == "add_task" {
            added = handle_add(model, [RocJson.get_string_or(values, "id", ""), RocJson.get_string_or(values, "text", "")])
            uid = RocJson.get_string_or(values, "id", "")
            if Str.starts_with(added.last_msg, "ADDED ") {
                { ..added, selected_uid: uid, editing: Bool.False }
            } else {
                added
            }
        } else if form_id == "edit_task" and action_id == "save_edit" {
            text = RocJson.get_string_or(values, "text", "")
            if text == "" {
                { ..model, last_msg: "ERROR: missing_text" }
            } else {
                edited = edit_register(model, model.selected_uid, "text", { ..blank_op, text: text }, |heads| "EDITED ${model.selected_uid} superseded=${U64.to_str(heads)}")
                { ..edited, editing: Bool.False }
            }
        } else {
            model
        }
    }
}

handle_select : Model, List(Str) -> Model
handle_select = |model, args| {
    uid = arg(args, 0)
    if has_create(current_ops(model), uid) and !is_deleted(current_ops(model), uid) {
        { ..model, selected_uid: uid, editing: Bool.False, last_msg: "SELECTED ${uid}" }
    } else {
        { ..model, last_msg: "ERROR: unknown_item ${uid}" }
    }
}

begin_edit : Model -> Model
begin_edit = |model| {
    if model.selected_uid == "" {
        { ..model, last_msg: "ERROR: no_selected_item" }
    } else {
        { ..model, editing: Bool.True, last_msg: "EDITING ${model.selected_uid}" }
    }
}

cancel_edit : Model -> Model
cancel_edit = |model| { ..model, editing: Bool.False, last_msg: "EDIT cancelled" }

help_text : Str
help_text = "COMMANDS: as <writer> | list <name> | lists | add <id> <text> | edit <id> <text> | check <id> | uncheck <id> | move <id> top|bottom|after <id> | delete <id> | clear | filter all|open | export_vtodo <uid-namespace> <YYYYMMDDTHHMMSSZ> | graph [export] | sync <from> <to> | syncall | conflicts | quit"

handle_as : Model, List(Str) -> Model
handle_as = |model, args| {
    name = arg(args, 0)
    if !valid_name(name) {
        { ..model, last_msg: "ERROR: invalid_name" }
    } else {
        replica = find_replica(model, name)
        {
            ..put_replica(model, replica),
            current: name,
            last_msg: "AS ${name} ops=${U64.to_str(List.len(replica.ops))}",
        }
    }
}

handle_list : Model, List(Str) -> Model
handle_list = |model, args| {
    name = arg(args, 0)
    if !valid_name(name) {
        { ..model, last_msg: "ERROR: invalid_name" }
    } else {
        live = list_items(current_ops(model), name)
        { ..model, list: name, last_msg: "LIST ${name} ${count_text(live)}" }
    }
}

handle_add : Model, List(Str) -> Model
handle_add = |model, args| {
    uid = arg(args, 0)
    text = join_from(args, 1)
    ops = current_ops(model)
    live = list_items(ops, model.list)
    if !valid_uid(uid) {
        { ..model, last_msg: "ERROR: invalid_id" }
    } else if has_create(ops, uid) {
        { ..model, last_msg: "ERROR: id_taken ${uid}" }
    } else if text == "" {
        { ..model, last_msg: "ERROR: missing_text" }
    } else if List.len(live) >= max_items {
        { ..model, last_msg: "ERROR: list_full" }
    } else {
        rank = bottom_rank(live)
        authored = author(model, { ..blank_op, uid: uid, kind: "create", list: model.list, rank: rank, text: text })
        { ..authored, last_msg: "ADDED ${uid} to ${model.list} by ${model.current}" }
    }
}

handle_edit : Model, List(Str) -> Model
handle_edit = |model, args| {
    uid = arg(args, 0)
    text = join_from(args, 1)
    if text == "" {
        { ..model, last_msg: "ERROR: missing_text" }
    } else {
        edit_register(model, uid, "text", { ..blank_op, text: text }, |heads| "EDITED ${uid} superseded=${U64.to_str(heads)}")
    }
}

handle_mark : Model, List(Str), U64 -> Model
handle_mark = |model, args, flag| {
    uid = arg(args, 0)
    word = if flag == 1 { "CHECKED" } else { "UNCHECKED" }
    edit_register(model, uid, "done", { ..blank_op, flag: flag }, |heads| "${word} ${uid} superseded=${U64.to_str(heads)}")
}

handle_move : Model, List(Str) -> Model
handle_move = |model, args| {
    uid = arg(args, 0)
    place = arg(args, 1)
    ops = current_ops(model)
    match find_create(ops, uid) {
        Err(_) => { ..model, last_msg: "ERROR: unknown_item ${uid}" }
        Ok(create) => {
            others = List.keep_if(list_items(ops, create.list), |it| it.uid != uid)
            target = match place {
                "top" => Ok(top_rank(others))
                "bottom" => Ok(bottom_rank(others))
                "after" => rank_after(others, arg(args, 2), uid)
                _ => Err("invalid_position")
            }
            match target {
                Err(reason) => { ..model, last_msg: "ERROR: ${reason}" }
                Ok(rank) => edit_register(model, uid, "rank", { ..blank_op, rank: rank }, |heads| "MOVED ${uid} ${place} superseded=${U64.to_str(heads)}")
            }
        }
    }
}

handle_delete : Model, List(Str) -> Model
handle_delete = |model, args| {
    uid = arg(args, 0)
    edit_register(model, uid, "delete", blank_op, |_heads| "DELETED ${uid}")
}

handle_clear : Model -> Model
handle_clear = |model| {
    done = List.keep_if(list_items(current_ops(model), model.list), |it| it.done)
    cleared = List.fold(done, model, |acc, it| author(acc, { ..blank_op, uid: it.uid, kind: "delete" }))
    { ..cleared, last_msg: "CLEARED ${U64.to_str(List.len(done))} from ${model.list}" }
}

handle_filter : Model, List(Str) -> Model
handle_filter = |model, args| match arg(args, 0) {
    "all" => { ..model, show_done: Bool.True, last_msg: "FILTER all" }
    "open" => { ..model, show_done: Bool.False, last_msg: "FILTER open" }
    _ => { ..model, last_msg: "ERROR: invalid_filter" }
}

# --- Host localization catalog (packaged, slice 2 of #21857) ---------------
#
# The packaged catalog (locales/catalogue.json) pins Fluent messages to the
# Checklist release: English is the base catalog and the Arabic file is a
# demonstration overlay that a user must select explicitly. Only display
# strings are translatable; protocol help, item text, event IDs and action
# commands are never translated. Locale is presenter state only: it is not
# an operation, so editing or ticking under a translation yields the same
# item and event identity as the English baseline.

app_release : Str
app_release = "0.1.0"

catalog_format : Str
catalog_format = "fluent/1"

base_locale : Str
base_locale = "en-US"

overlay_locale : Str
overlay_locale = "ar"

overlay_id : Str
overlay_id = "checklist-ar-example-v1"

overlay_publisher : Str
overlay_publisher = "example:checklist-translations"

## The locale a selection names, or the current one when it is not packaged.
known_locale : Str -> Bool
known_locale = |locale| locale == base_locale or locale == overlay_locale

locale_source : Str -> Str
locale_source = |locale| if locale == overlay_locale { "overlay" } else { "base" }

locale_report : Str -> Str
locale_report = |locale|
    if locale == overlay_locale {
        "LOCALE ${locale} app=checklist release=${app_release} source=overlay overlay=${overlay_id} publisher=${overlay_publisher}"
    } else {
        "LOCALE ${locale} app=checklist release=${app_release} source=base"
    }

handle_locale : Model, List(Str) -> Model
handle_locale = |model, args| match arg(args, 0) {
    "" => { ..model, last_msg: locale_report(model.locale) }
    "en" => { ..model, locale: base_locale, last_msg: locale_report(base_locale) }
    "en-US" => { ..model, locale: base_locale, last_msg: locale_report(base_locale) }
    "ar" => { ..model, locale: overlay_locale, last_msg: locale_report(overlay_locale) }
    other => { ..model, last_msg: "ERROR: unsupported_locale ${other}" }
}

## checklist-title for the selected locale.
localized_title : Model -> Str
localized_title = |model|
    if model.locale == overlay_locale {
        "قائمة التحقق: ${model.list}"
    } else {
        "Checklist: ${model.list}"
    }

## checklist-item-count for the selected locale, with its plural rules.
localized_count : Model, U64 -> Str
localized_count = |model, count| {
    n = U64.to_str(count)
    if model.locale == overlay_locale {
        if count == 0 {
            "لا عناصر"
        } else if count == 1 {
            "عنصر واحد"
        } else if count == 2 {
            "عنصران"
        } else if count >= 3 and count <= 10 {
            "${n} عناصر"
        } else if count >= 11 and count <= 99 {
            "${n} عنصرًا"
        } else {
            "${n} عنصر"
        }
    } else if count == 1 {
        "1 item"
    } else {
        "${n} items"
    }
}

## checklist-empty-state. The packaged Arabic overlay omits this message,
## so the Arabic presenter falls back to the readable English base string.
localized_empty_state : Model -> Str
localized_empty_state = |_model| "No items yet"

## Visible provenance for the catalog in use, publisher included whenever
## the explicitly selected overlay supplies the messages.
locale_note : Model -> Str
locale_note = |model|
    if model.locale == overlay_locale {
        "Locale: ar · overlay ${overlay_id} by ${overlay_publisher} · checklist ${app_release} · ${catalog_format}"
    } else {
        "Locale: en-US · base catalog · checklist ${app_release} · ${catalog_format}"
    }

## Export the selected list's reconciled projection. The caller supplies and
## persists a globally unique namespace plus a reproducible UTC DTSTAMP; item
## IDs are stable inside that namespace. Tombstones and operation-log metadata
## are never exported, and the display filter does not hide completed tasks.
handle_export_vtodo : Model, List(Str) -> Model
handle_export_vtodo = |model, args| {
    namespace = arg(args, 0)
    stamp_text = arg(args, 1)
    if !valid_vtodo_uid(namespace) {
        { ..model, last_msg: "ERROR: invalid_vtodo_namespace" }
    } else {
        match parse_export_stamp(stamp_text) {
            Err(_) => { ..model, last_msg: "ERROR: invalid_vtodo_stamp" }
            Ok(stamp) => {
                items = List.keep_if(list_items(current_ops(model), model.list), |item| !item.deleted)
                tasks = List.map(items, |item| {
                    uid: task_uid(namespace, model.list, item.uid),
                    title: item.text,
                    done: item.done,
                })
                match Icalendar.export_tasks(stamp, tasks) {
                    Ok(calendar) => { ..model, last_msg: calendar }
                    Err(Icalendar.TaskFailure.EmptyCalendar) => { ..model, last_msg: "ERROR: vtodo_empty_list" }
                    Err(Icalendar.TaskFailure.TooManyTasks) => { ..model, last_msg: "ERROR: vtodo_list_too_large" }
                    Err(Icalendar.TaskFailure.BadStamp) => { ..model, last_msg: "ERROR: invalid_vtodo_stamp" }
                    Err(Icalendar.TaskFailure.BadTask({ reason, .. })) =>
                        { ..model, last_msg: "ERROR: invalid_vtodo_task ${vtodo_task_problem(reason)}" }
                }
            }
        }
    }
}

## Dots separate components; plus-delimited byte values escape dots, plus
## signs, and punctuation outside the calendar writer's safe alphabet.
task_uid : Str, Str, Str -> Str
task_uid = |namespace, list, item| {
    encode = |value| Str.join_with(List.map(Str.to_utf8(value), |b|
        if (b >= 48 and b <= 57) or (b >= 65 and b <= 90) or (b >= 97 and b <= 122) or b == 45 or b == 64 or b == 95 {
            RocText.text_of([b])
        } else {
            "+${U8.to_str(b)}+"
        }), "")
    Str.join_with([encode(namespace), list, encode(item)], ".")
}

vtodo_task_problem : Icalendar.TaskProblem -> Str
vtodo_task_problem = |problem| match problem {
    Icalendar.TaskProblem.BadUid => "uid"
    Icalendar.TaskProblem.DuplicateUid => "duplicate_uid"
    Icalendar.TaskProblem.TitleTooLong => "title_too_long"
    Icalendar.TaskProblem.BadTitleControl => "invalid_title"
}

handle_graph : Model, List(Str) -> Model
handle_graph = |model, args| {
    sub = arg(args, 0)
    if sub == "export" {
        exported = graph_records_of(all_items(current_ops(model)))
        { ..model, last_msg: if exported == "" { "GRAPH_EXPORT empty" } else { exported } }
    } else if sub == "" {
        items = all_items(current_ops(model))
        lists = names_of(items)
        { ..model, last_msg: "GRAPH items=${U64.to_str(List.len(items))} lists=${U64.to_str(List.len(lists))}" }
    } else {
        { ..model, last_msg: "ERROR: usage: graph [export]" }
    }
}

## Author an edit to an existing item. The new operation supersedes every
## head of the register its writer can see.
edit_register : Model, Str, Str, Op, (U64 -> Str) -> Model
edit_register = |model, uid, kind, fields, message| {
    ops = current_ops(model)
    match find_create(ops, uid) {
        Err(_) => { ..model, last_msg: "ERROR: unknown_item ${uid}" }
        Ok(create) =>
            if is_deleted(ops, uid) {
                { ..model, last_msg: "ERROR: deleted_item ${uid}" }
            } else {
                heads = if kind == "delete" { [] } else { register(ops, create, kind).heads }
                op = { ..fields, uid: uid, kind: kind, prev: List.map(heads, op_id) }
                authored = author(model, op)
                { ..authored, last_msg: message(List.len(heads)) }
            }
    }
}

handle_sync : Model, List(Str) -> Model
handle_sync = |model, args| {
    from_name = arg(args, 0)
    to_name = arg(args, 1)
    if !has_replica(model, from_name) {
        { ..model, last_msg: "ERROR: unknown_replica ${from_name}" }
    } else if !has_replica(model, to_name) {
        { ..model, last_msg: "ERROR: unknown_replica ${to_name}" }
    } else {
        source = find_replica(model, from_name)
        target = find_replica(model, to_name)
        merged = OrderedLog.merge(target.ops, source.ops, op_id, op_lt)
        added = List.len(merged) - List.len(target.ops)
        {
            ..put_replica(model, with_log(target.name, target.seq, merged)),
            last_msg: "SYNCED ${from_name} -> ${to_name} new=${U64.to_str(added)} ops=${U64.to_str(List.len(merged))}",
        }
    }
}

sync_all : Model -> Model
sync_all = |model| {
    everything = OrderedLog.merge_all(List.map(model.replicas, |r| r.ops), op_id, op_lt)
    highest = OrderedLog.high_water(everything, |op| op.writer, |op| op.seq)
    {
        ..model,
        replicas: List.map(model.replicas, |r| {
            own = Dict.get(highest, r.name) ?? 0
            { ..r, ops: everything, seq: RocNum.max_u64(r.seq, own + 1) }
        }),
        last_msg: "SYNCED all replicas=${U64.to_str(List.len(model.replicas))} ops=${U64.to_str(List.len(everything))}",
    }
}

# --- Ranks -----------------------------------------------------------------

bottom_rank : List(Item) -> U64
bottom_rank = |row| match List.last(row) {
    Ok(last) => last.rank + rank_gap
    Err(_) => first_rank
}

top_rank : List(Item) -> U64
top_rank = |row| match List.first(row) {
    Ok(first) => if first.rank > rank_gap { first.rank - rank_gap } else { first.rank / 2 }
    Err(_) => first_rank
}

## A rank strictly between the anchor and the item after it.
rank_after : List(Item), Str, Str -> Try(U64, Str)
rank_after = |row, anchor, uid| {
    if anchor == uid {
        Err("move_after_self")
    } else {
        match index_where(row, |it| it.uid == anchor, 0) {
            Err(_) => Err("unknown_anchor ${anchor}")
            Ok(idx) => {
                low = (List.get(row, idx) ?? blank_item).rank
                match List.get(row, idx + 1) {
                    Err(_) => Ok(low + rank_gap)
                    Ok(next) => {
                        mid = low + (next.rank - low) / 2
                        if mid == low { Err("no_room") } else { Ok(mid) }
                    }
                }
            }
        }
    }
}

index_where : List(Item), (Item -> Bool), U64 -> Try(U64, [NotFound])
index_where = |row, pred, idx| match List.get(row, idx) {
    Err(_) => Err(NotFound)
    Ok(it) => if pred(it) { Ok(idx) } else { index_where(row, pred, idx + 1) }
}

# --- Replicas and the operation log ----------------------------------------

blank_op : Op
blank_op = { writer: "", seq: 0, lamport: 0, uid: "", kind: "", list: "", rank: 0, flag: 0, text: "", prev: [] }

blank_item : Item
blank_item = {
    uid: "",
    list: "",
    author: "",
    text: "",
    done: Bool.False,
    rank: 0,
    text_conflict: Bool.False,
    done_conflict: Bool.False,
    rank_conflict: Bool.False,
    deleted: Bool.False,
}

op_id : Op -> Str
op_id = |op| "${op.writer}#${U64.to_str(op.seq)}"

## The total order every replica keeps: Lamport clock, writer, sequence.
op_lt : Op, Op -> Bool
op_lt = |a, b| {
    if a.lamport != b.lamport {
        a.lamport < b.lamport
    } else if a.writer != b.writer {
        str_lt(a.writer, b.writer)
    } else {
        a.seq < b.seq
    }
}

## A peer can return operations authored before we restored an older
## snapshot. Advance the writer past those IDs before accepting new edits.
with_log : Str, U64, List(Op) -> Replica
with_log = |name, next, ops| {
    own = List.fold(ops, 0, |acc, o| if o.writer == name { RocNum.max_u64(acc, o.seq) } else { acc })
    { name, ops, seq: RocNum.max_u64(next, own + 1) }
}

has_replica : Model, Str -> Bool
has_replica = |model, name| List.any(model.replicas, |r| r.name == name)

find_replica : Model, Str -> Replica
find_replica = |model, name| match List.find_first(model.replicas, |r| r.name == name) {
    Ok(r) => r
    Err(_) => { name: name, ops: [], seq: 1 }
}

put_replica : Model, Replica -> Model
put_replica = |model, replica| {
    if has_replica(model, replica.name) {
        { ..model, replicas: List.map(model.replicas, |r| if r.name == replica.name { replica } else { r }) }
    } else {
        { ..model, replicas: List.append(model.replicas, replica) }
    }
}

current_ops : Model -> List(Op)
current_ops = |model| find_replica(model, model.current).ops

## Stamp an operation as the current writer's next one and append it to that
## writer's replica.
author : Model, Op -> Model
author = |model, fields| {
    replica = find_replica(model, model.current)
    clock = match List.last(replica.ops) {
        Ok(last) => last.lamport + 1
        Err(_) => 1
    }
    op = { ..fields, writer: replica.name, seq: replica.seq, lamport: clock }
    put_replica(model, { ..replica, ops: List.append(replica.ops, op), seq: replica.seq + 1 })
}

# --- Projection -------------------------------------------------------------

## The first `create` for an id in log order owns it; a later create of the
## same id by another writer is ignored.
find_create : List(Op), Str -> Try(Op, [NotFound])
find_create = |ops, uid| List.find_first(ops, |o| o.kind == "create" and o.uid == uid)

has_create : List(Op), Str -> Bool
has_create = |ops, uid| List.any(ops, |o| o.kind == "create" and o.uid == uid)

## Heads of one register of an item: the create and every edit of that kind
## that no other candidate supersedes. The last head in log order is shown.
register : List(Op), Op, Str -> Register
register = |ops, create, kind| {
    edits = List.keep_if(ops, |o| o.uid == create.uid and o.kind == kind)
    candidates = List.prepend(edits, create)
    superseded = List.fold(candidates, [], |acc, o| List.concat(acc, o.prev))
    heads = List.keep_if(candidates, |o| !(List.any(superseded, |id| id == op_id(o))))
    live = if List.is_empty(heads) { [create] } else { heads }
    { value: List.last(live) ?? create, heads: live }
}

is_deleted : List(Op), Str -> Bool
is_deleted = |ops, uid| List.any(ops, |o| o.uid == uid and o.kind == "delete")

creates : List(Op) -> List(Op)
creates = |ops| List.fold(ops, [], |acc, o| {
    if o.kind == "create" and !(List.any(acc, |c| c.uid == o.uid)) { List.append(acc, o) } else { acc }
})

item_of : List(Op), Op -> Item
item_of = |ops, create| {
    text = register(ops, create, "text")
    done = register(ops, create, "done")
    rank = register(ops, create, "rank")
    {
        uid: create.uid,
        list: create.list,
        author: create.writer,
        text: text.value.text,
        done: done.value.flag == 1,
        rank: rank.value.rank,
        text_conflict: List.len(text.heads) > 1,
        done_conflict: List.len(done.heads) > 1,
        rank_conflict: List.len(rank.heads) > 1,
        deleted: is_deleted(ops, create.uid),
    }
}

item_lt : Item, Item -> Bool
item_lt = |a, b| if a.rank != b.rank { a.rank < b.rank } else { str_lt(a.uid, b.uid) }

insert_item : List(Item), Item -> List(Item)
insert_item = |row, item| {
    before = List.keep_if(row, |it| item_lt(it, item))
    List.concat(List.append(before, item), List.drop_first(row, List.len(before)))
}

## Every live item, sorted by rank and then id.
all_items : List(Op) -> List(Item)
all_items = |ops| List.fold(creates(ops), [], |acc, c| {
    it = item_of(ops, c)
    if it.deleted { acc } else { insert_item(acc, it) }
})

list_items : List(Op), Str -> List(Item)
list_items = |ops, name| List.keep_if(all_items(ops), |it| it.list == name)

shown_items : Model -> List(Item)
shown_items = |model| {
    live = list_items(current_ops(model), model.list)
    if model.show_done { live } else { List.keep_if(live, |it| !it.done) }
}

list_names : List(Op) -> List(Str)
list_names = |ops| names_of(all_items(ops))

names_of : List(Item) -> List(Str)
names_of = |items| List.fold(items, [], |acc, it| {
    if List.any(acc, |n| n == it.list) { acc } else { insert_name(acc, it.list) }
})

insert_name : List(Str), Str -> List(Str)
insert_name = |names, name| {
    before = List.keep_if(names, |n| str_lt(n, name))
    List.concat(List.append(before, name), List.drop_first(names, List.len(before)))
}

done_count : List(Item) -> U64
done_count = |live| List.len(List.keep_if(live, |it| it.done))

count_text : List(Item) -> Str
count_text = |live| "done=${U64.to_str(done_count(live))}/${U64.to_str(List.len(live))}"

lists_report : List(Op) -> Str
lists_report = |ops| describe_lists(all_items(ops))

describe_lists : List(Item) -> Str
describe_lists = |items| {
    names = names_of(items)
    if List.is_empty(names) {
        "LISTS none"
    } else {
        parts = List.map(names, |n| {
            live = List.keep_if(items, |it| it.list == n)
            "${n}=${U64.to_str(done_count(live))}/${U64.to_str(List.len(live))}"
        })
        "LISTS ${Str.join_with(parts, ",")}"
    }
}

conflict_kinds : Item -> List(Str)
conflict_kinds = |it| {
    a = if it.text_conflict { ["text"] } else { [] }
    b = if it.done_conflict { List.append(a, "done") } else { a }
    if it.rank_conflict { List.append(b, "order") } else { b }
}

conflict_report : List(Op) -> Str
conflict_report = |ops| describe_conflicts(all_items(ops))

describe_conflicts : List(Item) -> Str
describe_conflicts = |items| {
    found = List.fold(items, [], |acc, it| List.concat(acc, List.map(conflict_kinds(it), |k| "${it.uid}:${k}")))
    if List.is_empty(found) { "CONFLICTS none" } else { "CONFLICTS ${Str.join_with(found, ",")}" }
}

## One line per live item, for tests and replica comparison.
digest : List(Op) -> Str
digest = |ops| Str.join_with(List.map(all_items(ops), digest_line), "\n")

digest_line : Item -> Str
digest_line = |it| {
    mark = if it.done { "x" } else { " " }
    t = if it.text_conflict { "T" } else { "-" }
    d = if it.done_conflict { "D" } else { "-" }
    o = if it.rank_conflict { "O" } else { "-" }
    "${it.uid}|${it.list}|${it.text}|${mark}|${t}${d}${o}"
}

# --- Arcade challenge mode -------------------------------------------------
#
# 5 escalating rounds per set. Each round describes a seeded checklist
# scenario in the question text; the answer is computed from the scenario
# numbers in code below, never stored as a bare literal. Scoring is
# 100/60/30 by try plus a streak bonus of 10 per consecutive correct round
# already in the streak; hint costs 25 (once per round). Reaching the
# 300-point goal by the end of round 5 wins. Challenge state is presenter
# state only: it writes no operation, so lists and replicas are untouched.

button_row : Str
button_row = "[Challenge] [Hint] [Next] [Help]"

challenge_goal : I64
challenge_goal = 300

challenge_help : Str
challenge_help = "Arcade: challenge starts 5 rounds, answer <n> (or a bare number) guesses a count (3 tries per round), hint costs 25 points, next banks a finished set and starts a harder one. Reach 300 points to win."

hud_line : Model -> Str
hud_line = |model| "Goal: ${I64.to_str(challenge_goal)} | Score: ${I64.to_str(model.challenge_score)} | Banked: ${I64.to_str(model.challenge_banked)} | Round: ${U64.to_str(model.challenge_round)}/5 | Tries: ${U64.to_str(model.challenge_tries)} | Streak: ${U64.to_str(model.challenge_streak)}"

challenge_question : U64, U64 -> { prompt : Str, answer : U64, step : Str }
challenge_question = |set, round| {
    if set == 1 and round == 1 {
        { prompt: "A list has 8 items and 3 are done. How many items are still open?", answer: 8 - 3, step: "open items are the total minus the done count" }
    } else if set == 1 and round == 2 {
        { prompt: "A list has 12 items and 7 are done. You check 2 more open items. How many items are done now?", answer: 7 + 2, step: "start from the done count and add the newly checked items" }
    } else if set == 1 and round == 3 {
        { prompt: "Groceries has 6 items with 2 done, and errands has 4 items with 3 done. How many done items are there across both lists?", answer: 2 + 3, step: "add the done counts of the two lists" }
    } else if set == 1 and round == 4 {
        { prompt: "A list has 15 items and 6 are done. You run clear, which deletes the done items. How many items remain?", answer: 15 - 6, step: "clear removes exactly the done items" }
    } else if set == 1 {
        { prompt: "A list has 20 items and 11 are done. You delete 3 open items and check 2 open items. How many items are still open?", answer: (20 - 11) - 3 - 2, step: "first work out the open count, then apply each change to it" }
    } else if set == 2 and round == 1 {
        { prompt: "A list has 24 items and 9 are done. How many items are still open?", answer: 24 - 9, step: "open items are the total minus the done count" }
    } else if set == 2 and round == 2 {
        { prompt: "Groceries has 18 items with 7 done, and errands has 13 items with 5 done. How many open items are there across both lists?", answer: (18 - 7) + (13 - 5), step: "work out each list's open count, then add them" }
    } else if set == 2 and round == 3 {
        { prompt: "A list has 30 items and 12 are done. You run clear, add 5 new items, and check 2 of them. How many items does the list have now?", answer: 30 - 12 + 5, step: "clear removes the done items and adding grows the list; checking changes no total" }
    } else if set == 2 and round == 4 {
        { prompt: "Home has 14 items with 6 done, work has 11 items with 4 done, and travel has 9 items with 9 done. How many done items are there across all three lists?", answer: 6 + 4 + 9, step: "add the done counts of all three lists" }
    } else if set == 2 {
        { prompt: "A list has 40 items and 17 are done. You delete 4 open items, check 5 open items, and add 6 new open items. How many items are still open?", answer: (40 - 17) - 4 - 5 + 6, step: "first work out the open count, then apply each change to it" }
    } else if round == 1 {
        { prompt: "A list has 36 items and 14 are done. You set filter open. How many items are shown?", answer: 36 - 14, step: "filter open shows exactly the open items" }
    } else if round == 2 {
        { prompt: "Groceries has 22 items with 9 done, errands has 17 items with 6 done, and travel has 15 items with 15 done. How many open items are there across all three lists?", answer: (22 - 9) + (17 - 6) + (15 - 15), step: "work out each list's open count, then add them" }
    } else if round == 3 {
        { prompt: "A list has 48 items and 19 are done. You run clear, add 7 new items, check 3 of them, and delete 2 open items. How many items does the list have now?", answer: 48 - 19 + 7 - 2, step: "track the total through clear, adds and deletes; checking changes no total" }
    } else if round == 4 {
        { prompt: "A list has 55 items and 23 are done. You check 8 open items, uncheck 3 done items, and delete 5 open items. How many items are done now?", answer: 23 + 8 - 3, step: "track the done count; deleting open items does not change it" }
    } else {
        { prompt: "A list has 64 items and 27 are done. You delete 6 open items, check 9 open items, add 10 new items, and check 4 of the new ones. How many items are still open?", answer: (64 - 27) - 6 - 9 + 10 - 4, step: "first work out the open count, then apply each change to it" }
    }
}

challenge_answer : U64, U64 -> U64
challenge_answer = |set, round| (challenge_question(set, round)).answer

challenge_hint_text : Model -> Str
challenge_hint_text = |model| {
    question = challenge_question(model.challenge_set, model.challenge_round)
    margin = question.answer / 3 + 2
    low = if question.answer > margin { question.answer - margin } else { 0 }
    high = question.answer + margin
    "the answer is between ${U64.to_str(low)} and ${U64.to_str(high)}; first step: ${question.step}."
}

try_points : U64 -> I64
try_points = |tries| match tries {
    3 => 100
    2 => 60
    _ => 30
}

streak_bonus : U64 -> I64
streak_bonus = |streak| match streak {
    0 => 0
    1 => 10
    2 => 20
    3 => 30
    _ => 40
}

challenge_grade : I64 -> Str
challenge_grade = |score| if score >= 500 { "S" } else if score >= 400 { "A" } else if score >= 300 { "B" } else if score >= 200 { "C" } else { "D" }

finish_banner : I64 -> Str
finish_banner = |score| if score >= challenge_goal { "WIN! You reached the ${I64.to_str(challenge_goal)}-point goal!" } else { "LOSE - round 5 finished below the ${I64.to_str(challenge_goal)}-point goal." }

start_challenge : Model -> Model
start_challenge = |model| { ..model, challenge_active: Bool.True, challenge_set: 1, challenge_round: 1, challenge_score: 0, challenge_banked: 0, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False, last_msg: "Challenge started! Reach ${I64.to_str(challenge_goal)} points in 5 rounds. Round 1/5 is below; answer with answer <n>. ${challenge_help}" }

correct_answer : Model -> Model
correct_answer = |model| {
    points = try_points(model.challenge_tries) + streak_bonus(model.challenge_streak)
    score = model.challenge_score + points
    streak = model.challenge_streak + 1
    if model.challenge_round < 5 {
        { ..model, challenge_score: score, challenge_streak: streak, challenge_round: model.challenge_round + 1, challenge_tries: 3, challenge_hint_used: Bool.False, last_msg: "Correct! +${I64.to_str(points)} points (score ${I64.to_str(score)}). Round ${U64.to_str(model.challenge_round + 1)}/5 is below." }
    } else {
        { ..model, challenge_active: Bool.False, challenge_score: score, challenge_streak: streak, last_msg: "Correct! +${I64.to_str(points)} points. ${finish_banner(score)} Final score ${I64.to_str(score)}, grade ${challenge_grade(score)}. Type next to bank it and start a harder set." }
    }
}

wrong_answer : Model -> Model
wrong_answer = |model| {
    tries = model.challenge_tries - 1
    answer = challenge_answer(model.challenge_set, model.challenge_round)
    if tries > 0 {
        message = if tries == 1 { "Wrong. DANGER: last try! One try left in round ${U64.to_str(model.challenge_round)}/5." } else { "Wrong. ${U64.to_str(tries)} tries left in round ${U64.to_str(model.challenge_round)}/5." }
        { ..model, challenge_tries: tries, last_msg: message }
    } else if model.challenge_round < 5 {
        { ..model, challenge_round: model.challenge_round + 1, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False, last_msg: "Wrong. Out of tries - the answer was ${U64.to_str(answer)}. Round ${U64.to_str(model.challenge_round + 1)}/5 is below." }
    } else {
        { ..model, challenge_active: Bool.False, challenge_tries: 0, challenge_streak: 0, last_msg: "Wrong. Out of tries - the answer was ${U64.to_str(answer)}. ${finish_banner(model.challenge_score)} Final score ${I64.to_str(model.challenge_score)}, grade ${challenge_grade(model.challenge_score)}. Type next to bank it and start a harder set." }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, args| {
    parsed = parse_u64(arg(args, 0))
    if !model.challenge_active {
        { ..model, last_msg: "No challenge round is active. Type challenge to start." }
    } else if List.len(args) != 1 or !parsed.ok {
        { ..model, last_msg: "Answer with a whole number, like answer 7. No try used." }
    } else if parsed.value == challenge_answer(model.challenge_set, model.challenge_round) {
        correct_answer(model)
    } else {
        wrong_answer(model)
    }
}

handle_hint : Model -> Model
handle_hint = |model| {
    if !model.challenge_active {
        { ..model, last_msg: "No hint available - no challenge round is active. Type challenge to start." }
    } else if model.challenge_hint_used {
        { ..model, last_msg: "Hint already used this round: ${challenge_hint_text(model)}" }
    } else {
        score = model.challenge_score - 25
        { ..model, challenge_score: score, challenge_hint_used: Bool.True, last_msg: "Hint (-25 points, score ${I64.to_str(score)}): ${challenge_hint_text(model)}" }
    }
}

handle_next : Model -> Model
handle_next = |model| {
    if model.challenge_active {
        { ..model, last_msg: "Finish this set first - round ${U64.to_str(model.challenge_round)}/5 is still in play." }
    } else if model.challenge_set == 0 {
        { ..model, last_msg: "No finished challenge to bank. Type challenge to start." }
    } else {
        banked = model.challenge_banked + model.challenge_score
        set = model.challenge_set + 1
        { ..model, challenge_active: Bool.True, challenge_set: set, challenge_round: 1, challenge_score: 0, challenge_banked: banked, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False, last_msg: "Banked ${I64.to_str(model.challenge_score)} points (banked total ${I64.to_str(banked)}). Harder set ${U64.to_str(set)}: round 1/5, goal ${I64.to_str(challenge_goal)}." }
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if model.challenge_set == 0 {
        []
    } else if model.challenge_active {
        question = challenge_question(model.challenge_set, model.challenge_round)
        base = [
            "Challenge set ${U64.to_str(model.challenge_set)} - round ${U64.to_str(model.challenge_round)}/5 - goal ${I64.to_str(challenge_goal)}",
            question.prompt,
            "Score: ${I64.to_str(model.challenge_score)} | Banked: ${I64.to_str(model.challenge_banked)} | Tries left: ${U64.to_str(model.challenge_tries)} | Streak: ${U64.to_str(model.challenge_streak)}",
        ]
        with_danger = if model.challenge_tries == 1 { List.append(base, "DANGER: last try!") } else { base }
        with_final = if model.challenge_round == 5 and model.challenge_score < challenge_goal { List.append(with_danger, "DANGER: final round - you need ${I64.to_str(challenge_goal - model.challenge_score)} more points to win!") } else { with_danger }
        if model.challenge_hint_used { List.append(with_final, "Hint: ${challenge_hint_text(model)}") } else { with_final }
    } else {
        [
            finish_banner(model.challenge_score),
            "Final score: ${I64.to_str(model.challenge_score)} | Banked: ${I64.to_str(model.challenge_banked)} | Grade: ${challenge_grade(model.challenge_score)}",
            "Type next to bank ${I64.to_str(model.challenge_score)} points and start a harder set, or challenge to restart.",
        ]
    }
}

digit_u64 : U8 -> U64
digit_u64 = |b| match b {
    48 => 0
    49 => 1
    50 => 2
    51 => 3
    52 => 4
    53 => 5
    54 => 6
    55 => 7
    56 => 8
    _ => 9
}

digit_i64 : U8 -> I64
digit_i64 = |b| match b {
    48 => 0
    49 => 1
    50 => 2
    51 => 3
    52 => 4
    53 => 5
    54 => 6
    55 => 7
    56 => 8
    _ => 9
}

parse_u64 : Str -> { value : U64, ok : Bool }
parse_u64 = |text| {
    bytes = Str.to_utf8(text)
    parsed = List.fold(bytes, { value: 0, ok: Bool.True }, |acc, b| if b >= 48 and b <= 57 { if acc.value > 999999999 { acc } else { { value: acc.value * 10 + digit_u64(b), ok: acc.ok } } } else { { value: acc.value, ok: Bool.False } })
    { value: parsed.value, ok: parsed.ok and !List.is_empty(bytes) }
}

parse_i64_digits : List(U8) -> { value : I64, ok : Bool }
parse_i64_digits = |bytes| {
    parsed = List.fold(bytes, { value: 0, ok: Bool.True }, |acc, b| if b >= 48 and b <= 57 { if acc.value > 999999999 { acc } else { { value: acc.value * 10 + digit_i64(b), ok: acc.ok } } } else { { value: acc.value, ok: Bool.False } })
    { value: parsed.value, ok: parsed.ok and !List.is_empty(bytes) }
}

parse_i64 : Str -> { value : I64, ok : Bool }
parse_i64 = |text| {
    if Str.starts_with(text, "-") {
        parsed = parse_i64_digits(List.drop_first(Str.to_utf8(text), 1))
        { value: 0 - parsed.value, ok: parsed.ok }
    } else {
        parse_i64_digits(Str.to_utf8(text))
    }
}

# --- Views -----------------------------------------------------------------

item_line : Item -> Str
item_line = |it| {
    box = if it.done { "[x]" } else { "[ ]" }
    kinds = conflict_kinds(it)
    note = if List.is_empty(kinds) { "" } else { " conflict=${Str.join_with(kinds, "+")}" }
    "${box} ${it.text} [${it.uid}]${note}"
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    if exporting_calendar(model) or exporting_graph(model) {
        model.last_msg
    } else {
        checklist_layout(model, width, height)
    }
}

exporting_calendar : Model -> Bool
exporting_calendar = |model| Str.starts_with(model.last_msg, "BEGIN:VCALENDAR\r\n")

exporting_graph : Model -> Bool
exporting_graph = |model| Str.starts_with(model.last_msg, "id.checklist/v1:")

checklist_layout : Model, U64, U64 -> Str
checklist_layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    ops = current_ops(model)
    live = list_items(ops, model.list)
    shown = shown_items(model)
    header = Ui.row(List.map(["Done", "Item", "Added by"], Ui.header_cell))
    rows = List.map(shown, |it| {
        box = if it.done { "[x]" } else { "[ ]" }
        kinds = conflict_kinds(it)
        note = if List.is_empty(kinds) { "" } else { " (conflict: ${Str.join_with(kinds, ", ")})" }
        selected = if it.uid == model.selected_uid { " (selected)" } else { "" }
        Ui.row([Ui.data_cell(box), Ui.data_cell("${it.text}${selected}${note}"), Ui.data_cell(it.author)])
    })
    lists = List.map(list_names(ops), |n| {
        mark = if n == model.list { " (open)" } else { "" }
        Ui.item_text("${n}${mark} ${count_text(list_items(ops, n))}")
    })
    replicas = List.map(model.replicas, |r| {
        mark = if r.name == model.current { " (you)" } else { "" }
        Ui.item_text("${r.name}${mark} ops=${U64.to_str(List.len(r.ops))}")
    })
    filter = if model.show_done { "all" } else { "open" }
    selection = if model.selected_uid == "" { "Selected: none" } else { "Selected: ${model.selected_uid}" }
    add_form = Ui.form("add_task", [
        Ui.heading(2, "Add task"),
        Ui.field("text", "Task id", "id", ""),
        Ui.field("text", "New task", "text", ""),
        Ui.button("add_task", "Add task"),
    ])
    edit_form = if model.editing {
        selected_item = match find_create(current_ops(model), model.selected_uid) {
            Ok(found) => found
            Err(_) => blank_op
        }
        item = item_of(current_ops(model), selected_item)
        [Ui.form("edit_task", [
            Ui.heading(2, "Edit selected task"),
            Ui.field("text", "Edit task", "text", item.text),
            Ui.button("save_edit", "Save edit"),
        ])]
    } else {
        []
    }
    select_actions = List.map(shown, |it| Ui.action("select-${it.uid}", "select ${it.uid}", "Select ${it.text}"))
    editing_actions = if model.editing {
        [Ui.action("cancel_edit", "cancel_edit", "Cancel edit")]
    } else if model.selected_uid != "" {
        [Ui.action("begin_edit", "begin_edit", "Edit selected task")]
    } else {
        []
    }
    empty_note = if List.is_empty(shown) { [Ui.note(localized_empty_state(model))] } else { [] }
    page_content = List.concat([
        Ui.heading(1, localized_title(model)),
        Ui.note(button_row),
        Ui.note(hud_line(model)),
        Ui.alert("info", model.last_msg),
        Ui.note(selection),
        Ui.note(locale_note(model)),
        Ui.table_with_caps("${localized_count(model, List.len(live))} · ${model.list} ${count_text(live)} filter=${filter}", Ui.default_table_caps, List.prepend(rows, header)),
    ], List.concat(List.map(challenge_lines(model), Ui.note), List.concat(empty_note, List.concat([add_form], List.concat(edit_form, [
        Ui.panel("Lists", [Ui.list("unordered", lists)]),
        Ui.panel("Replicas", [Ui.list("unordered", replicas)]),
        Ui.status_bar_text(
            "checklist",
            "replica=${model.current} list=${model.list} locale=${model.locale} shown=${U64.to_str(List.len(shown))} selected=${model.selected_uid} vp=${U64.to_str(w)}x${U64.to_str(h)}",
        ),
    ])))))
    actions = List.concat([
        Ui.action("challenge", "challenge", "Challenge"),
        Ui.action("hint", "hint", "Hint"),
        Ui.action("next", "next", "Next"),
        Ui.action("help", "help", "Help"),
        Ui.action("syncall", "syncall", "Sync all replicas"),
        Ui.action("clear", "clear", "Clear done items"),
        Ui.action("conflicts", "conflicts", "Conflicts"),
        Ui.action("locale_en", "locale en", "English"),
        Ui.action("locale_ar", "locale ar", "Arabic overlay (example)"),
    ], List.concat(select_actions, editing_actions))
    root = Ui.document([
        Ui.page("Checklist", page_content),
    ])
    Ui.render_json(Ui.doc("Checklist", root, actions))
}

stdio_view : Model -> Str
stdio_view = |model| {
    if exporting_calendar(model) or exporting_graph(model) {
        model.last_msg
    } else {
        ops = current_ops(model)
        live = list_items(ops, model.list)
        shown = shown_items(model)
        header = "CHECKLIST replica=${model.current} list=${model.list} ${count_text(live)} ops=${U64.to_str(List.len(ops))}"
        lines = List.map(List.take_first(shown, 60), |it| "  ${item_line(it)}")
        arcade = List.concat([button_row, hud_line(model)], challenge_lines(model))
        Line.format_lines(List.append(List.concat([header], List.concat(arcade, lines)), model.last_msg))
    }
}

# --- Records, snapshot, restore --------------------------------------------

records : Model -> Str
records = |model| {
    ops = current_ops(model)
    # Every projection comes from one reconciled set. Hosts can search
    # and filter without parsing table labels or reading deleted text.
    items = all_items(ops)
    live = List.keep_if(items, |it| it.list == model.list)
    RocJson.encode_or(RocJson.Object([
        { key: "app_id", value: RocJson.String("checklist") },
        { key: "replica", value: RocJson.String(model.current) },
        { key: "list", value: RocJson.String(model.list) },
        { key: "lists", value: RocJson.String(describe_lists(items)) },
        { key: "list_names", value: RocJson.from_strings(names_of(items)) },
        { key: "writers", value: RocJson.Array(List.map(model.replicas, |r| RocJson.String(r.name))) },
        { key: "selected_uid", value: RocJson.String(model.selected_uid) },
        { key: "editing", value: RocJson.Bool(model.editing) },
        { key: "show_done", value: RocJson.Bool(model.show_done) },
        { key: "app_release", value: RocJson.String(app_release) },
        { key: "item_uris", value: RocJson.Array(List.map(live, |it| RocJson.String(item_uri(it.uid)))) },
        { key: "locale", value: RocJson.String(model.locale) },
        { key: "locale_source", value: RocJson.String(locale_source(model.locale)) },
        {
            key: "tasks",
            value: RocJson.Array(List.map(live, |it| RocJson.Object([
                { key: "id", value: RocJson.String(it.uid) },
                { key: "text", value: RocJson.String(it.text) },
                { key: "done", value: RocJson.Bool(it.done) },
                { key: "author", value: RocJson.String(it.author) },
                { key: "conflicts", value: RocJson.from_strings(conflict_kinds(it)) },
            ]))),
        },
        { key: "items", value: RocJson.Number(U64.to_str(List.len(live))) },
        { key: "done", value: RocJson.Number(U64.to_str(done_count(live))) },
        { key: "replicas", value: RocJson.Number(U64.to_str(List.len(model.replicas))) },
        { key: "ops", value: RocJson.Number(U64.to_str(List.len(ops))) },
        { key: "conflicts", value: RocJson.String(describe_conflicts(items)) },
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        { key: "last_msg", value: RocJson.String(model.last_msg) },
        { key: "graph_records", value: RocJson.String(graph_records_of(live)) },
    ]), "{}")
}

## Emit newline-delimited ID-graph triples (subject<TAB>predicate<TAB>json_object)
## under id.checklist/v1 for each reconciled live checklist item.
graph_records_of : List(Item) -> Str
graph_records_of = |items| {
    lines = List.fold(items, [], |acc, it| {
        subject = "id.checklist/v1:${encode_id_component(it.list)}:item:${encode_id_component(it.uid)}"
        done_j = if it.done { "true" } else { "false" }
        List.concat(acc, [
            triple_line(subject, "type", Line.json_quote("checklist_item")),
            triple_line(subject, "list", Line.json_quote(it.list)),
            triple_line(subject, "id", Line.json_quote(it.uid)),
            triple_line(subject, "text", Line.json_quote(it.text)),
            triple_line(subject, "done", done_j),
            triple_line(subject, "author", Line.json_quote(it.author)),
        ])
    })
    Str.join_with(lines, "\n")
}

triple_line : Str, Str, Str -> Str
triple_line = |subject, predicate, obj| "${subject}\t${predicate}\t${obj}"

encode_id_component : Str -> Str
encode_id_component = |text| {
    encoded = List.fold(Str.to_utf8(text), [], |out, b| {
        is_unreserved =
            (b >= 65 and b <= 90) or
            (b >= 97 and b <= 122) or
            (b >= 48 and b <= 57) or
            b == 45 or b == 95 or b == 46
        if is_unreserved {
            List.append(out, b)
        } else {
            List.concat(out, [37, hex_upper(b / 16), hex_upper(b % 16)])
        }
    })
    RocText.text_of(encoded)
}

hex_upper : U8 -> U8
hex_upper = |n| if n < 10 { 48 + n } else { 55 + n }

## An operation as one tab-separated line; the text is last because it may
## hold any text but a tab.
op_line : Op -> Str
op_line = |op| Str.join_with([
    op.writer,
    U64.to_str(op.seq),
    U64.to_str(op.lamport),
    op.uid,
    op.kind,
    op.list,
    U64.to_str(op.rank),
    U64.to_str(op.flag),
    Str.join_with(op.prev, ","),
    op.text,
], "\t")

parse_op_line : Str -> Try(Op, [Invalid])
parse_op_line = |line| {
    parts = List.map(split_bytes(Str.to_utf8(line), 9), RocText.text_of)
    part = |idx| List.get(parts, idx) ?? ""
    number = |idx| RocText.digits_u64_or(part(idx), 19, 0)
    prev_text = part(8)
    op = {
        writer: part(0),
        seq: number(1),
        lamport: number(2),
        uid: part(3),
        kind: part(4),
        list: part(5),
        rank: number(6),
        flag: number(7),
        prev: if prev_text == "" { [] } else { Str.split_on(prev_text, ",") },
        text: Str.join_with(List.drop_first(parts, 9), "\t"),
    }
    known = List.any(["create", "text", "done", "rank", "delete"], |k| k == op.kind)
    if List.len(parts) >= 10 and valid_name(op.writer) and valid_uid(op.uid) and op.seq >= 1 and op.lamport >= 1 and known {
        Ok(op)
    } else {
        Err(Invalid)
    }
}

# Ordinary UI messages keep their default JSON byte limits. A restored
# history over the local input budget stays intact and read-only.
snapshot_bytes : U64
snapshot_bytes = 1048576

snapshot : Model -> Str
snapshot = |model| {
    if model.oversized != "" { model.oversized } else { save_model(model) }
}

save_model : Model -> Str
save_model = |model| encode_snapshot(RocJson.Object(List.concat([
    { key: "v", value: RocJson.String("CHK1") },
    { key: "current", value: RocJson.String(model.current) },
    { key: "list", value: RocJson.String(model.list) },
    { key: "show_done", value: RocJson.Bool(model.show_done) },
    { key: "selected_uid", value: RocJson.String(model.selected_uid) },
    { key: "editing", value: RocJson.Bool(model.editing) },
    { key: "locale", value: RocJson.String(model.locale) },
    { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "replicas",
        value: RocJson.Array(List.map(model.replicas, |r| RocJson.Object([
            { key: "name", value: RocJson.String(r.name) },
            { key: "seq", value: RocJson.Number(U64.to_str(r.seq)) },
            { key: "ops", value: RocJson.Array(List.map(r.ops, |op| RocJson.String(op_line(op)))) },
        ]))),
    },
], if model.challenge_set == 0 {
    []
} else {
    [{
        key: "challenge",
        value: RocJson.Object([
            { key: "active", value: RocJson.Bool(model.challenge_active) },
            { key: "set", value: RocJson.Number(U64.to_str(model.challenge_set)) },
            { key: "round", value: RocJson.Number(U64.to_str(model.challenge_round)) },
            { key: "score", value: RocJson.String(I64.to_str(model.challenge_score)) },
            { key: "banked", value: RocJson.String(I64.to_str(model.challenge_banked)) },
            { key: "tries", value: RocJson.Number(U64.to_str(model.challenge_tries)) },
            { key: "streak", value: RocJson.Number(U64.to_str(model.challenge_streak)) },
            { key: "hint_used", value: RocJson.Bool(model.challenge_hint_used) },
        ]),
    }]
})))

restore : Str -> Model
restore = |raw| {
    if List.len(Str.to_utf8(raw)) > snapshot_bytes {
        { ..init(0), oversized: raw, last_msg: "ERROR: snapshot exceeds 1 MiB, original retained read-only" }
    } else {
        restore_model(raw)
    }
}

restore_model : Str -> Model
restore_model = |raw| match RocJson.decode_bounded(raw, snapshot_bytes) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "CHK1" {
            init(0)
        } else {
            base = init(0)
            replicas = List.keep_if(List.map(json_array_or(obj, "replicas"), restore_replica), |r| valid_name(r.name))
            current = RocJson.get_string_or(obj, "current", "")
            list = RocJson.get_string_or(obj, "list", "")
            selected_uid = RocJson.get_string_or(obj, "selected_uid", "")
            selected_exists = selected_uid == "" or List.any(all_items(current_ops({ ..base, replicas: replicas, current: current })), |it| it.uid == selected_uid)
            if List.is_empty(replicas) or !(List.any(replicas, |r| r.name == current)) or !selected_exists {
                base
            } else {
                challenge = restored_challenge(obj)
                {
                    oversized: "",
                    replicas: replicas,
                    current: current,
                    list: if valid_name(list) { list } else { default_list },
                    show_done: RocJson.get_bool_or(obj, "show_done", Bool.True),
                    selected_uid: selected_uid,
                    editing: RocJson.get_bool_or(obj, "editing", Bool.False) and selected_uid != "",
                    steps: RocJson.get_digits_u64_or(obj, "steps", 19, 0),
                    last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY checklist")),
                    locale: if known_locale(RocJson.get_string_or(obj, "locale", "")) { RocJson.get_string_or(obj, "locale", "") } else { base_locale },
                    challenge_active: challenge.active,
                    challenge_set: challenge.set,
                    challenge_round: challenge.round,
                    challenge_score: challenge.score,
                    challenge_banked: challenge.banked,
                    challenge_tries: challenge.tries,
                    challenge_streak: challenge.streak,
                    challenge_hint_used: challenge.hint_used,
                }
            }
        }
}

## Challenge state from a snapshot's "challenge" object. Legacy snapshots
## have no such object and restore to the inactive defaults; an invalid
## object also falls back to defaults rather than rejecting the lists.
restored_challenge : RocJson -> { active : Bool, set : U64, round : U64, score : I64, banked : I64, tries : U64, streak : U64, hint_used : Bool }
restored_challenge = |obj| {
    ch = json_field(obj, "challenge")
    set = RocJson.get_digits_u64_or(ch, "set", 19, 0)
    round = RocJson.get_digits_u64_or(ch, "round", 19, 0)
    score = parse_i64(RocJson.get_string_or(ch, "score", ""))
    banked = parse_i64(RocJson.get_string_or(ch, "banked", ""))
    tries = RocJson.get_digits_u64_or(ch, "tries", 19, 3)
    streak = RocJson.get_digits_u64_or(ch, "streak", 19, 0)
    active = RocJson.get_bool_or(ch, "active", Bool.False)
    valid = set >= 1 and round >= 1 and round <= 5 and tries <= 3 and streak <= 5 and score.ok and banked.ok and (!active or tries >= 1)
    if valid {
        { active, set, round, score: score.value, banked: banked.value, tries, streak, hint_used: RocJson.get_bool_or(ch, "hint_used", Bool.False) }
    } else {
        { active: Bool.False, set: 0, round: 0, score: 0, banked: 0, tries: 3, streak: 0, hint_used: Bool.False }
    }
}

restore_replica : RocJson -> Replica
restore_replica = |item| {
    name = RocJson.get_string_or(item, "name", "")
    lines = List.map(json_array_or(item, "ops"), |v| match RocJson.as_string(v) {
        Ok(s) => s
        Err(_) => ""
    })
    ops = OrderedLog.normalize(List.keep_oks(lines, parse_op_line), op_id, op_lt)
    with_log(name, RocJson.get_digits_u64_or(item, "seq", 19, 1), ops)
}

# --- Formatting and parsing helpers ----------------------------------------

valid_name : Str -> Bool
valid_name = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    len >= 1 and len <= 32 and List.all(bytes, |b| (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or b == 45 or b == 95)
}

## A uid is 1 to 64 printable ASCII bytes with no `#`, which op ids use.
valid_uid : Str -> Bool
valid_uid = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    len >= 1 and len <= 64 and List.all(bytes, |b| b > 32 and b < 127 and b != 35)
}

digits : List(U8), U64, U64 -> { ok : Bool, value : U64 }
digits = |bytes, start, count| {
    if count > 19 or start + count > List.len(bytes) {
        { ok: Bool.False, value: 0 }
    } else {
        List.fold(List.sublist(bytes, { start: start, len: count }), { ok: Bool.True, value: 0 }, |acc, b| {
            if acc.ok and b >= 48 and b <= 57 {
                { ok: Bool.True, value: acc.value * 10 + (b - 48).to_u64() }
            } else {
                { ok: Bool.False, value: 0 }
            }
        })
    }
}

## Up to 19 digits, so ranks near 2^40 survive a snapshot.

parse_export_stamp : Str -> Try(Icalendar.Stamp, [Invalid])
parse_export_stamp = |raw| {
    bytes = Str.to_utf8(raw)
    year = digits(bytes, 0, 4)
    month = digits(bytes, 4, 2)
    day = digits(bytes, 6, 2)
    hour = digits(bytes, 9, 2)
    minute = digits(bytes, 11, 2)
    second = digits(bytes, 13, 2)
    date = { year: year.value, month: month.value, day: day.value }
    shape_ok = List.len(bytes) == 16 and RocText.byte_at(bytes, 8) == 84 and RocText.byte_at(bytes, 15) == 90
    digits_ok = year.ok and month.ok and day.ok and hour.ok and minute.ok and second.ok
    if !shape_ok or !digits_ok or !Recurrence.is_valid_date(date) or hour.value > 23 or minute.value > 59 or second.value > 59 {
        Err(Invalid)
    } else {
        Ok({ date: date, hour: hour.value, minute: minute.value, second: second.value })
    }
}

## The calendar package requires a conservative RFC-compatible UID alphabet.
valid_vtodo_uid : Str -> Bool
valid_vtodo_uid = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    len >= 1 and len <= 128 and List.all(bytes, |b|
        (b >= 48 and b <= 57) or (b >= 65 and b <= 90) or (b >= 97 and b <= 122) or
        b == 43 or b == 45 or b == 46 or b == 64 or b == 95)
}

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

join_from : List(Str), U64 -> Str
join_from = |args, idx| Str.join_with(List.drop_first(args, idx), " ")

split_bytes : List(U8), U8 -> List(List(U8))
split_bytes = |bytes, sep| {
    parts = List.fold(bytes, { done: [], current: [] }, |acc, b| {
        if b == sep { { done: List.append(acc.done, acc.current), current: [] } } else { { ..acc, current: List.append(acc.current, b) } }
    })
    List.append(parts.done, parts.current)
}

str_lt : Str, Str -> Bool
str_lt = |a, b| bytes_lt(Str.to_utf8(a), Str.to_utf8(b), 0)

bytes_lt : List(U8), List(U8), U64 -> Bool
bytes_lt = |a, b, idx| {
    if idx >= List.len(b) {
        Bool.False
    } else if idx >= List.len(a) {
        Bool.True
    } else {
        x = RocText.byte_at(a, idx)
        y = RocText.byte_at(b, idx)
        if x < y { Bool.True } else if x > y { Bool.False } else { bytes_lt(a, b, idx + 1) }
    }
}

# A model has fixed shallow nesting and validated numeric fields. Refuse
# to return a replacement document if those invariants ever change.
encode_snapshot : RocJson -> Str
encode_snapshot = |val| match RocJson.encode_document(val) {
    Ok(s) => s
    Err(_) => crash "Unable to encode replica snapshot"
}

json_field : RocJson, Str -> RocJson
json_field = |obj, key| match RocJson.get(obj, key) {
    Ok(value) => value
    Err(_) => RocJson.Null
}

json_array_or : RocJson, Str -> List(RocJson)
json_array_or = |obj, key| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => items
        Err(_) => []
    }
    Err(_) => []
}

# --- Tests -----------------------------------------------------------------

run : Model, List(Str) -> Model
run = |model, lines| List.fold(lines, model, |acc, line| update(acc, 1, line))

replica_digest : Model, Str -> Str
replica_digest = |model, name| digest(find_replica(model, name).ops)

## Alice starts a grocery list and shares it with Bob.
shared : Model
shared = run(init(0), [
    "list groceries",
    "add m1 Milk",
    "add e1 Eggs",
    "add b1 Bread",
    "as bob",
    "list groceries",
    "sync alice bob",
])

## Bob ticks Milk while Alice, offline, rewords it and unticks it.
concurrent : Model
concurrent = run(shared, [
    "check m1",
    "as alice",
    "edit m1 Oat milk",
    "uncheck m1",
])

# Items keep the order they were added in, and ticking shows in the counts.
expect {
    m = run(shared, ["check e1", "lists"])
    m.last_msg == "LISTS groceries=1/3"
    and replica_digest(m, "bob") == "m1|groceries|Milk| |---\ne1|groceries|Eggs|x|---\nb1|groceries|Bread| |---"
}

# A concurrent tick and untick keep both heads; the later one in log order
# (Alice's untick) shows, and the conflict is reported on every replica once synced. The
# text edit only Alice made merges cleanly.
expect {
    m = run(concurrent, ["syncall", "conflicts"])
    m.last_msg == "CONFLICTS m1:done"
    and (List.first(Str.split_on(replica_digest(m, "alice"), "\n")) ?? "") == "m1|groceries|Oat milk| |-D-"
    and replica_digest(m, "bob") == replica_digest(m, "alice")
}

# A later tick by anyone who has seen both heads settles it.
expect {
    m = run(concurrent, ["syncall", "check m1", "conflicts"])
    m.last_msg == "CONFLICTS none"
    and m.steps == 14
}

# Merge order does not matter.
expect {
    a = run(concurrent, ["sync alice bob", "sync bob alice"])
    b = run(concurrent, ["sync bob alice", "sync alice bob"])
    c = run(concurrent, ["syncall"])
    replica_digest(a, "alice") == replica_digest(b, "bob")
    and replica_digest(b, "alice") == replica_digest(c, "bob")
    and replica_digest(a, "bob") == replica_digest(c, "alice")
    and run(a, ["sync bob alice"]).last_msg == "SYNCED bob -> alice new=0 ops=6"
}

# Concurrent rewording conflicts on the text register.
expect {
    m = run(shared, ["edit b1 Rye bread", "as alice", "edit b1 Sourdough", "syncall", "conflicts"])
    m.last_msg == "CONFLICTS b1:text"
    and Str.contains(replica_digest(m, "bob"), "b1|groceries|Rye bread| |T--")
}

# Items added offline by two writers land in the same order on both.
expect {
    m = run(shared, ["add j1 Jam", "as alice", "add a1 Apples", "syncall"])
    replica_digest(m, "alice") == replica_digest(m, "bob")
    and Str.ends_with(replica_digest(m, "alice"), "a1|groceries|Apples| |---\nj1|groceries|Jam| |---")
}

# Move to the top, to the bottom and after another item.
expect {
    top = run(shared, ["move b1 top"])
    after = run(shared, ["move m1 after e1"])
    bottom = run(shared, ["move m1 bottom"])
    top.last_msg == "MOVED b1 top superseded=1"
    and List.map(list_items(current_ops(top), "groceries"), |it| it.uid) == ["b1", "m1", "e1"]
    and List.map(list_items(current_ops(after), "groceries"), |it| it.uid) == ["e1", "m1", "b1"]
    and List.map(list_items(current_ops(bottom), "groceries"), |it| it.uid) == ["e1", "b1", "m1"]
}

# A delete wins over a concurrent edit of the same item.
expect {
    m = run(shared, ["edit e1 Free-range eggs", "as alice", "delete e1", "syncall"])
    replica_digest(m, "bob") == "m1|groceries|Milk| |---\nb1|groceries|Bread| |---"
    and update(m, 1, "check e1").last_msg == "ERROR: deleted_item e1"
}

# Clear deletes the done items of the current list only.
expect {
    m = run(shared, ["check m1", "check b1", "list todo", "add t1 Call the plumber", "check t1", "list groceries", "clear", "lists"])
    run(shared, ["check m1", "check b1", "clear"]).last_msg == "CLEARED 2 from groceries"
    and m.last_msg == "LISTS groceries=0/1,todo=1/1"
}

# The open filter hides done items without changing the list.
expect {
    m = run(shared, ["check m1", "filter open"])
    List.map(shown_items(m), |it| it.uid) == ["e1", "b1"]
    and List.len(list_items(current_ops(m), "groceries")) == 3
}

# Errors leave the lists as they were.
expect {
    update(shared, 1, "add m1 Again").last_msg == "ERROR: id_taken m1"
    and update(shared, 1, "check zz").last_msg == "ERROR: unknown_item zz"
    and update(shared, 1, "add x1").last_msg == "ERROR: missing_text"
    and update(shared, 1, "move m1 after m1").last_msg == "ERROR: move_after_self"
    and update(shared, 1, "move m1 after zz").last_msg == "ERROR: unknown_anchor zz"
    and update(shared, 1, "move m1 sideways").last_msg == "ERROR: invalid_position"
    and update(shared, 1, "list Big").last_msg == "ERROR: invalid_name"
    and update(shared, 1, "sync alice zed").last_msg == "ERROR: unknown_replica zed"
    and update(shared, 1, "filter some").last_msg == "ERROR: invalid_filter"
}

# Views: semantic JSON, records, and stdio without escapes.
expect {
    m = run(concurrent, ["syncall"])
    v = view(m)
    r = records(m)
    s = stdio_view(m)
    Str.contains(v, "\"kind\":\"semantic\"")
    and Str.contains(v, "Checklist: groceries")
    and Str.contains(r, "\"app_id\":\"checklist\"")
    and Str.contains(r, "\"ops\":6")
    and Str.contains(s, "CHECKLIST replica=alice list=groceries done=0/3 ops=6")
    and Str.contains(s, "[ ] Oat milk [m1] conflict=done")
    and !Line.has_escape(s)
    and wants(m) == "{}"
}

# Snapshot and restore round-trip every replica and the selected in-progress
# edit so a fresh process can resume its choice; malformed input starts fresh.
expect {
    m = run(concurrent, ["sync alice bob", "as carol"])
    selected = run(shared, ["select m1", "begin_edit"])
    s1 = snapshot(m)
    resume = restore(snapshot(selected))
    back = restore(s1)
    snapshot(back) == s1
    and records(back) == records(m)
    and replica_digest(back, "bob") == replica_digest(m, "bob")
    and resume.selected_uid == "m1"
    and resume.editing
    and Str.contains(view(resume), "Edit selected task")
    and snapshot(restore("not json")) == snapshot(init(0))
    and update(back, 1, "as bob").last_msg == "AS bob ops=6"
}

# Oracle: the operation log is unchanged by cancel and grows by exactly one
# text edit when the selected task's form is saved.
expect {
    added = update(init(0), 1, "{\"form_id\":\"add_task\",\"action_id\":\"add_task\",\"values\":{\"id\":\"one\",\"text\":\"Original task\"}}")
    editing = update(added, 1, "begin_edit")
    cancelled = update(editing, 1, "cancel_edit")
    reopened = update(cancelled, 1, "begin_edit")
    saved = update(reopened, 1, "{\"form_id\":\"edit_task\",\"action_id\":\"save_edit\",\"values\":{\"text\":\"Revised task\"}}")
    List.len(current_ops(cancelled)) == 1
    and digest(current_ops(cancelled)) == "one|todo|Original task| |---"
    and List.len(current_ops(saved)) == 2
    and digest(current_ops(saved)) == "one|todo|Revised task| |---"
    and saved.selected_uid == "one"
}

# VTODO export reads the selected reconciled list, ignores the display filter
# and tombstones, and uses the caller's persistent namespace and UTC stamp.
expect {
    m = run(init(0), [
        "list groceries",
        "add m1 Milk, cheese",
        "check m1",
        "add u1 Call Zoë",
        "add d1 Deleted item",
        "delete d1",
        "list errands",
        "add e1 Pick up parcel",
        "list groceries",
        "filter open",
        "export_vtodo household-01 20261211T090807Z",
    ])
    again = run(m, ["export_vtodo household-01 20261211T090807Z"])
    Str.contains(m.last_msg, "UID:household-01.groceries.m1")
    and Str.contains(m.last_msg, "DTSTAMP:20261211T090807Z")
    and Str.contains(m.last_msg, "SUMMARY:Milk\\, cheese")
    and Str.contains(m.last_msg, "SUMMARY:Call Zoë")
    and Str.contains(m.last_msg, "STATUS:COMPLETED")
    and !Str.contains(m.last_msg, "Deleted item")
    and !Str.contains(m.last_msg, "Pick up parcel")
    and !Str.contains(m.last_msg, "alice")
    and m.last_msg == again.last_msg
}

# An unresolved concurrent completion edit exports the reconciled visible
# value only; conflict heads and replica operation metadata stay private.
expect {
    base = run(init(0), ["add m1 Milk", "as bob", "sync alice bob", "as alice"])
    conflicted = run(base, ["as bob", "check m1", "as alice", "uncheck m1", "syncall", "export_vtodo household-01 20261211T090807Z"])
    shown = list_items(current_ops(conflicted), "todo")
    chosen = List.first(shown)
    exported_status = match chosen {
        Ok(item) => if item.done { "STATUS:COMPLETED" } else { "STATUS:NEEDS-ACTION" }
        Err(_) => "missing"
    }
    Str.contains(conflicted.last_msg, "UID:household-01.todo.m1")
    and Str.contains(conflicted.last_msg, exported_status)
    and !Str.contains(conflicted.last_msg, "conflict")
    and !Str.contains(conflicted.last_msg, "bob")
    and (match chosen {
        Ok(item) => item.done_conflict
        Err(_) => Bool.False
    })
}

# Dot-separated component boundaries must survive punctuation in a namespace or item.
expect task_uid("a.b", "c", "d") != task_uid("a", "b", "c.d")
expect task_uid("a", "b", "task:1") != task_uid("a", "b", "task+58+1")

# Oracle: filtering changes presentation only. The live projection excludes
# removed text and other lists, and deleting the selection keeps saves valid.
expect {
    before = run(init(0), ["list home", "add a Home", "list work", "add b Focus", "add c Break", "select b", "check b", "filter open"])
    after = run(before, ["clear"])
    before_delete = records(before)
    after_delete = records(after)
    Str.contains(before_delete, "\"text\":\"Focus\"")
    and Str.contains(before_delete, "\"done\":true")
    and !Str.contains(before_delete, "Home")
    and !Str.contains(after_delete, "Focus")
    and Str.contains(after_delete, "\"text\":\"Break\"")
    and after.selected_uid == ""
    and records(restore(snapshot(after))) == after_delete
}

expect {
    selected = run(shared, ["select m1", "begin_edit"])
    removed = run(selected, ["delete m1"])
    swapped = run(selected, ["as carol"])
    switched = run(selected, ["list work"])
    List.all([removed, swapped, switched], |m|
        m.selected_uid == "" and !m.editing and snapshot(restore(snapshot(m))) == snapshot(m)
    )
}

# Locale selection (slice 2 of #21857): the browser presenter renders the
# packaged catalog for the explicitly selected locale. The Arabic overlay
# supplies the title and pluralized count; its missing empty-state message
# falls back to readable English; the overlay publisher stays visible.
expect {
    arabic = run(init(0), ["locale ar"])
    v = view(arabic)
    Str.contains(v, "قائمة التحقق: todo")
    and Str.contains(v, "لا عناصر")
    and Str.contains(v, "No items yet")
    and Str.contains(v, "example:checklist-translations")
    and Str.contains(v, "checklist-ar-example-v1")
    and arabic.last_msg == "LOCALE ar app=checklist release=0.1.0 source=overlay overlay=checklist-ar-example-v1 publisher=example:checklist-translations"
    and Str.contains(records(arabic), "\"app_release\":\"0.1.0\"")
    and Str.contains(records(arabic), "\"locale\":\"ar\"")
    and Str.contains(records(arabic), "\"locale_source\":\"overlay\"")
}

# Plural categories follow the packaged catalogs: English one/other and
# Arabic zero/one/two/few/many/other, and an unsupported locale is an error
# that changes nothing.
expect {
    en = init(0)
    ar = update(en, 1, "locale ar")
    localized_count(en, 1) == "1 item"
    and localized_count(en, 5) == "5 items"
    and localized_count(ar, 0) == "لا عناصر"
    and localized_count(ar, 1) == "عنصر واحد"
    and localized_count(ar, 2) == "عنصران"
    and localized_count(ar, 7) == "7 عناصر"
    and localized_count(ar, 23) == "23 عنصرًا"
    and localized_count(ar, 250) == "250 عنصر"
    and update(en, 1, "locale fr").last_msg == "ERROR: unsupported_locale fr"
    and update(en, 1, "locale fr").locale == "en-US"
    and update(en, 1, "locale").last_msg == "LOCALE en-US app=checklist release=0.1.0 source=base"
}

# Oracle: locale is presenter state, never an operation. Adding, ticking and
# editing under the Arabic overlay produce exactly the English baseline's
# item and event identity, and the selection survives a snapshot round-trip.
expect {
    script = ["add m1 Milk", "add e1 Eggs", "check m1"]
    english = run(init(0), script)
    arabic = run(update(init(0), 1, "locale ar"), script)
    edited = run(arabic, ["select e1", "begin_edit"])
    saved = update(edited, 1, "{\"form_id\":\"edit_task\",\"action_id\":\"save_edit\",\"values\":{\"text\":\"Eggs, free range\"}}")
    edited_en = run(english, ["select e1", "begin_edit"])
    saved_en = update(edited_en, 1, "{\"form_id\":\"edit_task\",\"action_id\":\"save_edit\",\"values\":{\"text\":\"Eggs, free range\"}}")
    digest(current_ops(arabic)) == digest(current_ops(english))
    and digest(current_ops(saved)) == digest(current_ops(saved_en))
    and Str.contains(digest(current_ops(saved)), "e1|todo|Eggs, free range| |---")
    and Str.contains(digest(current_ops(saved)), "m1|todo|Milk|x|---")
    and records(restore(snapshot(arabic))) == records(arabic)
    and restore(snapshot(arabic)).locale == "ar"
    and help_text == "COMMANDS: as <writer> | list <name> | lists | add <id> <text> | edit <id> <text> | check <id> | uncheck <id> | move <id> top|bottom|after <id> | delete <id> | clear | filter all|open | export_vtodo <uid-namespace> <YYYYMMDDTHHMMSSZ> | graph [export] | sync <from> <to> | syncall | conflicts | quit"
}

# A freshly restored writer recovers its old edits from a peer, then
# appends under a fresh ID. Neither sync path may acknowledge a lost edit.
expect {
    saved = update(init(0), 1, "add first Task first")
    peer = { name: "bob", seq: 1.U64, ops: current_ops(saved) }
    stale = restore(snapshot(put_replica(init(0), peer)))
    List.all(["sync bob alice", "syncall"], |cmd| {
        caught_up = update(stale, 1, cmd)
        edited = update(caught_up, 1, "add second Task second")
        find_replica(caught_up, "alice").seq == 2
        and List.map(current_ops(edited), op_id) == ["alice#1", "alice#2"]
        and snapshot(restore(snapshot(edited))) == snapshot(edited)
    })
}

# ID Graph emission: records().graph_records stays scoped to the open list,
# graph export emits all live reconciled items across lists, and deleted items
# are excluded from both.
expect {
    empty_exp = update(init(0), 1, "graph export")
    m = run(init(0), [
        "list home",
        "{\"form_id\":\"add_task\",\"action_id\":\"add_task\",\"values\":{\"id\":\"h1\",\"text\":\"Paint \\\"wall\\\" \\\\ ceiling\"}}",
        "list groceries",
        "add m1 Milk",
        "check m1",
        "add d1 Drop me",
        "delete d1",
    ])
    m_sum = update(m, 1, "graph")
    m_exp = update(m, 1, "graph export")
    exported = stdio_view(m_exp)
    rec = records(m)
    empty_exp.last_msg == "GRAPH_EXPORT empty"
    and m_sum.last_msg == "GRAPH items=2 lists=2"
    and Str.contains(exported, "id.checklist/v1:home:item:h1\ttype\t\"checklist_item\"")
    and Str.contains(exported, "id.checklist/v1:home:item:h1\ttext\t\"Paint \\\"wall\\\" \\\\ ceiling\"")
    and Str.contains(exported, "id.checklist/v1:groceries:item:m1\tdone\ttrue")
    and Str.contains(exported, "id.checklist/v1:groceries:item:m1\tauthor\t\"alice\"")
    and !Str.contains(exported, "Drop me")
    and !Line.has_escape(exported)
    and layout(m_exp, 80, 24) == exported
    and Str.contains(rec, "\"graph_records\":\"id.checklist/v1:groceries:item:m1\\ttype\\t\\\"checklist_item\\\"")
    and !Str.contains(rec, "Paint")
    and !Str.contains(rec, "Drop me")
}

expect {
    # Subject percent-encoding isolates punctuation in item ids.
    g = graph_records_of([
        {
            uid: "a:b/c",
            list: "todo",
            author: "alice",
            text: "Check\tescaping",
            done: Bool.False,
            rank: 1,
            text_conflict: Bool.False,
            done_conflict: Bool.False,
            rank_conflict: Bool.False,
            deleted: Bool.False,
        },
    ])
    Str.contains(g, "id.checklist/v1:todo:item:a%3Ab%2Fc\ttype\t\"checklist_item\"")
    and Str.contains(g, "id.checklist/v1:todo:item:a%3Ab%2Fc\ttext\t\"Check\\tescaping\"")
    and !Line.has_escape(g)
}

# Challenge oracle: button row and goal/score/round/tries/streak HUD are in
# both views, and every set's answers worked out by hand from the scenario
# in its question text (set 1: 8-3, 7+2, 2+3, 15-6, 9-3-2; set 2: 24-9,
# 11+8, 30-12+5, 6+4+9, 23-4-5+6; set 3: 36-14, 13+11+0, 48-19+7-2,
# 23+8-3, 37-6-9+10-4).
expect {
    Str.contains(view(init(0)), "[Challenge] [Hint] [Next] [Help]")
    and Str.contains(view(init(0)), "Goal: 300")
    and Str.contains(view(init(0)), "Score: 0")
    and Str.contains(view(init(0)), "Round: 0/5")
    and Str.contains(view(init(0)), "Tries: 3")
    and Str.contains(view(init(0)), "Streak: 0")
    and Str.contains(stdio_view(init(0)), "[Challenge] [Hint] [Next] [Help]")
    and List.map([1, 2, 3, 4, 5], |r| challenge_answer(1, r)) == [5, 9, 5, 9, 4]
    and List.map([1, 2, 3, 4, 5], |r| challenge_answer(2, r)) == [15, 19, 23, 19, 20]
    and List.map([1, 2, 3, 4, 5], |r| challenge_answer(3, r)) == [22, 24, 34, 28, 28]
}

# Challenge oracle: set 1 played to a win, all first-try (one as a bare
# number), so scoring is 100+110+120+130+140 with the streak bonus = 600,
# WIN, grade S; the lists are untouched, and next banks the 600 and starts
# the harder set 2 (whose first answer is 15).
expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "5")
    c3 = update(c2, 1, "answer 9")
    c4 = update(c3, 1, "answer 5")
    c5 = update(c4, 1, "answer 9")
    c6 = update(c5, 1, "answer 4")
    n1 = update(c6, 1, "next")
    n2 = update(n1, 1, "answer 15")
    c1.challenge_active and c1.challenge_round == 1
    and c2.challenge_score == 100 and c3.challenge_score == 210
    and c4.challenge_score == 330 and c5.challenge_score == 460
    and c6.challenge_score == 600 and !c6.challenge_active
    and List.any(challenge_lines(c6), |l| Str.contains(l, "WIN"))
    and List.any(challenge_lines(c6), |l| Str.contains(l, "Grade: S"))
    and digest(current_ops(c6)) == ""
    and restore(snapshot(c6)) == c6
    and n1.challenge_active and n1.challenge_set == 2 and n1.challenge_round == 1
    and n1.challenge_score == 0 and n1.challenge_banked == 600
    and n2.challenge_score == 100 and n2.challenge_round == 2
}

# Challenge oracle: second-try scores 60, third-try scores 30 plus the
# 10-point streak bonus, the last try raises DANGER, and hint costs 25
# once per round (even from zero), gives a range and a first step rather
# than the answer, and uses no try.
expect {
    s1 = update(init(0), 1, "challenge")
    s2 = update(s1, 1, "hint")
    c1 = update(init(0), 1, "challenge")
    w1 = update(c1, 1, "answer 999")
    a1 = update(w1, 1, "answer 5")
    h1 = update(a1, 1, "hint")
    h2 = update(h1, 1, "hint")
    w2 = update(h2, 1, "answer 999")
    w3 = update(w2, 1, "answer 999")
    a2 = update(w3, 1, "answer 9")
    s2.challenge_score == -25 and s2.challenge_hint_used
    and w1.challenge_tries == 2 and a1.challenge_score == 60 and a1.challenge_streak == 1
    and h1.challenge_score == 35 and h1.challenge_tries == 3
    and Str.contains(h1.last_msg, "between 4 and 14")
    and h2.challenge_score == 35
    and w3.challenge_tries == 1
    and List.any(challenge_lines(w3), |l| Str.contains(l, "DANGER"))
    and Str.contains(w3.last_msg, "DANGER")
    and a2.challenge_score == 75 and a2.challenge_round == 3
}

# Challenge oracle: losing every round (3 wrong answers each) ends below
# the goal after round 5 with the LOSE banner and grade D; next still
# banks the score and starts set 2, and next during a set is refused.
expect {
    c1 = update(init(0), 1, "challenge")
    early = update(c1, 1, "next")
    w = run(c1, ["answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999"])
    n1 = update(w, 1, "next")
    early.challenge_active and early.challenge_round == 1
    and !w.challenge_active and w.challenge_round == 5 and w.challenge_score == 0
    and List.any(challenge_lines(w), |l| Str.contains(l, "LOSE"))
    and List.any(challenge_lines(w), |l| Str.contains(l, "Grade: D"))
    and Str.contains(w.last_msg, "LOSE")
    and n1.challenge_active and n1.challenge_set == 2 and n1.challenge_banked == 0
}

# Challenge oracle: a mid-challenge snapshot carries the challenge object
# and round-trips exactly alongside the lists; with no challenge started
# the snapshot has no challenge field (byte-identical to the legacy form)
# and a legacy snapshot restores inactive.
expect {
    m = run(init(0), ["add m1 Milk", "check m1", "challenge", "answer 5", "hint", "answer 999"])
    legacy = snapshot(run(init(0), ["add m1 Milk"]))
    Str.contains(snapshot(m), "\"challenge\"")
    and restore(snapshot(m)) == m
    and snapshot(restore(snapshot(m))) == snapshot(m)
    and !Str.contains(legacy, "challenge")
    and !Str.contains(snapshot(init(0)), "challenge")
    and restore(legacy).challenge_set == 0
    and !restore(legacy).challenge_active
    and digest(current_ops(restore(legacy))) == "m1|todo|Milk| |---"
    and update(init(0), 1, "5").last_msg == "ERROR: unknown_command 5"
    and update(init(0), 1, "answer 5").last_msg == "No challenge round is active. Type challenge to start."
}

# --- Shared ProductivityApi & Primitives integration ------------------------

item_uri : Str -> Str
item_uri = |id| ProductivityApi.ref_uri(ProductivityApi.Domain.Checklist, id)

expect {
    u = item_uri("task-1")
    m1 = update(init(0), 1, "add Buy milk")
    u == "id.checklist/v1:item:task-1"
        and Primitives.canonical_app_id("checklist") == "checklist"
        and Str.contains(records(m1), "\"item_uris\":[\"id.checklist/v1:item:")
        and (match ProductivityApi.parse_item_ref(u) { Ok(r) => r.id == "task-1", Err(_) => Bool.False })
}
