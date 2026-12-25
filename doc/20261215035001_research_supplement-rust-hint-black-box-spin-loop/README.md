# Research Supplement: Rust `std::hint::black_box` & `std::hint::spin_loop` -- Optimization Barriers & Spin-Wait Hints

- **Batch**: `21513-b188` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D247`-`D249`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the official Rust documentation for [`std::hint::black_box`](https://doc.rust-lang.org/beta/std/hint/fn.black_box.html), [`std::hint::spin_loop`](https://doc.rust-lang.org/std/hint/fn.spin_loop.html), [`std::hint`](https://doc.rust-lang.org/std/hint/index.html), and the deprecated predecessor [`std::sync::atomic::spin_loop_hint`](https://doc.rust-lang.org/std/sync/atomic/fn.spin_loop_hint.html), covering compiler optimization barriers in benchmarks and hardware spin-wait signaling.

## 2. `std::hint::black_box` Semantics & Placement (`D247`)

- **Maximally pessimistic identity hint**: `pub const fn black_box<T>(dummy: T) -> T` (stabilized in Rust 1.66.0; `const` in 1.86.0) acts as an identity function that hints to the compiler to be maximally pessimistic about what `black_box` could do. It serves two roles in benchmarks: preventing optimizations on the returned value, and forcing the passed argument to be computed even when the return value is discarded.
- **Output-only scoping pitfall**: `black_box` affects how its _output_ is treated, not how the _input expression_ is evaluated. Writing `black_box(5 * 10)` allows the compiler to constant-fold `5 * 10` to `50` before passing it in; to block folding, wrap the operands individually (`black_box(5) * black_box(10)`).
- **Const evaluation & non-cryptographic boundary**: During constant evaluation, `black_box` is a no-op. Furthermore, neither `black_box` nor any other mechanism in Rust or LLVM provides the guarantees required for constant-time cryptography.

## 3. `std::hint::spin_loop` Hardware Signaling (`D248`)

- **Processor busy-wait hint**: `pub fn spin_loop()` (stabilized in Rust 1.49.0, superseding `std::sync::atomic::spin_loop_hint`, deprecated since 1.51.0) emits a machine instruction signaling to the processor that it is inside a busy-wait spin-loop.
- **CPU power and SMT benefits**: Upon receiving the hint, the processor can optimize execution by reducing power consumption or switching hyper-threads (SMT). On platforms without hardware spin-loop hint instructions, `spin_loop()` is a no-op.

## 4. Priority Inversion & Bounded Spinning (`D249`)

- **Finite spin budget + blocking fallback**: Unbounded spin-loops risk severe priority inversion when a waiting thread starves the thread holding the condition it polls. The standard library strongly recommends terminating spin-loops after a finite iteration bound and transitioning to an appropriate blocking OS syscall (such as a futex or condition variable).
- **Pair with proper memory ordering**: Typical polling loops pair an `Ordering::Acquire` atomic load with `hint::spin_loop()` inside the retry branch so the waiter observes prior writes cleanly once the flag flips.

## 5. Actionable Engineering Takeaways

1. **Wrap both inputs and outputs with `black_box` in benchmarks**: Wrap arguments before passing them to the function under test and wrap the return value so LLVM neither constant-folds inputs nor eliminates pure calls as dead code.
2. **Never rely on `black_box` for constant-time security**: Use dedicated assembly or audited constant-time primitives rather than compiler hints when timing side channels matter.
3. **Cap `spin_loop()` retries and fall back to OS parking**: Avoid unbounded busy-waits in user-space locks to prevent priority inversion and wasted CPU cycles.

## 6. References

- [Rust Standard Library: `std::hint::black_box`](https://doc.rust-lang.org/beta/std/hint/fn.black_box.html)
- [Rust Standard Library: `std::hint::spin_loop`](https://doc.rust-lang.org/std/hint/fn.spin_loop.html)
- [Rust Standard Library: `std::hint` Module](https://doc.rust-lang.org/std/hint/index.html)
- [Rust Standard Library: `std::sync::atomic::spin_loop_hint` (Deprecated)](https://doc.rust-lang.org/std/sync/atomic/fn.spin_loop_hint.html)
- **Output-only scoping pitfall**: `black_box` affects how its _output_ is treated, not how the _input expression_ is evaluated. Writing `black_box(5 * 10)` allows the compiler to constant-fold `5 * 10` to `50` before passing it in; to block folding, wrap the operands individually (`black_box(5) * black_box(10)`).
