#!/usr/bin/env bash
# Build script for NES Zig 0.16.0 import-free WASM core, clean-room 6502
# homebrew ROM fixture, negative test fixtures, and cartridge manifest.
# Argument contract (#3352): takes NO arguments; any argument exits 2.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: build.sh (takes no arguments; unexpected argument: $1)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CORE_SRC="${HERE}/core/nes_core.zig"
CORE_OUT="${HERE}/core/nes_core.wasm"

mkdir -p "${HERE}/core"

zig build-exe "${CORE_SRC}" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export-memory \
  --initial-memory=2097152 \
  --max-memory=4194304 \
  --stack 65536 \
  --export=plaza_abi_version \
  --export=nes_get_rom_ptr \
  --export=nes_get_rom_cap \
  --export=nes_get_fb_ptr \
  --export=nes_get_fb_len \
  --export=nes_get_sram_ptr \
  --export=nes_get_sram_len \
  --export=nes_get_state_ptr \
  --export=nes_get_state_len \
  --export=nes_load_rom \
  --export=nes_reset \
  --export=nes_step_instruction \
  --export=nes_run_frame \
  --export=nes_set_input \
  --export=nes_save_state \
  --export=nes_load_state \
  --export=nes_get_pc \
  --export=nes_get_a \
  --export=nes_get_x \
  --export=nes_get_y \
  --export=nes_get_sp \
  --export=nes_get_p \
  --export=nes_get_cycles \
  --export=nes_get_frame_count \
  --export=nes_get_halted \
  --export=nes_get_frame_dirty \
  --export=nes_get_last_error \
  --export=nes_get_fuel_used \
  --export=nes_get_mapper \
  --export=nes_get_has_battery \
  --export=nes_get_is_nes2 \
  --export=nes_get_scanline \
  --export=nes_eject \
  --export=nes_get_wram_ptr \
  --export=nes_get_wram_len \
  --export=nes_read_byte \
  --export=nes_get_audio_ptr \
  --export=nes_get_audio_len \
  --export=nes_get_audio_sample_rate \
  -femit-bin="${CORE_OUT}"

node "${HERE}/build_fixtures.mjs"

ls -lh "${CORE_OUT}" "${HERE}"/*.nes "${HERE}"/*.wasm "${HERE}/manifest.json"
