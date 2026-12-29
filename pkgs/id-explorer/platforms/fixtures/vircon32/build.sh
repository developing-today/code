#!/usr/bin/env bash
# Build script for the clean-room Vircon32 Zig 0.16.0 WASM core and fixtures.
# Argument contract (#3352): takes NO arguments; any argument exits 2.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: build.sh  (takes no arguments)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

zig build-exe "${HERE}/core/vircon32_core.zig" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export-memory \
  --initial-memory=8388608 \
  --max-memory=8388608 \
  --stack 65536 \
  --export=plaza_abi_version \
  --export=v32_reset \
  --export=v32_load_program \
  --export=v32_register_texture \
  --export=v32_step_instruction \
  --export=v32_run_frame \
  --export=v32_set_input \
  --export=v32_key_down \
  --export=v32_key_up \
  --export=v32_save_state \
  --export=v32_load_state \
  --export=v32_get_fb_ptr \
  --export=v32_get_fb_len \
  --export=v32_get_ram_ptr \
  --export=v32_get_ram_len \
  --export=v32_get_rom_ptr \
  --export=v32_get_rom_cap \
  --export=v32_get_tex_ptr \
  --export=v32_get_tex_cap \
  --export=v32_get_memcard_ptr \
  --export=v32_get_memcard_len \
  --export=v32_get_regs_ptr \
  --export=v32_get_regs_len \
  --export=v32_get_state_ptr \
  --export=v32_get_state_len \
  --export=v32_get_audio_ptr \
  --export=v32_get_audio_count \
  --export=v32_get_ip \
  --export=v32_get_sp \
  --export=v32_get_bp \
  --export=v32_get_gpu_color \
  --export=v32_get_cycles \
  --export=v32_get_cycles_hi \
  --export=v32_get_frame_count \
  --export=v32_get_fuel_used \
  --export=v32_get_frame_dirty \
  --export=v32_get_halted \
  --export=v32_get_waiting \
  --export=v32_get_last_error \
  --export=v32_read_byte \
  -femit-bin="${HERE}/core/vircon32_core.wasm"

node "${HERE}/build_fixtures.mjs"
sha256sum "${HERE}/core/vircon32_core.wasm" "${HERE}/beacon.v32"
