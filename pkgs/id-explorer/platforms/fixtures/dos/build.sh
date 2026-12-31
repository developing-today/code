#!/usr/bin/env bash
# Build script for the clean-room DOS (8086 Real-Mode .COM) Zig 0.16.0 WASM core and fixtures.
# Argument contract (#3352): takes NO arguments; any argument exits 2.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: build.sh  (takes no arguments)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

zig build-exe "${HERE}/core/dos_core.zig" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export-memory \
  --initial-memory=4194304 \
  --max-memory=4194304 \
  --stack 65536 \
  --export=plaza_abi_version \
  --export=dos_reset \
  --export=dos_load_rom \
  --export=dos_step_instruction \
  --export=dos_run_frame \
  --export=dos_set_input \
  --export=dos_push_key \
  --export=dos_get_fb_ptr \
  --export=dos_get_fb_len \
  --export=dos_get_ram_ptr \
  --export=dos_get_ram_len \
  --export=dos_get_vram_ptr \
  --export=dos_get_vram_len \
  --export=dos_get_dac_ptr \
  --export=dos_get_dac_len \
  --export=dos_get_rom_ptr \
  --export=dos_get_rom_cap \
  --export=dos_get_state_ptr \
  --export=dos_get_state_len \
  --export=dos_save_state \
  --export=dos_load_state \
  --export=dos_get_pc \
  --export=dos_get_sp \
  --export=dos_get_flags \
  --export=dos_get_reg \
  --export=dos_get_sreg \
  --export=dos_read_byte \
  --export=dos_get_cycles \
  --export=dos_get_cycles_hi \
  --export=dos_get_frame_count \
  --export=dos_get_halted \
  --export=dos_get_last_error \
  --export=dos_get_fuel_used \
  --export=dos_get_budget_misses \
  --export=dos_get_frame_dirty \
  --export=dos_get_audio_ptr \
  --export=dos_get_audio_len \
  --export=dos_get_audio_sample_rate \
  -femit-bin="${HERE}/core/dos_core.wasm"

node "${HERE}/build_fixtures.mjs"
sha256sum "${HERE}/core/dos_core.wasm" "${HERE}/homebrew.com"
