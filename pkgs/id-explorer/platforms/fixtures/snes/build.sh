#!/usr/bin/env bash
# Build script for the clean-room SNES WDC 65816 Zig 0.16.0 WASM core and fixtures.
# Argument contract (#3352): takes NO arguments; any argument exits 2.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: build.sh  (takes no arguments)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

zig build-exe "${HERE}/core/snes_core.zig" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export-memory \
  --initial-memory=4194304 \
  --max-memory=4194304 \
  --stack 65536 \
  --export=plaza_abi_version \
  --export=snes_reset \
  --export=snes_load_rom \
  --export=snes_step_instruction \
  --export=snes_run_frame \
  --export=snes_set_input \
  --export=snes_get_fb_ptr \
  --export=snes_get_fb_len \
  --export=snes_get_wram_ptr \
  --export=snes_get_wram_len \
  --export=snes_get_vram_ptr \
  --export=snes_get_vram_len \
  --export=snes_get_cgram_ptr \
  --export=snes_get_cgram_len \
  --export=snes_get_sram_ptr \
  --export=snes_get_sram_len \
  --export=snes_get_rom_ptr \
  --export=snes_get_rom_cap \
  --export=snes_get_state_ptr \
  --export=snes_get_state_len \
  --export=snes_save_state \
  --export=snes_load_state \
  --export=snes_get_pc \
  --export=snes_get_sp \
  --export=snes_get_flags \
  --export=snes_get_reg \
  --export=snes_read_byte \
  --export=snes_get_cycles \
  --export=snes_get_cycles_hi \
  --export=snes_get_frame_count \
  --export=snes_get_halted \
  --export=snes_get_last_error \
  --export=snes_get_fuel_used \
  --export=snes_get_budget_misses \
  --export=snes_get_frame_dirty \
  --export=snes_get_audio_ptr \
  --export=snes_get_audio_len \
  --export=snes_get_audio_sample_rate \
  -femit-bin="${HERE}/core/snes_core.wasm"

node "${HERE}/build_fixtures.mjs"
sha256sum "${HERE}/core/snes_core.wasm" "${HERE}/homebrew.sfc" "${HERE}/homebrew.smc"
