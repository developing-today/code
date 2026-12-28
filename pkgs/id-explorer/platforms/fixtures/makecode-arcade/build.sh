#!/usr/bin/env bash
# Build script for the clean-room MakeCode Arcade (id.arcade-bundle/v1) Zig 0.16.0 WASM core and fixtures.
# Argument contract (#3352): takes NO arguments; any argument exits 2.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: build.sh  (takes no arguments)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

zig build-exe "${HERE}/core/makecode_arcade_core.zig" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export-memory \
  --initial-memory=4194304 \
  --max-memory=4194304 \
  --stack 65536 \
  --export=plaza_abi_version \
  --export=makecode_reset \
  --export=makecode_load_rom \
  --export=makecode_step_instruction \
  --export=makecode_run_frame \
  --export=makecode_composite_fb \
  --export=makecode_set_input \
  --export=makecode_key_down \
  --export=makecode_key_up \
  --export=makecode_save_state \
  --export=makecode_load_state \
  --export=makecode_get_fb_ptr \
  --export=makecode_get_fb_len \
  --export=makecode_get_fb_idx_ptr \
  --export=makecode_get_fb_idx_len \
  --export=makecode_get_rom_ptr \
  --export=makecode_get_rom_cap \
  --export=makecode_get_state_ptr \
  --export=makecode_get_state_len \
  --export=makecode_get_audio_ptr \
  --export=makecode_get_audio_count \
  --export=makecode_get_pc \
  --export=makecode_read_byte \
  --export=makecode_get_score \
  --export=makecode_get_bg_color \
  --export=makecode_get_buttons \
  --export=makecode_get_entity_count \
  --export=makecode_get_var_count \
  --export=makecode_get_rng \
  --export=makecode_get_frame_count \
  --export=makecode_get_fuel_used \
  --export=makecode_get_flags \
  --export=makecode_get_last_error \
  -femit-bin="${HERE}/core/makecode_arcade_core.wasm"

node "${HERE}/build_fixtures.mjs"
sha256sum "${HERE}/core/makecode_arcade_core.wasm" "${HERE}/sprite_dash.mkcd"
