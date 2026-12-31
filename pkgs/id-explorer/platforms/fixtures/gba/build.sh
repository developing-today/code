#!/usr/bin/env bash
# Build script for the clean-room Game Boy Advance Zig 0.16.0 WASM core and fixtures (#31718).
# Argument contract (#3352): takes NO arguments; any argument exits 2.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: build.sh  (takes no arguments)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

zig build-exe "${HERE}/core/gba_core.zig" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export-memory \
  --initial-memory=4194304 \
  --max-memory=4194304 \
  --stack 65536 \
  --export=plaza_abi_version \
  --export=gba_reset \
  --export=gba_load_rom \
  --export=gba_step_instruction \
  --export=gba_run_frame \
  --export=gba_set_input \
  --export=gba_get_fb_ptr \
  --export=gba_get_fb_len \
  --export=gba_get_sram_ptr \
  --export=gba_get_sram_len \
  --export=gba_get_rom_ptr \
  --export=gba_get_rom_cap \
  --export=gba_get_state_ptr \
  --export=gba_get_state_len \
  --export=gba_save_state \
  --export=gba_load_state \
  --export=gba_get_pc \
  --export=gba_get_cpsr \
  --export=gba_get_reg \
  --export=gba_get_cycles \
  --export=gba_get_cycles_hi \
  --export=gba_get_frame_count \
  --export=gba_get_vcount \
  --export=gba_get_halted \
  --export=gba_get_last_error \
  --export=gba_get_fuel_used \
  --export=gba_get_budget_misses \
  --export=gba_get_frame_dirty \
  --export=gba_get_ewram_ptr \
  --export=gba_get_ewram_len \
  --export=gba_get_iwram_ptr \
  --export=gba_get_iwram_len \
  --export=gba_read_byte \
  --export=gba_get_audio_ptr \
  --export=gba_get_audio_len \
  --export=gba_get_audio_sample_rate \
  -femit-bin="${HERE}/core/gba_core.wasm"

node "${HERE}/build_fixtures.mjs"
sha256sum "${HERE}/core/gba_core.wasm" "${HERE}/homebrew.gba"
