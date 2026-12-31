#!/usr/bin/env bash
# Build script for the clean-room Sega Genesis / Mega Drive Zig 0.16.0 WASM core and fixtures.
# Argument contract (#3352): takes NO arguments; any argument exits 2.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: build.sh  (takes no arguments)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

zig build-exe "${HERE}/core/genesis_core.zig" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export-memory \
  --initial-memory=4194304 \
  --max-memory=4194304 \
  --stack 65536 \
  --export=plaza_abi_version \
  --export=genesis_reset \
  --export=genesis_load_rom \
  --export=genesis_step_instruction \
  --export=genesis_run_frame \
  --export=genesis_set_input \
  --export=genesis_save_state \
  --export=genesis_load_state \
  --export=genesis_get_fb_ptr \
  --export=genesis_get_fb_len \
  --export=genesis_get_rom_ptr \
  --export=genesis_get_rom_cap \
  --export=genesis_get_ram_ptr \
  --export=genesis_get_ram_len \
  --export=genesis_get_vram_ptr \
  --export=genesis_get_vram_len \
  --export=genesis_get_cram_ptr \
  --export=genesis_get_cram_len \
  --export=genesis_get_state_ptr \
  --export=genesis_get_state_len \
  --export=genesis_get_pc \
  --export=genesis_get_sp \
  --export=genesis_get_sr \
  --export=genesis_get_dreg \
  --export=genesis_get_areg \
  --export=genesis_read_byte \
  --export=genesis_get_cycles \
  --export=genesis_get_cycles_hi \
  --export=genesis_get_frame_count \
  --export=genesis_get_scanline \
  --export=genesis_get_halted \
  --export=genesis_get_last_error \
  --export=genesis_get_fuel_used \
  --export=genesis_get_budget_misses \
  --export=genesis_get_frame_dirty \
  --export=genesis_get_audio_ptr \
  --export=genesis_get_audio_len \
  --export=genesis_get_audio_sample_rate \
  -femit-bin="${HERE}/core/genesis_core.wasm"

node "${HERE}/build_fixtures.mjs"
sha256sum "${HERE}/core/genesis_core.wasm" "${HERE}/homebrew.md"
