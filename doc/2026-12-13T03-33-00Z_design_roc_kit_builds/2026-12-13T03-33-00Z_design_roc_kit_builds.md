# Roc kit builds across hosts

An editor or live project can expose the same core through three local hosts.
A developer rebuilding a project needs to know that the last successful set
remains usable if the final compiler invocation fails.

The all-target build checks every adapter and output first, tests the core
once, and stages the HTML, terminal executable and world Wasm on the output
filesystem. Room packaging remains explicit since it also needs hosted assets.
The existing single-target command keeps its filename and default target.

## Concurrent writers

Serialize the short publication step among kit builds with an advisory lock
on the output directory on POSIX. Keep compilation outside the lock. Retain
the previous files as temporary hard links through publication so ordinary
errors can roll back completed replacements. Publishing an entire directory
would risk discarding files that belong to another tool.

The lock coordinates participating writers. It does not guarantee a snapshot
for readers spanning several opens or crash recovery after a process kill.

## Verified when

The CLI tests inject compiler failures, stage a late output collision and
exercise concurrent writers. The generated editor's embedded Wasm and world
module must agree after edits and restores. Its native binary must produce
the expected terminal transcript. A generated live project must also build
all three files without packaging a multiplayer room.
