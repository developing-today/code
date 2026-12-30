# Linux timerfd_create(2): File-Descriptor-Based Timers for Event Loops

- Track / Matrix Cells: Track H (H856-H858)
- Batch: 21513-b648 (offset-producer-seat)
- References: Refs #21513, Refs #18437, Refs #20785
- Primary Source: https://man7.org/linux/man-pages/man2/timerfd_create.2.html (Linux manual page)

## Scope and System Calls

The Linux `timerfd` API exposes timers that deliver expiration notifications through standard file descriptors, allowing uniform multiplexing alongside sockets and pipes in `epoll`, `poll`, or `select` event loops:

- `int timerfd_create(int clockid, int flags);`
- `int timerfd_settime(int fd, int flags, const struct itimerspec *new_value, struct itimerspec *old_value);`
- `int timerfd_gettime(int fd, struct itimerspec *curr_value);`

## Creation Flags, Clocks, and execve Semantics

- `TFD_CLOEXEC` sets `FD_CLOEXEC` atomically at creation, avoiding a separate `fcntl(2)` call.
- Alarm clocks require the `CAP_WAKE_ALARM` capability; current values for supported clocks can be queried via `clock_gettime(2)`.
- Across `execve(2)`, a timer file descriptor without `FD_CLOEXEC` is preserved and continues generating expirations if armed.

## Arming, Disarming, and Relative vs. Absolute Deadlines

`timerfd_settime()` configures an `itimerspec` structure:

- Initial expiration (`new_value.it_value`): setting either seconds or nanoseconds nonzero arms the timer; setting both to zero disarms it.
- Periodic interval (`new_value.it_interval`): nonzero values configure repeated expirations after the initial deadline; zero produces a one-shot timer.
- Addressing mode: relative to the timer's clock by default, or absolute when `TFD_TIMER_ABSTIME` is set in `flags`.

## Error Handling and Discontinuous Clock Changes

- Common errors: `EINVAL` for invalid `clockid` or `flags`, `EMFILE` when the per-process file descriptor limit is reached, and `EBADF`/`EFAULT` for invalid descriptors or pointers.
- Discontinuous clock cancellation caveat: if a previous timer was affected by a discontinuous clock change, a subsequent `timerfd_settime()` call can return `-1` with `errno == ECANCELED` while still rearming the timer with the newly supplied `itimerspec` settings.

## Relevance to Systems Runtime Design

- Event-loop runtimes should prefer monotonic clocks for timeouts, set `TFD_CLOEXEC` (and nonblocking mode when multiplexing), and explicitly handle the `ECANCELED` edge case when rearming wall-clock timers.
