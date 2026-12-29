#!/usr/bin/env bash
# Build script for the clean-room ZZT-OOP Zig 0.16.0 WASM core and fixtures.
# Argument contract (#3352): takes NO arguments; any argument exits 2.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: build.sh  (takes no arguments)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

zig build-exe "${HERE}/core/zzt_core.zig" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export-memory \
  --initial-memory=8388608 \
  --max-memory=8388608 \
  --stack 65536 \
  --export=plaza_abi_version \
  --export=zzt_reset \
  --export=zzt_load_rom \
  --export=zzt_set_input \
  --export=zzt_run_frame \
  --export=zzt_step \
  --export=zzt_render_fb \
  --export=zzt_build_screen \
  --export=zzt_save_state \
  --export=zzt_load_state \
  --export=zzt_get_rom_ptr \
  --export=zzt_get_rom_cap \
  --export=zzt_get_fb_ptr \
  --export=zzt_get_fb_len \
  --export=zzt_get_state_ptr \
  --export=zzt_get_state_len \
  --export=zzt_get_screen_chars_ptr \
  --export=zzt_get_screen_colors_ptr \
  --export=zzt_get_audio_ptr \
  --export=zzt_get_audio_count \
  --export=zzt_get_pc \
  --export=zzt_get_board_count \
  --export=zzt_get_health \
  --export=zzt_get_ammo \
  --export=zzt_get_gems \
  --export=zzt_get_torches \
  --export=zzt_get_score \
  --export=zzt_get_rng \
  --export=zzt_get_tick \
  --export=zzt_get_frame_count \
  --export=zzt_get_fuel_used \
  --export=zzt_get_halted \
  --export=zzt_get_frame_dirty \
  --export=zzt_get_last_error \
  --export=zzt_get_is_dark \
  --export=zzt_get_player_x \
  --export=zzt_get_player_y \
  --export=zzt_get_keys_mask \
  --export=zzt_get_world_name_ptr \
  --export=zzt_get_world_name_len \
  --export=zzt_get_board_name_ptr \
  --export=zzt_get_board_name_len \
  --export=zzt_get_flag_count \
  --export=zzt_get_flag_ptr \
  --export=zzt_get_flag_len \
  --export=zzt_get_dialog_count \
  --export=zzt_get_dialog_ptr \
  --export=zzt_get_dialog_len \
  --export=zzt_read_byte \
  -femit-bin="${HERE}/core/zzt_core.wasm"

node "${HERE}/build_fixtures.mjs"
sha256sum "${HERE}/core/zzt_core.wasm" "${HERE}/beacon_hall.zzt"
