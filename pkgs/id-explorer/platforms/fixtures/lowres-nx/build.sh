#!/usr/bin/env bash
# Build script for the clean-room LowRes NX structured BASIC Zig 0.16.0 WASM core and fixtures.
# Argument contract (#3352): takes NO arguments; any argument exits 2.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: build.sh  (takes no arguments)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

zig build-exe "${HERE}/core/lowres_nx_core.zig" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export-memory \
  --initial-memory=8388608 \
  --max-memory=8388608 \
  --stack 65536 \
  --export=plaza_abi_version \
  --export=lowres_nx_reset \
  --export=lowres_nx_load_rom \
  --export=lowres_nx_run_frame \
  --export=lowres_nx_step \
  --export=lowres_nx_step_instruction \
  --export=lowres_nx_set_input \
  --export=lowres_nx_render_rgba \
  --export=lowres_nx_get_fb_ptr \
  --export=lowres_nx_get_fb_len \
  --export=lowres_nx_get_fb_idx_ptr \
  --export=lowres_nx_get_palette_ptr \
  --export=lowres_nx_get_rom_ptr \
  --export=lowres_nx_get_rom_cap \
  --export=lowres_nx_get_storage_ptr \
  --export=lowres_nx_get_storage_len \
  --export=lowres_nx_get_audio_ptr \
  --export=lowres_nx_get_audio_count \
  --export=lowres_nx_get_state_ptr \
  --export=lowres_nx_get_state_len \
  --export=lowres_nx_get_state_cap \
  --export=lowres_nx_save_state \
  --export=lowres_nx_load_state \
  --export=lowres_nx_get_pc \
  --export=lowres_nx_get_stmt_count \
  --export=lowres_nx_get_gosub_depth \
  --export=lowres_nx_get_for_depth \
  --export=lowres_nx_get_ink \
  --export=lowres_nx_get_cursor_x \
  --export=lowres_nx_get_cursor_y \
  --export=lowres_nx_get_joy_mask \
  --export=lowres_nx_get_wait_frames \
  --export=lowres_nx_get_frame_count \
  --export=lowres_nx_get_fuel_used \
  --export=lowres_nx_get_var_count \
  --export=lowres_nx_get_halted \
  --export=lowres_nx_get_frame_dirty \
  --export=lowres_nx_clear_frame_dirty \
  --export=lowres_nx_get_last_error \
  --export=lowres_nx_read_byte \
  -femit-bin="${HERE}/core/lowres_nx_core.wasm"

node "${HERE}/build_fixtures.mjs"
sha256sum "${HERE}/core/lowres_nx_core.wasm" "${HERE}/starbox.nx"
