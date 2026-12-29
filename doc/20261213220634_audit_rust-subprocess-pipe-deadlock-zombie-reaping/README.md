# Rust Subprocess Pipe-Deadlock and Zombie-Reaping Audit for Child Processes

Audit record for every `std::process::Command` / `Child` use in
developing-today/code: two failure modes recur wherever Rust spawns
subprocesses. A parent that reads a child's stdout to EOF before
touching stderr deadlocks the moment the child fills the stderr pipe
buffer (64 KiB on Linux) and blocks writing while the parent blocks
reading — neither side ever proceeds. A child that is spawned and
never waited on stays a zombie after it exits, accumulating against
the process table until the parent itself dies. Both are silent in
testing (small outputs, short runs) and fatal under load.

Filed for developing-today/code#25233 (batch 21513-b127, Track D
follow-up; refs #21513, #18437, #20785). Source supplement:
research-supplement-rust-std-process-command-child-pipes-zombie-reaping-21513-b127-v1.

## 1. Scope and method

In scope: every spawn site in the repo — direct `Command::new`
calls, wrapper crates and helper modules that spawn on a caller's
behalf, and long-lived supervisors that hold children for their
lifetime. For each site, record: file + line, how stdout/stderr are
configured (`piped` / `inherit` / `null`), how output is consumed,
and how the child is reaped. A wrapper is audited at the wrapper:
callers inherit its verdict. Sites that spawn with all stdio
`inherit`/`null` and reap via a returned handle are recorded as
such; "no spawn sites in this crate" is a completed result for that
crate, not a gap in this record.

## 2. Pipe-deadlock hazards (§ output consumption)

- [ ] No site reads piped stdout and piped stderr sequentially on
      one thread. The accepted shapes are exactly: `wait_with_output()`
      (which drains both concurrently), one reader thread per pipe
      joined before/after `wait()`, or an async runtime reading both
      streams concurrently. Any hand-rolled `read_to_end` on one
      stream followed by the other is a finding, regardless of how
      small the expected output is today.
- [ ] A site that only needs the exit status pipes nothing it does
      not read: a child spawned with `Stdio::piped()` whose output
      is never drained deadlocks the same way once it writes a
      bufferful. Unread output is `Stdio::null()` or `inherit`,
      chosen deliberately and visibly in the code.
- [ ] A site that writes to a piped stdin while also reading piped
      output does so concurrently (writer thread or async), or
      closes stdin before reading; writing a large input on the
      reading thread is the same deadlock mirrored.
- [ ] Timeouts do not excuse the pattern: a timeout that kills the
      child converts the deadlock into a spurious failure under
      load, and the audit records the site as a finding either way.

## 3. Zombie-reaping discipline

- [ ] Every spawned `Child` reaches `wait()` or a `try_wait()` loop
      on every path — success, error, early return (`?`), panic
      unwind, and timeout. A `Child` dropped without waiting leaves
      the zombie: the audit greps each site's error paths, not just
      its happy path, because the `?`-return is where reaping is
      lost.
- [ ] Fire-and-forget is expressed deliberately or not at all:
      where a detached child is genuinely intended, the code says
      so (double-fork daemonization, an explicit reaper thread, or
      a supervisor that owns the handle) — a bare `spawn()` whose
      return value is discarded is a finding.
- [ ] Long-lived parents that spawn repeatedly (daemons, queue
      workers, test harnesses) reap promptly, not at shutdown:
      the audit records the worst-case zombie count each such site
      can accumulate in an hour at its observed spawn rate, and any
      site that can accumulate unboundedly is a finding.
- [ ] `kill()` is always followed by `wait()`: killing a child and
      dropping the handle leaves the zombie in exactly the state
      this section exists to prevent. Timeout helpers in the repo
      are checked for the pair, not just the kill.

## 4. Cross-checks

- [ ] Test code is audited with the same rules: a test harness that
      deadlocks on a verbose child presents as a flaky CI hang, and
      its spawn sites are in scope even though production code is
      the audit's reason to exist.
- [ ] Sites behind `#[cfg(windows)]` are checked for the analogue:
      no `wait()` zombie exists there, but an un-drained pipe
      deadlocks identically; the verdict is recorded per platform,
      not assumed from the Unix result.
- [ ] Each finding names the smallest fix of the accepted shapes in
      §2/§3 (usually `wait_with_output()` or a reaper), so the
      follow-up is a mechanical edit, not a redesign.

## 5. Verdict recording

Each spawn site records: location, stdio configuration, consumption
shape (§2 verdict), reaping shape (§3 verdict), finding or clean.
The audit is complete when every site in §1 has a row; a site that
cannot be classified from its code (macro-generated spawn, FFI
process creation) is recorded as "unclassifiable — finding" with
the reason, never silently skipped. Non-goals: shell-injection and
argument-quoting review (a separate audit), and performance tuning
of spawn frequency.
