; Clean-room Vircon32-subset assembly fixture: Beacon (#31703)
; Exercises:
;   - 32-bit registers, arithmetic, comparisons, branches
;   - CALL / RET subroutine (clamp position helper)
;   - Gamepad IN polling (Left/Right/Up/Down move beacon cursor; A triggers muted SPU)
;   - GPU OUT rendering to 640x360 framebuffer (clear, fillRect, line, pixel, texture blit)
;   - Memory Card read/write (persists frame step counter at slot 0 & X/Y at slots 1..2)
;   - WAIT frame sync yield

; R0 = beacon X, R1 = beacon Y, R2 = buttons, R3 = scratch, R4 = counter
; R5 = temp/color, R6 = clamp arg, R7 = clamp min, R8 = clamp max

start:
  MOV R0 296
  MOV R1 156
  MOV R4 0

  ; Restore saved state from memory card slot 0 if non-zero
  OUT 0x20 0
  IN  R3 0x21
  IEQ R3 0
  JT  R3 frame_loop
  MOV R4 R3
  OUT 0x20 1
  IN  R0 0x21
  OUT 0x20 2
  IN  R1 0x21

frame_loop:
  ; Increment persistent counter
  ADD R4 1

  ; Poll gamepad buttons
  IN  R2 0x10

  ; Check LEFT (bit 0 = 1)
  MOV R3 R2
  AND R3 1
  JF  R3 check_right
  SUB R0 8

check_right:
  MOV R3 R2
  AND R3 2
  JF  R3 check_up
  ADD R0 8

check_up:
  MOV R3 R2
  AND R3 4
  JF  R3 check_down
  SUB R1 8

check_down:
  MOV R3 R2
  AND R3 8
  JF  R3 check_btn_a
  ADD R1 8

check_btn_a:
  MOV R3 R2
  AND R3 16
  JF  R3 clamp_pos
  OUT 0x30 0
  OUT 0x31 1
  OUT 0x32 192

clamp_pos:
  ; Clamp R0 in [0, 624] via CALL/RET subroutine
  MOV R6 R0
  MOV R7 0
  MOV R8 624
  CALL clamp_fn
  MOV R0 R6

  ; Clamp R1 in [0, 344] via CALL/RET subroutine
  MOV R6 R1
  MOV R7 0
  MOV R8 344
  CALL clamp_fn
  MOV R1 R6

  ; Persist counter & coordinates to Memory Card slots 0..2
  OUT 0x20 0
  OUT 0x21 R4
  OUT 0x20 1
  OUT 0x21 R0
  OUT 0x20 2
  OUT 0x21 R1

  ; Clear 640x360 screen to deep slate blue #101828FF
  OUT 0x00 0x101828FF
  OUT 0x08 1

  ; Draw horizon accent line across y=320 (#2B5876FF)
  OUT 0x00 0x2B5876FF
  OUT 0x01 0
  OUT 0x02 320
  OUT 0x03 639
  OUT 0x04 320
  OUT 0x08 4

  ; Draw amber beacon box at (R0, R1), 16x16 (#FFAA00FF)
  OUT 0x00 0xFFAA00FF
  OUT 0x01 R0
  OUT 0x02 R1
  OUT 0x05 16
  OUT 0x06 16
  OUT 0x08 3

  ; Blit cart texture 0 (8x8 white diamond sprite) inside beacon at (R0+4, R1+4)
  MOV R3 R0
  ADD R3 4
  OUT 0x01 R3
  MOV R3 R1
  ADD R3 4
  OUT 0x02 R3
  OUT 0x07 0
  OUT 0x08 5

  ; Draw counter pixel bar at y=8
  OUT 0x00 0x44EEFFFF
  MOV R3 R4
  AND R3 255
  ADD R3 8
  OUT 0x01 R3
  OUT 0x02 8
  OUT 0x08 2

  WAIT
  JMP frame_loop

clamp_fn:
  MOV R5 R6
  ILT R5 R7
  JF  R5 clamp_high
  MOV R6 R7
clamp_high:
  MOV R5 R6
  IGT R5 R8
  JF  R5 clamp_done
  MOV R6 R8
clamp_done:
  RET
