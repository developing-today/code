# Research Supplement: `rustc` Unstable Flag `-Z branch-protection`

- **Batch**: `21513-b353` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I466`-`I468`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Unstable Book, _branch-protection_ -- https://doc.rust-lang.org/beta/unstable-book/compiler-flags/branch-protection.html

## 1. Hardware Control-Flow Mitigations on AArch64 (I466)

The unstable `rustc` flag `-Z branch-protection=<options>` enables hardware-assisted control-flow integrity mitigations (primarily Armv8.3-A Pointer Authentication and Armv8.5-A Branch Target Identification) to defend against Return-Oriented Programming (ROP) and Jump-Oriented Programming (JOP):

- **Supported Option Tokens (comma-separated)**:
  - **`bti`**: Emits Branch Target Identification (`BTI c` / `BTI j`) landing-pad instructions at valid indirect branch targets so indirect jumps (`BR`/`BLR`) to arbitrary mid-function gadgets raise a Branch Target Exception on BTI-enabled CPUs.
  - **`pac-ret`**: Signs the link register (`LR` / `x30`) on function entry (`PACIASP`) and authenticates it before returning (`AUTIASP`) for functions that spill `LR` to the stack, mitigating ROP return-address overwrites.
  - **`leaf`** (modifier for `pac-ret`): Extends `pac-ret` signing/authentication to leaf functions that do not spill `LR` to the stack.
  - **`b-key`** (modifier for `pac-ret`): Uses the `B` pointer-authentication key (`PACIBSP`/`AUTIBSP`) instead of the default `A` key (`PACIASP`/`AUTIASP`).
  - **`pc`** (modifier for `pac-ret`, Armv8.9-A / `FEAT_PAuth_LR`): Mixes the program counter (`PC`) into the return-address signing modifier to prevent cross-function gadget substitution.
  - **`gcs`**: Marks binaries for Armv9.4-A Guarded Control Stack (`FEAT_GCS`) shadow-stack support.

## 2. Backward Compatibility and ELF Note Propagation (I467)

- **NOP-Space Encoding**: `PACIASP`, `AUTIASP`, and `BTI` instructions are encoded in the Armv8 architectural `HINT` instruction space, meaning binaries compiled with `-Z branch-protection=bti,pac-ret` execute safely as NOPs on older AArch64 CPUs lacking Armv8.3/8.5 extensions.
- **Linker `GNU_PROPERTY_AARCH64_FEATURE_1_AND` Requirement**:
  - For the Linux kernel / dynamic loader to enable BTI enforcement on a process, **every** linked object file (including `core`, `std`, and C/assembly dependencies) must carry the `GNU_PROPERTY_AARCH64_FEATURE_1_BTI` ELF note; a single object compiled without BTI causes the linker to drop the BTI property bit for the entire executable.
  - Consequently, full BTI enforcement in Rust requires rebuilding the standard library (`-Z build-std`) with the same `-Z branch-protection=bti,pac-ret` flag.

## 3. Validation Rules and Spec-Gen Invariants (I468)

- **Modifier Coupling**: `leaf`, `b-key`, and `pc` are modifiers to `pac-ret`; specifying them without `pac-ret` (or passing `-Z branch-protection` on an unsupported architecture) is rejected by `rustc`.
- **Compiler & Binary Verification Targets**:
  1. Verify `rustc --target aarch64-unknown-linux-gnu -Z branch-protection=bti,pac-ret` emits `bti c` and `paciasp`/`autiasp` instructions and sets the `BTI` / `PAC` GNU property note in the object file.
  2. Verify `-Z branch-protection=pac-ret,leaf,b-key` switches signing instructions to `pacibsp`/`autibsp` including leaf functions.
  3. Verify invalid combinations (`-Z branch-protection=leaf` without `pac-ret`, or unknown tokens) fail `rustc` CLI validation with a non-zero exit code.
  4. Verify passing `-Z branch-protection=bti` on a non-AArch64 target (e.g., `x86_64-unknown-linux-gnu`) is rejected cleanly.
- **Primary Source**: The Rust Unstable Book, _branch-protection_ -- https://doc.rust-lang.org/beta/unstable-book/compiler-flags/branch-protection.html
