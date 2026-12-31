#!/usr/bin/env bash
# Build script for the clean-room PlayStation (PSX) Zig 0.16.0 WASM core and fixtures.
# Argument contract (#3352): takes NO arguments; any argument exits 2.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: build.sh  (takes no arguments)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

zig build-exe "${HERE}/core/psx_core.zig" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export-memory \
  --initial-memory=10485760 \
  --max-memory=10485760 \
  --stack 65536 \
  --export=plaza_abi_version \
  --export=psx_reset \
  --export=psx_load_rom \
  --export=psx_step_instruction \
  --export=psx_run_frame \
  --export=psx_set_input \
  --export=psx_get_fb_ptr \
  --export=psx_get_fb_len \
  --export=psx_get_ram_ptr \
  --export=psx_get_ram_len \
  --export=psx_get_vram_ptr \
  --export=psx_get_vram_len \
  --export=psx_get_rom_ptr \
  --export=psx_get_rom_cap \
  --export=psx_get_state_ptr \
  --export=psx_get_state_len \
  --export=psx_save_state \
  --export=psx_load_state \
  --export=psx_get_pc \
  --export=psx_get_sp \
  --export=psx_get_hi \
  --export=psx_get_lo \
  --export=psx_get_reg \
  --export=psx_read_byte \
  --export=psx_get_cycles \
  --export=psx_get_cycles_hi \
  --export=psx_get_frame_count \
  --export=psx_get_halted \
  --export=psx_get_last_error \
  --export=psx_get_fuel_used \
  --export=psx_get_budget_misses \
  --export=psx_get_frame_dirty \
  --export=psx_get_audio_ptr \
  --export=psx_get_audio_len \
  --export=psx_get_audio_sample_rate \
  -femit-bin="${HERE}/core/psx_core.wasm"

node "${HERE}/build_fixtures.mjs"
sha256sum "${HERE}/core/psx_core.wasm" "${HERE}/homebrew.exe"
