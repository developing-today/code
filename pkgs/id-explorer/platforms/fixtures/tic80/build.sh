#!/usr/bin/env bash
# Build script for the clean-room TIC-80 Lua-subset Zig 0.16.0 WASM core and fixtures.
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
  --export=tic80_reset \
  --export=tic80_load_rom \
  --export=tic80_run_frame \
  --export=tic80_step \
  --export=tic80_set_buttons \
  --export=tic80_set_input \
  --export=tic80_set_key \
  --export=tic80_clear_keys \
  --export=tic80_render_rgba \
  --export=tic80_save_state \
  --export=tic80_load_state \
  --export=tic80_get_fb_ptr \
  --export=tic80_get_fb_len \
  --export=tic80_get_rom_ptr \
  --export=tic80_get_rom_cap \
  --export=tic80_get_ram_ptr \
  --export=tic80_get_ram_len \
  --export=tic80_get_pmem_ptr \
  --export=tic80_get_palette_ptr \
  --export=tic80_get_audio_ptr \
  --export=tic80_get_audio_count \
  --export=tic80_get_trace_ptr \
  --export=tic80_get_trace_len \
  --export=tic80_get_trace_count \
  --export=tic80_get_state_ptr \
  --export=tic80_get_state_len \
  --export=tic80_get_state_cap \
  --export=tic80_get_pc \
  --export=tic80_get_frame_count \
  --export=tic80_get_fuel_used \
  --export=tic80_get_buttons \
  --export=tic80_get_clip_x \
  --export=tic80_get_clip_y \
  --export=tic80_get_clip_w \
  --export=tic80_get_clip_h \
  --export=tic80_get_func_count \
  --export=tic80_get_halted \
  --export=tic80_get_pending_reset \
  --export=tic80_get_frame_dirty \
  --export=tic80_get_last_error \
  --export=tic80_read_byte \
  --dep lua_subset \
  -Mroot="${HERE}/core/tic80_core.zig" \
  -Mlua_subset="${HERE}/../_shared/lua_subset.zig" \
  -femit-bin="${HERE}/core/tic80_core.wasm"

node "${HERE}/build_fixtures.mjs"
sha256sum "${HERE}/core/tic80_core.wasm" "${HERE}/beacon.tic"
