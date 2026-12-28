#!/usr/bin/env bash
# Build script for the clean-room Glulx (v2/v3) & Blorb Zig 0.16.0 WASM core and fixtures.
# Argument contract (#3352): takes NO arguments; any argument exits 2.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: build.sh  (takes no arguments)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

zig build-exe "${HERE}/core/glulx_core.zig" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export-memory \
  --initial-memory=20971520 \
  --max-memory=20971520 \
  --stack 65536 \
  --export=plaza_abi_version \
  --export=glulx_reset \
  --export=glulx_load_rom \
  --export=glulx_step_instruction \
  --export=glulx_run_frame \
  --export=glulx_set_input \
  --export=glulx_send_text \
  --export=glulx_render_preview \
  --export=glulx_get_fb_ptr \
  --export=glulx_get_fb_len \
  --export=glulx_get_rom_ptr \
  --export=glulx_get_rom_cap \
  --export=glulx_get_mem_ptr \
  --export=glulx_get_mem_len \
  --export=glulx_get_stack_ptr \
  --export=glulx_get_stack_len \
  --export=glulx_get_text_out_ptr \
  --export=glulx_get_text_out_len \
  --export=glulx_get_text_in_ptr \
  --export=glulx_get_text_in_cap \
  --export=glulx_get_glk_denials_ptr \
  --export=glulx_get_glk_denials_count \
  --export=glulx_get_glk_denials_total \
  --export=glulx_get_windows_count \
  --export=glulx_get_state_ptr \
  --export=glulx_get_state_len \
  --export=glulx_save_state \
  --export=glulx_load_state \
  --export=glulx_get_pc \
  --export=glulx_get_sp \
  --export=glulx_get_fp \
  --export=glulx_get_va \
  --export=glulx_get_locals_pos \
  --export=glulx_get_call_depth \
  --export=glulx_get_ram_start \
  --export=glulx_get_iosys_mode \
  --export=glulx_get_active_win \
  --export=glulx_read_byte \
  --export=glulx_get_cycles \
  --export=glulx_get_cycles_hi \
  --export=glulx_get_frame_count \
  --export=glulx_get_fuel_used \
  --export=glulx_get_waiting_for_input \
  --export=glulx_get_halted \
  --export=glulx_get_last_error \
  --export=glulx_get_frame_dirty \
  -femit-bin="${HERE}/core/glulx_core.wasm"

node "${HERE}/build_fixtures.mjs"
sha256sum "${HERE}/core/glulx_core.wasm" "${HERE}/beacon.ulx" "${HERE}/beacon.gblorb"
