#!/usr/bin/env bash
# Build script for the clean-room LIKO-12 DiskOS Zig 0.16.0 WASM core and fixtures.
# Argument contract (#3352): takes NO arguments; any argument exits 2.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: build.sh  (takes no arguments)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

zig build-exe \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export-memory \
  --initial-memory=16777216 \
  --max-memory=16777216 \
  --stack 524288 \
  --export=plaza_abi_version \
  --export=liko12_reset \
  --export=liko12_load_rom \
  --export=liko12_run_frame \
  --export=liko12_step \
  --export=liko12_set_button \
  --export=liko12_set_input \
  --export=liko12_render_rgba \
  --export=liko12_save_state \
  --export=liko12_load_state \
  --export=liko12_get_fb_ptr \
  --export=liko12_get_fb_len \
  --export=liko12_get_fb_idx_ptr \
  --export=liko12_get_rom_ptr \
  --export=liko12_get_rom_cap \
  --export=liko12_get_storage_ptr \
  --export=liko12_get_storage_len \
  --export=liko12_get_audio_ptr \
  --export=liko12_get_audio_count \
  --export=liko12_get_state_ptr \
  --export=liko12_get_state_len \
  --export=liko12_get_state_cap \
  --export=liko12_get_pc \
  --export=liko12_get_frame_count \
  --export=liko12_get_fuel_used \
  --export=liko12_get_draw_color \
  --export=liko12_get_rng_state \
  --export=liko12_get_global_count \
  --export=liko12_get_func_count \
  --export=liko12_get_halted \
  --export=liko12_get_frame_dirty \
  --export=liko12_clear_frame_dirty \
  --export=liko12_get_last_error \
  --export=liko12_read_byte \
  --dep lua_subset \
  -Mroot="${HERE}/core/liko12_core.zig" \
  -Mlua_subset="${HERE}/../_shared/lua_subset.zig" \
  -femit-bin="${HERE}/core/liko12_core.wasm"

node "${HERE}/build_fixtures.mjs"
sha256sum "${HERE}/core/liko12_core.wasm" "${HERE}/scout.lk12"
