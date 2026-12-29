# Bounded admission for the ID graph query host

One stalled handshake or downstream hop used to delay every later graph
request. Keep one listener and one authorized store per host. Admit at most
eight connections concurrently, matching the origin's maximum fan-out.
The listener stops accepting when all eight positions are occupied. The
existing 128 KiB request and 8 MiB response limits still apply per call.
Payloads, decoded objects and intermediate buffers consume additional memory.

Each accepted connection consumes one attempt, including a rejected or
timed-out call. Count a success only after its handler returns successfully.
The original five-second handshake and 125-second handler deadlines run
independently. Exhausting the attempt budget drains admitted work within the
overall deadline. Expiration drops all outstanding futures before closing
the endpoint. There are no detached tasks.

All handlers share one replay set. After authentication, path and policy
validation, reserve the request ID in one synchronous operation before
forwarding or querying. Keep a reservation until the listener ends, even
after downstream failure. No mutex guard crosses an await. The attempt
budget bounds the number of reservations at 4,096.

This is cooperative I/O concurrency. A synchronous local query still runs
to completion on its executor thread. No wire format, policy or CLI changes.
Use a paused Tokio clock to check admission, deadlines and final counters,
and compare accepted request IDs with the distinct IDs in a reference set.
