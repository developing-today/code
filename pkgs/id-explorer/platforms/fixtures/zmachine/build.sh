#!/usr/bin/env bash
# Build script for the clean-room Z-machine (v3/v5/v8) Zig 0.16.0 WASM core and fixtures.
# Argument contract (#3352): takes NO arguments; any argument exits 2.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: build.sh  (takes no arguments)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

zig build-exe "${HERE}/core/zmachine_core.zig" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export-memory \
  --initial-memory=4194304 \
  --max-memory=4194304 \
  --stack 65536 \
  --export=plaza_abi_version \
  --export=zmachine_reset \
  --export=zmachine_load_rom \
  --export=zmachine_step_instruction \
  --export=zmachine_run_frame \
  --export=zmachine_set_input \
  --export=zmachine_send_text \
  --export=zmachine_render_preview \
  --export=zmachine_get_fb_ptr \
  --export=zmachine_get_fb_len \
  --export=zmachine_get_rom_ptr \
  --export=zmachine_get_rom_cap \
  --export=zmachine_get_mem_ptr \
  --export=zmachine_get_mem_len \
  --export=zmachine_get_text_out_ptr \
  --export=zmachine_get_text_out_len \
  --export=zmachine_get_text_in_ptr \
  --export=zmachine_get_text_in_cap \
  --export=zmachine_get_state_ptr \
  --export=zmachine_get_state_len \
  --export=zmachine_save_state \
  --export=zmachine_load_state \
  --export=zmachine_get_pc \
  --export=zmachine_get_sp \
  --export=zmachine_get_version \
  --export=zmachine_get_call_depth \
  --export=zmachine_get_static_mem_base \
  --export=zmachine_get_globals_addr \
  --export=zmachine_get_obj_table_addr \
  --export=zmachine_get_dict_addr \
  --export=zmachine_get_rng_state \
  --export=zmachine_read_byte \
  --export=zmachine_get_cycles \
  --export=zmachine_get_cycles_hi \
  --export=zmachine_get_frame_count \
  --export=zmachine_get_fuel_used \
  --export=zmachine_get_waiting_for_input \
  --export=zmachine_get_halted \
  --export=zmachine_get_last_error \
  --export=zmachine_get_frame_dirty \
  -femit-bin="${HERE}/core/zmachine_core.wasm"

node "${HERE}/build_fixtures.mjs"
sha256sum "${HERE}/core/zmachine_core.wasm" "${HERE}/beacon.z3" "${HERE}/beacon.z5"
