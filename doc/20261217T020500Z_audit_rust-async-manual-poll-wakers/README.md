# Audit: manual `poll` implementations and waker registration

Issue: #25892. Refs #21513.

## Intent

A hand-written `poll`, `poll_next` or `poll_read` that returns
`Poll::Pending` must make sure something will wake the task: either it
registered `cx.waker()` itself, or it forwarded the `Pending` of an inner
poll that was given the same context. A `Pending` with no registered waker
hangs the task silently. This audit lists every manual async poll in the
repository, records why each one is safe, and pins that with tests.

## Method

Searched every Rust file outside `doc/` on `main` for `impl … Future for`,
`Stream for`, `AsyncRead for`, `AsyncWrite for`, `AsyncBufRead for`,
`Sink for`, and for `fn poll`, `poll_next`, `poll_read`, `poll_write`,
`poll_flush`, `poll_shutdown`, `poll_ready`, `poll_fn` and
`Context::from_waker`. Most `Sink` and `poll` hits are synchronous traits
or methods that share the name (`TraceSink`, `MailSink`, `live_sub::poll`)
and are not async.

## Results

| Site                                                                                                                          | Returns `Pending` when                                                       | Verdict                                             |
| ----------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- | --------------------------------------------------- |
| `id-store` `LogEntries::poll_next` (`store_traits.rs`)                                                                        | never: each step reads a page from the store synchronously                   | Safe. A stream that is always ready needs no waker. |
| `id-cli` `PreloadedStdin::poll_read` (`commands/world.rs`)                                                                    | only by forwarding `tokio::io::Stdin::poll_read`, given the same context     | Safe. The inner reader registered the waker.        |
| `id-worlds` `run_until_pending_then_drop` and `run_until_predicate_then_drop` (`world_session/tests.rs`, test-only `poll_fn`) | only right after the wrapped future returned `Pending` with the same context | Safe. Same forwarding rule.                         |
| `id-web` tests that poll with `Waker::noop()`                                                                                 | not applicable: test drivers that poll by hand                               | No production effect.                               |

No site returns `Pending` on its own, so no `ready!` or `Poll::map_ok`
rewrite applies. `PreloadedStdin::poll_read` lost one nested `match` by
mapping the replay read's `io::Result` into the `Ready` value.

## Tests added

- `id-store/tests/store_traits.rs`
  `test_log_entries_never_poll_pending`: polls a five-event log with page
  size two by hand, with a counting waker and no executor. Every poll is
  `Ready`, the end stays `Ready(None)`, and the waker is never woken.
- `id-cli/src/commands/world.rs`
  `preloaded_stdin_replays_first_and_registers_the_waker_when_pending`:
  `PreloadedStdin` is now generic over its live reader (default
  `tokio::io::Stdin`), so the test drives it with `tokio::io::duplex`. The
  replay comes first and is always ready. Once it is spent, a read with no
  input is `Pending`, writing input wakes the counting waker, the next read
  returns the input, and end of input reads as an empty `Ready`.

## Rule for new code

A new manual poll that can return `Pending` on its own path must call
`cx.waker().clone()` (or `will_wake` and replace) before returning, and its
module gets a test with a counting waker showing the wake fires. Forwarding
an inner `Pending` is fine when the inner poll got the same `Context`; use
`std::task::ready!` for that instead of a nested `match`.
