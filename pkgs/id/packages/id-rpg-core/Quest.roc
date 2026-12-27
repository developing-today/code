## Quest/storyline DAG with prerequisites, multi-objective tracking, branching state machine, and rewards.
Quest := {}.{
    Status : [Locked, Available, Active, Completed, Failed]

    ObjectiveKind : [Collect(Str), Defeat(Str), Reach(Str), Talk(Str), Craft(Str)]

    Objective : {
        id : Str,
        kind : ObjectiveKind,
        required : U64,
        progress : U64,
        optional : Bool,
    }

    ItemReward : {
        item_id : Str,
        quantity : U64,
    }

    ReputationReward : {
        npc_id : Str,
        delta : I64,
    }

    Reward : {
        xp : U64,
        gold : U64,
        items : List(ItemReward),
        reputation : List(ReputationReward),
        unlock_flags : List(Str),
    }

    QuestDef : {
        id : Str,
        title : Str,
        storyline : Str,
        prerequisites : List(Str),
        fails_if_completed : List(Str),
        objectives : List(Objective),
        reward : Reward,
        next_quests : List(Str),
    }

    QuestEntry : {
        def : QuestDef,
        status : Status,
        objectives : List(Objective),
    }

    Journal : {
        entries : List(QuestEntry),
        total_xp : U64,
        total_gold : U64,
        flags : List(Str),
    }

    Event : [Collected(Str, U64), Defeated(Str, U64), Reached(Str), Talked(Str), Crafted(Str, U64)]

    empty_reward : Reward
    empty_reward = { xp: 0, gold: 0, items: [], reputation: [], unlock_flags: [] }

    ## Build a validated quest journal DAG.
    ## Rejects duplicate IDs, missing prerequisite references, and cyclic dependency graphs.
    new_journal : List(QuestDef) -> Try(Journal, [DuplicateQuestId, MissingPrerequisite, CyclicDependency])
    new_journal = |defs| {
        if has_duplicate_ids(defs) {
            Err(DuplicateQuestId)
        } else if !all_prereqs_exist(defs) {
            Err(MissingPrerequisite)
        } else if has_cycle(defs) {
            Err(CyclicDependency)
        } else {
            entries = List.map(defs, |def| {
                initial_status = if List.len(def.prerequisites) == 0 { Available } else { Locked }
                clamped_objs = List.map(def.objectives, |obj| {
                    { ..obj, progress: min_u64(obj.progress, obj.required) }
                })
                { def, status: initial_status, objectives: clamped_objs }
            })
            Ok({ entries, total_xp: 0, total_gold: 0, flags: [] })
        }
    }

    get_quest : Journal, Str -> Try(QuestEntry, [QuestNotFound])
    get_quest = |journal, quest_id| {
        find_entry(journal.entries, quest_id)
    }

    get_status : Journal, Str -> Try(Status, [QuestNotFound])
    get_status = |journal, quest_id| {
        match find_entry(journal.entries, quest_id) {
            Err(e) => Err(e)
            Ok(entry) => Ok(entry.status)
        }
    }

    list_by_status : Journal, Status -> List(QuestEntry)
    list_by_status = |journal, status| List.fold(journal.entries, [], |acc, entry| {
        if entry.status == status { List.append(acc, entry) } else { acc }
    })

    ## Transition an Available quest to Active.
    accept : Journal, Str -> Try(Journal, [QuestNotFound, InvalidTransition])
    accept = |journal, quest_id| {
        match find_entry_index(journal.entries, quest_id) {
            Err(_) => Err(QuestNotFound)
            Ok(idx) => match List.get(journal.entries, idx) {
                Err(_) => Err(QuestNotFound)
                Ok(entry) => match entry.status {
                    Available => {
                        updated = set_entry_at(journal.entries, idx, { ..entry, status: Active })
                        Ok({ ..journal, entries: updated })
                    }
                    _ => Err(InvalidTransition)
                }
            }
        }
    }

    ## Apply a world event to all matching objectives on currently Active quests.
    record_event : Journal, Event -> Journal
    record_event = |journal, event| {
        next_entries = List.map(journal.entries, |entry| {
            match entry.status {
                Active => {
                    next_objs = List.map(entry.objectives, |obj| advance_obj_for_event(obj, event))
                    { ..entry, objectives: next_objs }
                }
                _ => entry
            }
        })
        { ..journal, entries: next_entries }
    }

    ## Directly advance a specific objective on an Active quest (clamped to required).
    record_objective : Journal, Str, Str, U64 -> Try(Journal, [QuestNotFound, QuestNotActive, ObjectiveNotFound])
    record_objective = |journal, quest_id, objective_id, amount| {
        match find_entry_index(journal.entries, quest_id) {
            Err(_) => Err(QuestNotFound)
            Ok(idx) => match List.get(journal.entries, idx) {
                Err(_) => Err(QuestNotFound)
                Ok(entry) => match entry.status {
                    Active => {
                        match find_obj_index(entry.objectives, objective_id) {
                            Err(_) => Err(ObjectiveNotFound)
                            Ok(oidx) => match List.get(entry.objectives, oidx) {
                                Err(_) => Err(ObjectiveNotFound)
                                Ok(obj) => {
                                    next_progress = min_u64(sat_add(obj.progress, amount), obj.required)
                                    next_objs = set_obj_at(entry.objectives, oidx, { ..obj, progress: next_progress })
                                    next_entries = set_entry_at(journal.entries, idx, { ..entry, objectives: next_objs })
                                    Ok({ ..journal, entries: next_entries })
                                }
                            }
                        }
                    }
                    _ => Err(QuestNotActive)
                }
            }
        }
    }

    all_required_done : QuestEntry -> Bool
    all_required_done = |entry| List.all(entry.objectives, |obj| {
        obj.optional or obj.progress >= obj.required
    })

    objective_progress : Journal, Str, Str -> Try({ progress : U64, required : U64, done : Bool }, [QuestNotFound, ObjectiveNotFound])
    objective_progress = |journal, quest_id, objective_id| {
        match find_entry(journal.entries, quest_id) {
            Err(_) => Err(QuestNotFound)
            Ok(entry) => {
                found = List.fold_until(entry.objectives, None, |_, obj| {
                    if obj.id == objective_id {
                        Break(Some({ progress: obj.progress, required: obj.required, done: obj.progress >= obj.required }))
                    } else {
                        Continue(None)
                    }
                })
                match found {
                    Some(info) => Ok(info)
                    None => Err(ObjectiveNotFound)
                }
            }
        }
    }

    ## Complete an Active quest once all required objectives are met.
    ## Accumulates XP/gold/flags, fails mutually exclusive branches, and unlocks eligible dependents.
    complete : Journal, Str -> Try({ journal : Journal, reward : Reward }, [QuestNotFound, InvalidTransition, ObjectivesIncomplete])
    complete = |journal, quest_id| {
        match find_entry_index(journal.entries, quest_id) {
            Err(_) => Err(QuestNotFound)
            Ok(idx) => match List.get(journal.entries, idx) {
                Err(_) => Err(QuestNotFound)
                Ok(entry) => match entry.status {
                    Active => {
                        if !all_required_done(entry) {
                            Err(ObjectivesIncomplete)
                        } else {
                            reward = entry.def.reward
                            updated_entries = set_entry_at(journal.entries, idx, { ..entry, status: Completed })
                            merged_flags = merge_unique_strs(journal.flags, reward.unlock_flags)
                            with_reward = {
                                entries: updated_entries,
                                total_xp: sat_add(journal.total_xp, reward.xp),
                                total_gold: sat_add(journal.total_gold, reward.gold),
                                flags: merged_flags,
                            }
                            Ok({ journal: refresh_availability(with_reward), reward })
                        }
                    }
                    _ => Err(InvalidTransition)
                }
            }
        }
    }

    ## Transition a non-terminal quest (Locked, Available, or Active) to Failed.
    fail : Journal, Str -> Try(Journal, [QuestNotFound, InvalidTransition])
    fail = |journal, quest_id| {
        match find_entry_index(journal.entries, quest_id) {
            Err(_) => Err(QuestNotFound)
            Ok(idx) => match List.get(journal.entries, idx) {
                Err(_) => Err(QuestNotFound)
                Ok(entry) => match entry.status {
                    Completed => Err(InvalidTransition)
                    Failed => Err(InvalidTransition)
                    _ => {
                        updated = set_entry_at(journal.entries, idx, { ..entry, status: Failed })
                        Ok({ ..journal, entries: updated })
                    }
                }
            }
        }
    }

    ## Re-evaluate Locked/Available/Active quests against Completed prerequisites and exclusivity rules.
    refresh_availability : Journal -> Journal
    refresh_availability = |journal| {
        next_entries = List.map(journal.entries, |entry| {
            match entry.status {
                Completed => entry
                Failed => entry
                _ => {
                    blocked_by_branch = List.any(entry.def.fails_if_completed, |other_id| {
                        is_completed(journal.entries, other_id)
                    })
                    if blocked_by_branch {
                        { ..entry, status: Failed }
                    } else {
                        match entry.status {
                            Locked => {
                                prereqs_met = List.all(entry.def.prerequisites, |prereq_id| {
                                    is_completed(journal.entries, prereq_id)
                                })
                                if prereqs_met { { ..entry, status: Available } } else { entry }
                            }
                            _ => entry
                        }
                    }
                }
            }
        })
        { ..journal, entries: next_entries }
    }
}

max_u64 : U64
max_u64 = 18446744073709551615

min_u64 : U64, U64 -> U64
min_u64 = |a, b| if a < b { a } else { b }

sat_add : U64, U64 -> U64
sat_add = |a, b| if max_u64 - a < b { max_u64 } else { a + b }

contains_str : List(Str), Str -> Bool
contains_str = |items, target| List.any(items, |item| item == target)

merge_unique_strs : List(Str), List(Str) -> List(Str)
merge_unique_strs = |base, extra| List.fold(extra, base, |acc, s| {
    if contains_str(acc, s) { acc } else { List.append(acc, s) }
})

has_duplicate_ids : List(Quest.QuestDef) -> Bool
has_duplicate_ids = |defs| {
    res = List.fold_until(defs, { seen: [], dup: Bool.False }, |acc, def| {
        if contains_str(acc.seen, def.id) {
            Break({ seen: acc.seen, dup: Bool.True })
        } else {
            Continue({ seen: List.append(acc.seen, def.id), dup: Bool.False })
        }
    })
    res.dup
}

all_prereqs_exist : List(Quest.QuestDef) -> Bool
all_prereqs_exist = |defs| {
    ids = List.map(defs, |d| d.id)
    List.all(defs, |def| List.all(def.prerequisites, |p| contains_str(ids, p)))
}

## Iterative Kahn topological peel: a finite graph is acyclic iff every node is eventually peeled.
has_cycle : List(Quest.QuestDef) -> Bool
has_cycle = |defs| peel_ready(defs, [], List.len(defs) + 1)

peel_ready : List(Quest.QuestDef), List(Str), U64 -> Bool
peel_ready = |defs, resolved, fuel| {
    if List.len(resolved) == List.len(defs) {
        Bool.False
    } else if fuel == 0 {
        Bool.True
    } else {
        newly_resolved = List.fold(defs, resolved, |acc, def| {
            if contains_str(acc, def.id) {
                acc
            } else if List.all(def.prerequisites, |p| contains_str(acc, p)) {
                List.append(acc, def.id)
            } else {
                acc
            }
        })
        if List.len(newly_resolved) == List.len(resolved) {
            Bool.True
        } else {
            peel_ready(defs, newly_resolved, fuel - 1)
        }
    }
}

is_completed : List(Quest.QuestEntry), Str -> Bool
is_completed = |entries, quest_id| {
    match find_entry(entries, quest_id) {
        Ok(entry) => entry.status == Completed
        Err(_) => Bool.False
    }
}

advance_obj_for_event : Quest.Objective, Quest.Event -> Quest.Objective
advance_obj_for_event = |obj, event| {
    delta = match (obj.kind, event) {
        (Collect(t), Collected(e, n)) => if t == e { n } else { 0 }
        (Defeat(t), Defeated(e, n)) => if t == e { n } else { 0 }
        (Reach(t), Reached(e)) => if t == e { 1 } else { 0 }
        (Talk(t), Talked(e)) => if t == e { 1 } else { 0 }
        (Craft(t), Crafted(e, n)) => if t == e { n } else { 0 }
        _ => 0
    }
    if delta == 0 {
        obj
    } else {
        { ..obj, progress: min_u64(sat_add(obj.progress, delta), obj.required) }
    }
}

find_entry : List(Quest.QuestEntry), Str -> Try(Quest.QuestEntry, [QuestNotFound])
find_entry = |entries, target_id| {
    found = List.fold_until(entries, None, |_, entry| {
        if entry.def.id == target_id { Break(Some(entry)) } else { Continue(None) }
    })
    match found {
        Some(entry) => Ok(entry)
        None => Err(QuestNotFound)
    }
}

find_entry_index : List(Quest.QuestEntry), Str -> Try(U64, [NotFound])
find_entry_index = |entries, target_id| {
    res = List.fold_until(entries, { idx: 0.U64, found: Bool.False }, |acc, entry| {
        if entry.def.id == target_id {
            Break({ idx: acc.idx, found: Bool.True })
        } else {
            Continue({ idx: acc.idx + 1, found: Bool.False })
        }
    })
    if res.found { Ok(res.idx) } else { Err(NotFound) }
}

find_obj_index : List(Quest.Objective), Str -> Try(U64, [NotFound])
find_obj_index = |objs, target_id| {
    res = List.fold_until(objs, { idx: 0.U64, found: Bool.False }, |acc, obj| {
        if obj.id == target_id {
            Break({ idx: acc.idx, found: Bool.True })
        } else {
            Continue({ idx: acc.idx + 1, found: Bool.False })
        }
    })
    if res.found { Ok(res.idx) } else { Err(NotFound) }
}

set_entry_at : List(Quest.QuestEntry), U64, Quest.QuestEntry -> List(Quest.QuestEntry)
set_entry_at = |entries, target, replacement| {
    List.fold(entries, { idx: 0.U64, out: [] }, |acc, entry| {
        chosen = if acc.idx == target { replacement } else { entry }
        { idx: acc.idx + 1, out: List.append(acc.out, chosen) }
    }).out
}

set_obj_at : List(Quest.Objective), U64, Quest.Objective -> List(Quest.Objective)
set_obj_at = |objs, target, replacement| {
    List.fold(objs, { idx: 0.U64, out: [] }, |acc, obj| {
        chosen = if acc.idx == target { replacement } else { obj }
        { idx: acc.idx + 1, out: List.append(acc.out, chosen) }
    }).out
}
