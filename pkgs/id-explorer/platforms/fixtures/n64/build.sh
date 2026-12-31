#!/usr/bin/env bash
# Build script for the clean-room Nintendo 64 (MIPS R4300i) Zig 0.16.0 WASM core and fixtures.
# Argument contract (#3352): takes NO arguments; any argument exits 2.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: build.sh  (takes no arguments)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

zig build-exe "${HERE}/core/n64_core.zig" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export-memory \
  --initial-memory=12582912 \
  --max-memory=12582912 \
  --stack 65536 \
  --export=plaza_abi_version \
  --export=n64_reset \
  --export=n64_load_rom \
  --export=n64_step_instruction \
  --export=n64_run_frame \
  --export=n64_set_input \
  --export=n64_get_fb_ptr \
  --export=n64_get_fb_len \
  --export=n64_get_rdram_ptr \
  --export=n64_get_rdram_len \
  --export=n64_get_ram_ptr \
  --export=n64_get_ram_len \
  --export=n64_get_dmem_ptr \
  --export=n64_get_imem_ptr \
  --export=n64_get_rom_ptr \
  --export=n64_get_rom_cap \
  --export=n64_get_state_ptr \
  --export=n64_get_state_len \
  --export=n64_save_state \
  --export=n64_load_state \
  --export=n64_read_byte \
  --export=n64_get_pc \
  --export=n64_get_sp \
  --export=n64_get_hi \
  --export=n64_get_lo \
  --export=n64_get_reg \
  --export=n64_get_vi_ctrl \
  --export=n64_get_vi_origin \
  --export=n64_get_vi_width \
  --export=n64_get_vi_current \
  --export=n64_get_cycles \
  --export=n64_get_cycles_hi \
  --export=n64_get_frame_count \
  --export=n64_get_halted \
  --export=n64_get_last_error \
  --export=n64_get_fuel_used \
  --export=n64_get_budget_misses \
  --export=n64_get_frame_dirty \
  --export=n64_get_audio_ptr \
  --export=n64_get_audio_len \
  --export=n64_get_audio_sample_rate \
  -femit-bin="${HERE}/core/n64_core.wasm"

node "${HERE}/build_fixtures.mjs"
sha256sum "${HERE}/core/n64_core.wasm" "${HERE}/homebrew.z64"
