;; A bundled WASM-4 cartridge. The host supplies the standard single page.
;; Read gamepad 1 (0x16) and leave two-bit pixels in the 160x160 framebuffer.
(module
  (import "env" "memory" (memory 1 1))
  (global $x (mut i32) (i32.const 80))
  (global $y (mut i32) (i32.const 80))
  (func $pressed (param $bit i32) (result i32)
    (i32.ne (i32.and (i32.load8_u (i32.const 22)) (local.get $bit)) (i32.const 0)))
  (func (export "start")
    ;; Preserve the previous frame between updates.
    (i32.store8 (i32.const 31) (i32.const 1)))
  (func (export "update")
    (local $pixel i32) (local $addr i32) (local $shift i32)
    (if (call $pressed (i32.const 2))
      (then (memory.fill (i32.const 160) (i32.const 0) (i32.const 6400))))
    (global.set $x
      (i32.rem_u (i32.add (i32.add (global.get $x) (i32.const 160))
        (i32.sub (call $pressed (i32.const 32)) (call $pressed (i32.const 16)))) (i32.const 160)))
    (global.set $y
      (i32.rem_u (i32.add (i32.add (global.get $y) (i32.const 160))
        (i32.sub (call $pressed (i32.const 128)) (call $pressed (i32.const 64)))) (i32.const 160)))
    (local.set $pixel (i32.add (global.get $x) (i32.mul (global.get $y) (i32.const 160))))
    (local.set $addr (i32.add (i32.const 160) (i32.shr_u (local.get $pixel) (i32.const 2))))
    (local.set $shift (i32.mul (i32.and (local.get $pixel) (i32.const 3)) (i32.const 2)))
    (i32.store8 (local.get $addr)
      (i32.or
        (i32.and (i32.load8_u (local.get $addr)) (i32.rotl (i32.const -4) (local.get $shift)))
        (i32.shl (i32.add (i32.const 1) (call $pressed (i32.const 1))) (local.get $shift)))))
)
