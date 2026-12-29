# Research Supplement: `rustc -C jump-tables` Codegen Option

- **Batch / Cell**: `21513-b504` / Track I (`I667-I669`)
- **Primary Reference**: The rustc book -- Codegen Options (`-C jump-tables`) (`https://doc.rust-lang.org/rustc/codegen-options/index.html#jump-tables`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Flag Definition and Default Behavior

`-C jump-tables=y|yes|on|n|no|off` controls whether LLVM is permitted to lower dense `match` / `switch` control-flow constructs into **jump tables** (arrays of target addresses or relative offsets stored in `.rodata` and dispatched via an indirect branch instruction).

- **Default**: `yes` (enabled). LLVM uses target-specific heuristics (case density, number of arms, optimization level) to decide whether to emit a jump table, a lookup table of values, or a balanced binary tree of compare-and-branch instructions.
- **Disabled (`-C jump-tables=no`)**: Passes `no-jump-tables=true` function attributes to LLVM IR, forcing all `switch` instructions to lower into direct conditional branches (binary search trees or linear compare chains) without indirect jumps through a jump table.

## 2. When `-C jump-tables=no` Is Required

1. **Spectre v2 / indirect-branch hardening**: Jump tables introduce indirect branches (`jmp *table(,%rax,8)`), which are susceptible to Branch Target Injection (Spectre v2) unless mitigated by retpolines or hardware IBRS/eIBRS. Disabling jump tables eliminates switch-generated indirect branches altogether.
2. **Kernel, bootloader, and bare-metal environments**: Early-boot or position-independent kernel code (for example, Linux kernel Rust builds, UEFI/BIOS stages, or custom `.text`-only shellcode/relocators) may forbid `.rodata` absolute relocations or indirect jumps before paging/relocation is complete.
3. **Strict Control Flow Integrity (CFI) / binary analysis**: Eliminating compiler-synthesized jump tables simplifies static CFG reconstruction and avoids unexpected indirect branch targets in audited firmware.

## 3. Performance and Binary Size Trade-Offs

- **Latency**: A dense 64-way `match` lowers to O(1) table lookup + 1 indirect branch with jump tables enabled, versus O(log N) (~6) conditional branches with `-C jump-tables=no`. On workloads with unpredictable switch keys, conditional branches can suffer higher branch misprediction penalties, though direct branches avoid indirect-branch predictor pressure and retpoline overhead.
- **Code size**: For sparse or small switches, binary trees are already smaller; for large dense state machines (e.g., bytecode interpreters or parsers), disabling jump tables increases `.text` size while eliminating `.rodata` jump-table entries.

## 4. Verification and Interaction with Other Flags

- Verify effect in LLVM IR (`rustc --emit=llvm-ir -C jump-tables=no`) by checking for `"no-jump-tables"="true"` on generated functions, or inspect disassembly (`objdump -d`) to confirm absence of indirect jump-table dispatches.
- Orthogonal to `-C opt-level` and `-Z retpoline`: `-C jump-tables=no` applies across all optimization levels and removes switch indirect branches even before retpoline lowering runs.
