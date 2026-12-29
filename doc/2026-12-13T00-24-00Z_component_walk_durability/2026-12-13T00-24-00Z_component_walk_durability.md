# Make walk sync success depend on a durable responder

The walk CLI acknowledged peer transfers before its unbounded background
writer committed them. A failed writer silently dropped later admissions
until Ctrl-C. A concurrent session could also observe an uncommitted
version or include its report in an earlier index.

Use a bounded write-through path for the on-disk responder. Transfer the
replica lock to the writer with each nonempty admission, with no suspension
between mutation and handoff. This keeps one commit in flight per replica.
The writer owns the work even if a session is cancelled. It sends a receipt
only after flushing the index. The session must receive that receipt before
sending a successful reply. No lock spans network I/O. Stop on a failed
writer and let anti-entropy retry from the last committed state on restart.
Leave the wire format and synchronous observer interface unchanged. Keep
manual draining available with a bounded receiver for callers that manage
their own persistence.

Verified when a forced index failure refuses a real loopback exchange,
ends the serving command without Ctrl-C and permits a successful retry
after restart. A repeated sync must be quiet. The existing walk CLI path
must still recover conflicts and their resolutions after each restart.
