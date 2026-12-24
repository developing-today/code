# rustc Codegen Options: -C no-redzone, -C soft-float, and -C no-prepopulate-passes

- **Track / Cells**: Track I (`I415`-`I417`)
- **Batch**: `21513-b315` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://doc.rust-lang.org/rustc/codegen-options/index.html>
- **Companion Source**: <https://doc.rust-lang.org/rustc/targets/custom.html>

## 1. `-C no-redzone`: Disabling Stack Red-Zone Optimization

The `-C no-redzone[=y|n]` codegen option controls whether LLVM may use the ABI red zone (for example, the 128-byte scratch area below `%rsp` on x86-64 System V ABI):

- **Default behavior**: Follows the target specification (`disable-redzone` in target JSON). On user-space x86-64 targets, the red zone is enabled by default so leaf functions can store temporaries without adjusting the stack pointer.
- **When required**: OS kernels, interrupt handlers, and bare-metal firmware must pass `-C no-redzone=y` (or use a target with `disable-redzone: true`) because hardware interrupts push exception frames directly onto the current stack pointer, clobbering any live data stored in the red zone.

## 2. `-C soft-float`: Software Floating-Point Code Generation

The `-C soft-float[=y|n]` codegen option directs LLVM to emit software floating-point emulation calls rather than hardware floating-point instructions:

- **ABI caution**: Changing `-C soft-float` alters how floating-point arguments and return values are passed and can break ABI compatibility with precompiled `core`/`std` libraries or C objects compiled for hard-float targets.
- **Target alignment**: For embedded or kernel targets without an FPU (or where FPU/SIMD registers are not saved across interrupts), prefer a dedicated soft-float target triple or custom target specification (`+soft-float` / `-sse` features) alongside `-Z build-std` rather than toggling `-C soft-float` ad hoc on a hard-float target.

## 3. `-C no-prepopulate-passes`: Bypassing Default LLVM Optimization Passes

The `-C no-prepopulate-passes` flag prevents `rustc` from populating LLVM's default optimization pass manager pipeline:

- **Diagnostic use case**: As documented in the `rustc` Codegen Options guide, combining `-C no-prepopulate-passes` with `-O --emit llvm-ir` lets compiler engineers inspect the LLVM IR emitted by `rustc` before LLVM optimization passes run.
- **Stability caveat**: Because this flag interacts directly with the LLVM pass pipeline, it does not carry the same stability guarantees as high-level `rustc` CLI flags and is primarily intended for compiler debugging, custom pass testing, and IR-diff reproduction.

## 4. Relevance to Spec-Gen and Low-Level Build Verification

Build-profile and target-spec validators should track these flags explicitly:

- Kernel and interrupt-safe profiles should assert `no-redzone=y` (or target `disable-redzone: true`) to prevent silent stack corruption under asynchronous interrupts.
- Cross-compilation specs should treat `soft-float` as an ABI-affecting flag requiring matching `core` builds rather than a benign optimization toggle.
- Diagnostic pipelines comparing pre-LLVM vs. post-LLVM IR should isolate `-C no-prepopulate-passes` to inspection builds and never leak it into release artifacts.
