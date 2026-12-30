#!/usr/bin/env bash
# Build script for the clean-room PICO-8 Lua-subset Zig 0.16.0 WASM core and fixtures.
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
  --export=pico8_reset \
  --export=pico8_load_rom \
  --export=pico8_run_frame \
  --export=pico8_step \
  --export=pico8_set_buttons \
  --export=pico8_set_input \
  --export=pico8_render_rgba \
  --export=pico8_save_state \
  --export=pico8_load_state \
  --export=pico8_get_fb_ptr \
  --export=pico8_get_fb_len \
  --export=pico8_get_rom_ptr \
  --export=pico8_get_rom_cap \
  --export=pico8_get_ram_ptr \
  --export=pico8_get_ram_len \
  --export=pico8_get_cartdata_ptr \
  --export=pico8_get_audio_ptr \
  --export=pico8_get_audio_count \
  --export=pico8_get_trace_ptr \
  --export=pico8_get_trace_len \
  --export=pico8_get_trace_count \
  --export=pico8_get_state_ptr \
  --export=pico8_get_state_len \
  --export=pico8_get_state_cap \
  --export=pico8_get_pc \
  --export=pico8_get_frame_count \
  --export=pico8_get_fuel_used \
  --export=pico8_get_buttons \
  --export=pico8_get_draw_color \
  --export=pico8_get_cam_x \
  --export=pico8_get_cam_y \
  --export=pico8_get_target_hz \
  --export=pico8_get_func_count \
  --export=pico8_get_halted \
  --export=pico8_get_frame_dirty \
  --export=pico8_get_last_error \
  --export=pico8_read_byte \
  --dep lua_subset \
  -Mroot="${HERE}/core/pico8_core.zig" \
  -Mlua_subset="${HERE}/../_shared/lua_subset.zig" \
  -femit-bin="${HERE}/core/pico8_core.wasm"

node "${HERE}/build_fixtures.mjs"
sha256sum "${HERE}/core/pico8_core.wasm" "${HERE}/beacon.p8"
