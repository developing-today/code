#!/usr/bin/env bash
# Build script for Game Boy / Game Boy Color Zig 0.16.0 WASM core and fixtures (#31717).
# Argument contract (#3352): takes NO arguments; any argument exits 2 naming the offending argument.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "error: unexpected argument: $1" >&2
  echo "usage: build.sh  (takes no arguments)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

zig build-exe "${HERE}/core/gb_core.zig" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export-memory \
  --initial-memory=4194304 \
  --max-memory=16777216 \
  --export=plaza_abi_version \
  --export=gb_reset \
  --export=gb_load_rom \
  --export=gb_step_instruction \
  --export=gb_run_frame \
  --export=gb_set_input \
  --export=gb_get_fb_ptr \
  --export=gb_get_fb_len \
  --export=gb_get_sram_ptr \
  --export=gb_get_sram_len \
  --export=gb_get_rom_ptr \
  --export=gb_get_rom_cap \
  --export=gb_get_state_ptr \
  --export=gb_get_state_len \
  --export=gb_save_state \
  --export=gb_load_state \
  --export=gb_get_pc \
  --export=gb_get_sp \
  --export=gb_get_af \
  --export=gb_get_bc \
  --export=gb_get_de \
  --export=gb_get_hl \
  --export=gb_get_cycles \
  --export=gb_get_frame_count \
  --export=gb_get_halted \
  --export=gb_get_last_error \
  --export=gb_get_fuel_used \
  --export=gb_get_mode \
  --export=gb_get_frame_dirty \
  --export=gb_get_ly \
  --export=gb_get_mapper \
  --export=gb_read_byte \
  --export=gb_get_audio_ptr \
  --export=gb_get_audio_len \
  --export=gb_get_audio_sample_rate \
  -femit-bin="${HERE}/core/gb_core.wasm"

node "${HERE}/build_fixtures.mjs"

ls -lh "${HERE}/core/gb_core.wasm" "${HERE}"/*.gb "${HERE}"/*.gbc "${HERE}"/*.wasm
