## Pure deterministic conflict-resolution policy engine for distributed sync across CLI, desktop, web, Android, and cloud hosts.
## Resolves competing local and remote write candidates without nondeterministic ties using explicit node-rank tiebreakers.
ConflictPolicy := {}.{
    Candidate := {
        revision : U64,
        updated_at_ms : U64,
        node_rank : U64,
    }.{}

    ## Resolve a conflict between `local` and `remote` according to `policy`.
    ## Returns `KeepLocal`, `TakeRemote`, or `Tie` (only if both candidates are completely identical under a comparison policy).
    resolve : [PreferLocal, PreferRemote, LastWriteWins, HighestRevision], Candidate, Candidate -> [KeepLocal, TakeRemote, Tie]
    resolve = |policy, local, remote| {
        match policy {
            PreferLocal => KeepLocal
            PreferRemote => TakeRemote
            LastWriteWins => {
                if local.updated_at_ms > remote.updated_at_ms {
                    KeepLocal
                } else if remote.updated_at_ms > local.updated_at_ms {
                    TakeRemote
                } else {
                    break_tie(local, remote)
                }
            }
            HighestRevision => {
                if local.revision > remote.revision {
                    KeepLocal
                } else if remote.revision > local.revision {
                    TakeRemote
                } else {
                    break_tie(local, remote)
                }
            }
        }
    }

    ## Deterministic secondary comparator: revision -> updated_at_ms -> node_rank.
    break_tie : Candidate, Candidate -> [KeepLocal, TakeRemote, Tie]
    break_tie = |local, remote| {
        if local.revision > remote.revision {
            KeepLocal
        } else if remote.revision > local.revision {
            TakeRemote
        } else if local.updated_at_ms > remote.updated_at_ms {
            KeepLocal
        } else if remote.updated_at_ms > local.updated_at_ms {
            TakeRemote
        } else if local.node_rank > remote.node_rank {
            KeepLocal
        } else if remote.node_rank > local.node_rank {
            TakeRemote
        } else {
            Tie
        }
    }

    ## Select the winning candidate record directly (defaults to `local` on an exact `Tie`).
    winner : [PreferLocal, PreferRemote, LastWriteWins, HighestRevision], Candidate, Candidate -> Candidate
    winner = |policy, local, remote| {
        match resolve(policy, local, remote) {
            TakeRemote => remote
            KeepLocal => local
            Tie => local
        }
    }

    ## True when both candidates are indistinguishable across revision, timestamp, and node rank.
    is_exact_tie : Candidate, Candidate -> Bool
    is_exact_tie = |local, remote| {
        local.revision == remote.revision
        && local.updated_at_ms == remote.updated_at_ms
        && local.node_rank == remote.node_rank
    }

    ## Canonical machine-readable policy identifier for logs, manifests, and diagnostics.
    policy_name : [PreferLocal, PreferRemote, LastWriteWins, HighestRevision] -> Str
    policy_name = |policy| {
        match policy {
            PreferLocal => "prefer-local"
            PreferRemote => "prefer-remote"
            LastWriteWins => "last-write-wins"
            HighestRevision => "highest-revision"
        }
    }
}

expect ConflictPolicy.resolve(PreferLocal, { revision: 1, updated_at_ms: 100, node_rank: 1 }, { revision: 9, updated_at_ms: 900, node_rank: 9 }) == KeepLocal
expect ConflictPolicy.resolve(PreferRemote, { revision: 9, updated_at_ms: 900, node_rank: 9 }, { revision: 1, updated_at_ms: 100, node_rank: 1 }) == TakeRemote
expect ConflictPolicy.resolve(LastWriteWins, { revision: 2, updated_at_ms: 500, node_rank: 1 }, { revision: 5, updated_at_ms: 400, node_rank: 9 }) == KeepLocal
expect ConflictPolicy.resolve(LastWriteWins, { revision: 2, updated_at_ms: 500, node_rank: 1 }, { revision: 5, updated_at_ms: 500, node_rank: 1 }) == TakeRemote
expect ConflictPolicy.resolve(LastWriteWins, { revision: 5, updated_at_ms: 500, node_rank: 3 }, { revision: 5, updated_at_ms: 500, node_rank: 7 }) == TakeRemote
expect ConflictPolicy.resolve(HighestRevision, { revision: 8, updated_at_ms: 100, node_rank: 1 }, { revision: 4, updated_at_ms: 999, node_rank: 9 }) == KeepLocal
expect ConflictPolicy.resolve(HighestRevision, { revision: 4, updated_at_ms: 200, node_rank: 1 }, { revision: 4, updated_at_ms: 300, node_rank: 1 }) == TakeRemote
expect ConflictPolicy.resolve(HighestRevision, { revision: 4, updated_at_ms: 300, node_rank: 5 }, { revision: 4, updated_at_ms: 300, node_rank: 5 }) == Tie
expect ConflictPolicy.winner(LastWriteWins, { revision: 1, updated_at_ms: 100, node_rank: 1 }, { revision: 2, updated_at_ms: 200, node_rank: 2 }) == { revision: 2, updated_at_ms: 200, node_rank: 2 }
expect ConflictPolicy.is_exact_tie({ revision: 3, updated_at_ms: 400, node_rank: 2 }, { revision: 3, updated_at_ms: 400, node_rank: 2 }) == Bool.true
expect ConflictPolicy.is_exact_tie({ revision: 3, updated_at_ms: 400, node_rank: 2 }, { revision: 3, updated_at_ms: 400, node_rank: 3 }) == Bool.false
expect ConflictPolicy.policy_name(LastWriteWins) == "last-write-wins"
expect ConflictPolicy.policy_name(HighestRevision) == "highest-revision"
