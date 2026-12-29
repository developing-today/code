# Sega Genesis / Mega Drive Clean-Room Core & Fixtures

Clean-room MIT Motorola 68000 + VDP (320×224 RGBA8888) + Joypad 1 emulator compiled from Zig 0.16.0 to import-free `wasm32-freestanding` WebAssembly, plus deterministic homebrew `.md`/`.gen` ROM fixtures and negative security fixtures.

In this directory lowercase `.md` filenames are binary Mega Drive ROMs,
including the deliberately invalid test inputs. Keep the lowercase naming
convention so Git and treefmt preserve the bytes. Use uppercase names
such as `README.md` for Markdown documents.

## Rebuild

```bash
bash pkgs/id-explorer/platforms/fixtures/genesis/build.sh
```
