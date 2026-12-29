#!/usr/bin/env bash
# Build script for the clean-room Pyxel Python-subset + ZIP/DEFLATE Zig 0.16.0 WASM core and fixtures.
# Argument contract (#3352): takes NO arguments; any argument exits 2.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: build.sh  (takes no arguments)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

zig build-exe "${HERE}/core/pyxel_core.zig" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export-memory \
  --initial-memory=16777216 \
  --max-memory=16777216 \
  --stack 65536 \
  --export=plaza_abi_version \
  --export=pyxel_reset \
  --export=pyxel_load_rom \
  --export=pyxel_run_frame \
  --export=pyxel_step \
  --export=pyxel_clear_keys \
  --export=pyxel_set_key \
  --export=pyxel_set_input \
  --export=pyxel_render_rgba \
  --export=pyxel_get_fb_ptr \
  --export=pyxel_get_fb_len \
  --export=pyxel_get_fb_idx_ptr \
  --export=pyxel_get_width \
  --export=pyxel_get_height \
  --export=pyxel_get_rom_ptr \
  --export=pyxel_get_rom_cap \
  --export=pyxel_get_storage_ptr \
  --export=pyxel_get_storage_len \
  --export=pyxel_get_audio_ptr \
  --export=pyxel_get_audio_count \
  --export=pyxel_get_state_ptr \
  --export=pyxel_get_state_cap \
  --export=pyxel_get_state_len \
  --export=pyxel_save_state \
  --export=pyxel_load_state \
  --export=pyxel_export_registry \
  --export=pyxel_get_pc \
  --export=pyxel_get_frame_count \
  --export=pyxel_get_fuel_used \
  --export=pyxel_get_rng_state \
  --export=pyxel_get_global_count \
  --export=pyxel_get_halted \
  --export=pyxel_get_frame_dirty \
  --export=pyxel_clear_frame_dirty \
  --export=pyxel_get_last_error \
  --export=pyxel_read_byte \
  -femit-bin="${HERE}/core/pyxel_core.wasm"

node "${HERE}/build_fixtures.mjs"
sha256sum "${HERE}/core/pyxel_core.wasm" "${HERE}/beacon.pyxapp"
