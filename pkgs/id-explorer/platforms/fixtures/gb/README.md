# Game Boy (DMG) & Game Boy Color (CGB) Clean-Room Core & Fixtures (`#31717`)

- **Core:** `core/gb_core.zig` compiled with Zig `0.16.0` to strictly import-free `wasm32-freestanding` WebAssembly (`core/gb_core.wasm`).
- **License:** Clean-room MIT matching repository `NOTICE`. Zero vendored third-party code. See `pkgs/id-explorer/platforms/notices/gb.json` for the M0 audit reference (`LIJI32/SameBoy` @ `ea667ad79aa28409f034b1fd6da7304e1844750d`, Expat/MIT excluding BOTH `iOS/` and `HexFiend/`).
- **Firmware-free boot:** Initializes Pan Docs post-boot CPU and IO registers directly. Zero proprietary Nintendo boot ROM bytes and zero trademarked header logo bitmap bytes (`0x0104..0x0133` are zeroed; Pan Docs complement checksum covers `0x0134..0x014C`).
- **Profiles (immutable):**
  - `gb` / `dmg-homebrew`: rejects CGB-only (`0x0143 = 0xC0`) ROMs and `gbc` snapshots.
  - `gbc` / `cgb-homebrew`: accepts CGB-only (`0xC0`), CGB-enhanced (`0x80`), and DMG-only (`0x00`) ROMs (DMG-only carts run explicitly with `cgbMode: "dmg-compat"` palettes); rejects `gb` snapshots.
- **Reproducible build (`#3352` zero-arg contract):**

```bash
bash pkgs/id-explorer/platforms/fixtures/gb/build.sh
```

Passing any CLI argument exits with status `2`.
