# GNU SFrame Compact Stack Trace Format (`.sframe`)

- **Slug**: `gnu-sframe-compact-stack-trace-format`
- **Category**: `protocols-standards`
- **Lane**: `lane-3` (`languages-apps-runtimes`)
- **Status**: `starter-draft` (`r1`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [SFrame, ORC & Frame-Pointer Stack Unwinding](../topics-concepts/sframe-orc-frame-pointer-stack-unwinding-profiling.md)

## Overview

The **GNU SFrame** ELF section (`.sframe`) encodes compact, sorted PC-range-to-stack-offset unwinding entries (Function Descriptor Entries + Frame Row Entries) inspired by the Linux kernel's ORC format so kernel and eBPF profilers can unwind user-space stacks accurately without `-fno-omit-frame-pointer` or DWARF interpreters ([LWN 1029189](https://lwn.net/Articles/1029189/), [LWN 932209](https://lwn.net/Articles/932209/)).

## Initial Takeaways & Open Questions

- **Deferred Kernel Unwinding**: SFrame pairs with Linux's deferred user-space unwinding mechanism (unwinding at return-to-userspace rather than NMI context) so page faults on `.sframe` tables are handled safely.
- **Next Deep-Research Questions**:
  1. Track LLVM/clang/rustc `.sframe` emission support and GNU `as`/`ld` `--gsframe` flags in Nixpkgs.
  2. Measure `.sframe` binary size overhead and unwind latency vs. `-C force-frame-pointers=yes` on Rust services.
