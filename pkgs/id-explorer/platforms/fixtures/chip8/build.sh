#!/usr/bin/env bash
# Build script for the clean-room CHIP-8 / Super-CHIP / XO-CHIP Zig 0.16.0 WASM core and fixtures.
# Argument contract (#3352): takes NO arguments; any argument exits 2.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: build.sh  (takes no arguments)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

zig build-exe "${HERE}/core/chip8_core.zig" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export-memory \
  --initial-memory=1048576 \
  --max-memory=1048576 \
  --stack 65536 \
  --export=plaza_abi_version \
  --export=chip8_reset \
  --export=chip8_load_rom \
  --export=chip8_reset_same_rom \
  --export=chip8_step_instruction \
  --export=chip8_step_n \
  --export=chip8_tick_timers \
  --export=chip8_run_frame \
  --export=chip8_set_input \
  --export=chip8_get_fb_ptr \
  --export=chip8_get_fb_len \
  --export=chip8_get_fb_w \
  --export=chip8_get_fb_h \
  --export=chip8_get_vram_ptr \
  --export=chip8_get_vram_len \
  --export=chip8_get_rom_ptr \
  --export=chip8_get_rom_cap \
  --export=chip8_get_ram_ptr \
  --export=chip8_get_ram_len \
  --export=chip8_get_state_ptr \
  --export=chip8_get_state_len \
  --export=chip8_save_state \
  --export=chip8_load_state \
  --export=chip8_get_pc \
  --export=chip8_get_sp \
  --export=chip8_get_i \
  --export=chip8_get_v \
  --export=chip8_get_dt \
  --export=chip8_get_st \
  --export=chip8_get_planes \
  --export=chip8_get_pitch \
  --export=chip8_get_hires \
  --export=chip8_get_profile \
  --export=chip8_get_tickrate \
  --export=chip8_get_cycles \
  --export=chip8_get_cycles_hi \
  --export=chip8_get_frame_count \
  --export=chip8_get_halted \
  --export=chip8_get_last_error \
  --export=chip8_read_byte \
  --export=chip8_get_audio_pattern_ptr \
  --export=chip8_get_rpl_ptr \
  --export=chip8_get_lit_pixels \
  --export=chip8_get_audio_ptr \
  --export=chip8_get_audio_len \
  --export=chip8_get_audio_sample_rate \
  -femit-bin="${HERE}/core/chip8_core.wasm"

node "${HERE}/build_fixtures.mjs"
sha256sum "${HERE}/core/chip8_core.wasm" "${HERE}/beacon.ch8" "${HERE}/beacon-schip.sc8" "${HERE}/beacon-xochip.xo8"
