# DNS-over-TCP/TLS Pool Spec: edns-tcp-keepalive (RFC 7828)

Follow-up to issue #27244, beside the RFC 7828 research supplement
in this directory. Normative rules for any DNS-over-TCP or
DNS-over-TLS client pool in this repo. No such client exists yet
(audit in Section 5); this spec is the acceptance checklist for
the first one, and changes no behaviour by itself.

## 1. Transport scope

- T1. The `edns-tcp-keepalive` EDNS(0) option is sent only over
  TCP-based transports (plain TCP, TLS). A client MUST NOT include
  it in a query sent over UDP, including the first query of a
  UDP-to-TCP retry sequence before the transport actually switches.
- T2. A server in this repo that receives the option over UDP
  ignores it silently (RFC 7828 server rule): no error rcode, no
  echo of the option in the UDP response, no connection state
  created from a datagram.
- T3. Over TCP the client sends the option with OPTION-LENGTH 0
  (no TIMEOUT field) to signal willingness to keep the connection
  open. Clients never send a TIMEOUT value; the timeout is the
  server's to advertise.
- T4. Signalling on the first query of a connection is sufficient;
  repeating it on later queries is permitted but must be consistent.
  A pool must not signal on some pooled connections to one server
  and not others without a reason, since the server may apply
  different idle policy per connection.

## 2. Honouring the advertised idle timeout

- T5. The server's TIMEOUT is a 16-bit count of 100-millisecond
  units. The pool converts units exactly once, at parse time, and
  stores a duration; unit confusion here (reading it as seconds)
  holds sockets 10x too long or churns them 10x too fast.
- T6. The pool's idle-eviction deadline for a connection is the
  earlier of (a) the server-advertised timeout minus a safety
  margin, and (b) the pool's own configured maximum idle time.
  The margin exists because the server's clock starts when it
  sends the response, not when the client finishes reading it;
  racing the server's FIN with a fresh query on a half-closed
  socket is the failure this rule prevents.
- T7. A later response may advertise a shorter timeout (dynamic
  load shedding). The pool applies the newest advertised value to
  the connection immediately, including to time already elapsed
  since the last response: if the new deadline is already past,
  the connection is retired after its in-flight queries complete,
  not reused for new ones.
- T8. A response without the option means the server does not
  support keepalive signalling (or withdrew it). The pool falls
  back to its own conservative idle timeout for that connection
  and does not treat absence as "infinite".
- T9. An advertised timeout of zero means the server wants the
  connection closed after this response. The pool finishes
  in-flight queries, then closes; it does not pipeline new queries
  onto the connection.

## 3. Pool behaviour

- T10. Idle connections are evicted by deadline, not by count
  alone. A pool size cap may evict earlier, but never keeps a
  connection past its T6 deadline to satisfy a minimum-pool-size
  setting.
- T11. A query assigned to a pooled connection that fails with a
  clean close before any response bytes (the classic stale-socket
  race despite T6) is retried once on a fresh connection. DNS
  queries are idempotent, so this retry is safe; it is bounded to
  once so a genuinely down server fails fast.
- T12. Pipelined queries on one connection are matched by DNS
  message ID and question section. A response that matches no
  outstanding query is dropped and counted, never delivered to
  the oldest waiter as a guess.
- T13. TLS sessions (DoT) follow the same idle rules; TLS session
  resumption may make reconnects cheap but does not extend the
  advertised idle deadline of a live connection.

## 4. Anycast and route shifts

- T14. Long-lived TCP connections to an anycast address can break
  silently when routing shifts to a different site: the socket
  looks open, queries time out. The pool therefore also enforces
  a maximum connection lifetime (independent of idle time) after
  which connections are recycled, bounding how long a shifted
  route can blackhole queries.
- T15. On query timeout over a pooled connection, the connection
  is discarded, not returned to the pool: a timeout is evidence
  the path or the peer changed, and the next query deserves a
  fresh route. Retry follows T11's single-retry bound.
- T16. Connection failures are attributed per server address, so
  one anycast site's breakage does not mark every configured
  server unhealthy, and recovery is probed with new connections
  rather than by resurrecting discarded ones.

## 5. Audit (2026-12-24)

Code search for `edns-tcp-keepalive` returns only research
supplements (this one, plus the RFC 5966 and RFC 7766 supplements);
there is no DNS-over-TCP/TLS client or server implementation in
the repo today, and the one DNS endpoint (`pkgs/pkarr-worker`)
speaks DoH, where HTTP connection reuse is the platform's concern
and this option does not appear. Nothing diverges because nothing
implements it yet; T1-T16 bind the first implementation, and this
section is where its audit entry lands.

Refs #27244
Refs #21513
Refs #18437
Refs #20785
