#!/usr/bin/env bash
# Build script for the clean-room Uxn / Varvara Zig 0.16.0 WASM core and fixtures.
# Argument contract (#3352): takes NO arguments; any argument exits 2.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: build.sh  (takes no arguments)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

zig build-exe "${HERE}/core/uxn_core.zig" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export-memory \
  --initial-memory=1048576 \
  --max-memory=1048576 \
  --stack 65536 \
  --export=plaza_abi_version \
  --export=uxn_reset \
  --export=uxn_load_rom \
  --export=uxn_step_instruction \
  --export=uxn_run_frame \
  --export=uxn_composite_fb \
  --export=uxn_set_buttons \
  --export=uxn_set_key \
  --export=uxn_set_mouse \
  --export=uxn_key_down \
  --export=uxn_key_up \
  --export=uxn_save_state \
  --export=uxn_load_state \
  --export=uxn_get_fb_ptr \
  --export=uxn_get_fb_len \
  --export=uxn_get_ram_ptr \
  --export=uxn_get_ram_len \
  --export=uxn_get_rom_ptr \
  --export=uxn_get_rom_cap \
  --export=uxn_get_wst_ptr \
  --export=uxn_get_wst_len \
  --export=uxn_get_rst_ptr \
  --export=uxn_get_rst_len \
  --export=uxn_get_dev_ptr \
  --export=uxn_get_dev_len \
  --export=uxn_get_pal_ptr \
  --export=uxn_get_pal_len \
  --export=uxn_get_state_ptr \
  --export=uxn_get_state_len \
  --export=uxn_get_audio_ptr \
  --export=uxn_get_audio_count \
  --export=uxn_get_denials_ptr \
  --export=uxn_get_denials_total \
  --export=uxn_get_pc \
  --export=uxn_get_wst_ptr_val \
  --export=uxn_get_rst_ptr_val \
  --export=uxn_get_vector_kind \
  --export=uxn_get_flags \
  --export=uxn_get_exit_code \
  --export=uxn_get_cycles \
  --export=uxn_get_cycles_hi \
  --export=uxn_get_frame_count \
  --export=uxn_get_fuel_used \
  --export=uxn_get_frame_dirty \
  --export=uxn_get_halted \
  --export=uxn_get_exited \
  --export=uxn_get_last_error \
  --export=uxn_read_byte \
  --export=uxn_set_telemetry_enabled \
  --export=uxn_get_telemetry_ptr \
  --export=uxn_get_telemetry_count \
  -femit-bin="${HERE}/core/uxn_core.wasm"

node "${HERE}/build_fixtures.mjs"
sha256sum "${HERE}/core/uxn_core.wasm" "${HERE}/beacon.rom"
