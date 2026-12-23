## Reconcile offline text edits against a saved base and surface divergent drafts.
Reconcile := {}.{
    Conflict := { base : Str, local : Str, remote : Str }.{
        is_eq : Conflict, Conflict -> Bool
        is_eq = |a, b| a.base == b.base and a.local == b.local and a.remote == b.remote
    }

    ## Merge one field at a time. An empty string is ordinary content.
    field : Str, Str, Str -> Try(Str, Conflict)
    field = |base, local, remote| {
        if local == remote or remote == base { Ok(local) }
        else if local == base { Ok(remote) }
        else { Err({ base, local, remote }) }
    }

    ## Recheck the remote version when applying a user's explicit resolution.
    resolve : Conflict, Str, Str -> Try(Str, Conflict)
    resolve = |conflict, chosen, latest| field(conflict.remote, chosen, latest)

    ## Whether local and remote edits diverge relative to base.
    has_conflict : Str, Str, Str -> Bool
    has_conflict = |base, local, remote| match field(base, local, remote) {
        Ok(_) => Bool.False
        Err(_) => Bool.True
    }

    ## Resolve a conflict by keeping the local draft, rechecking against `latest`.
    resolve_local : Conflict, Str -> Try(Str, Conflict)
    resolve_local = |conflict, latest| resolve(conflict, conflict.local, latest)

    ## Resolve a conflict by accepting the remote draft, rechecking against `latest`.
    resolve_remote : Conflict, Str -> Try(Str, Conflict)
    resolve_remote = |conflict, latest| resolve(conflict, conflict.remote, latest)

    ## Reconcile a batch of named fields in input order, partitioning clean
    ## merges from divergent conflicts.
    fields : List({ key : Str, base : Str, local : Str, remote : Str }) -> {
        merged : List({ key : Str, value : Str }),
        conflicts : List({ key : Str, conflict : Conflict }),
    }
    fields = |entries| List.fold(entries, { merged: [], conflicts: [] }, |acc, entry|
        match field(entry.base, entry.local, entry.remote) {
            Ok(value) => { ..acc, merged: List.append(acc.merged, { key: entry.key, value }) }
            Err(conflict) => { ..acc, conflicts: List.append(acc.conflicts, { key: entry.key, conflict }) }
        })
}

expect !Reconcile.has_conflict("v1", "v2", "v1")
expect !Reconcile.has_conflict("v1", "v1", "v2")
expect !Reconcile.has_conflict("v1", "v2", "v2")
expect Reconcile.has_conflict("v1", "local", "remote")

expect match Reconcile.field("v1", "mine", "theirs") {
    Ok(_) => Bool.False
    Err(conflict) =>
        Reconcile.resolve_local(conflict, "theirs") == Ok("mine")
            and Reconcile.resolve_remote(conflict, "theirs") == Ok("theirs")
            and Reconcile.resolve_local(conflict, "newer")
                == Err({ base: "theirs", local: "mine", remote: "newer" })
}

expect {
    batch = Reconcile.fields([
        { key: "title", base: "Old", local: "New", remote: "Old" },
        { key: "body", base: "A", local: "B", remote: "C" },
        { key: "tag", base: "x", local: "x", remote: "y" },
    ])
    batch.merged == [{ key: "title", value: "New" }, { key: "tag", value: "y" }]
        and batch.conflicts == [{ key: "body", conflict: { base: "A", local: "B", remote: "C" } }]
}
