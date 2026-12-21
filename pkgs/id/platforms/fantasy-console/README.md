# Fantasy-console platform declarations

The first two platform declarations in ID, written for
[IDEA-0491](https://github.com/developing-today/code/issues/18846)
from the ID research fan-out (#18437, Tracks D and F). A platform
declaration (IDEA-0524) is the artefact pre-flight reads: signed,
versioned, forward-only, in the provider declaration format family
(`crates/id-caps/src/declaration.rs`, format version 1), naming

- the platform's **components** and their fixed caps,
- the **capability expressions it satisfies**, each marked required
  or optional (an optional requirement degrades an app; a required
  one refuses it),
- its **optional specializations**,
- its **companion processes** and their lifecycles, and
- its **performance class** for ECS-shaped workloads.

These two are filed as built-in catalogue declarations — the
host-attested degenerate case of the format, the same projection
built-in providers use — so they carry `provenance =
"host-attested-catalogue"` instead of a runtime filer's signature.

| File         | Platform | Why this one                                                                                                                                     |
| ------------ | -------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| `wasm4.toml` | WASM-4   | ID's first fantasy-console platform declaration: fixed components, fixed caps, four-player input, netplay as a declared optional specialization. |
| `chip8.toml` | CHIP-8   | The contract the existing `apps/chip8` app runs under — the second declaration, and the first with a real consumer already in the tree.          |

## The minimal profile

`minimal-profile.toml` is not a platform. It is the smallest fixed
bundle a cartridge can be written against and still run on any console
that satisfies it (IDEA-0453, #23024): a framebuffer of at most
160×160 in four colours, one to four gamepads, a four-channel tone
synth, a save slot of at most 1 KiB, and a 60 Hz step clock with no
wall clock. The host must be able to snapshot and restore the whole
machine between any two steps, which gives rewind and rollback netplay.
The profile forbids every ambient family (files, network, time,
entropy, clipboard, processes) and names the terminal fallbacks in
order: Kitty graphics, Unicode half-blocks, Braille.

The checker proves WASM-4 satisfies the profile and CHIP-8 does not,
since CHIP-8 has a keypad and a beeper rather than gamepads and a tone
synth.

## The chip8 audit

The acceptance test for `chip8.toml` is that the app runs under its
declaration with no undeclared capability use. The app's scanned
footprint, read from the tree:

- `apps/chip8/app.toml`: `purity = "pure"`, `permissions = []`.
- `apps/chip8/game/Game.roc` imports only `lib.RocJson` and
  `lib.Screen`; its model owns a 64×32 framebuffer, a 16-key keypad
  state, delay and sound timer registers, and an internal LCG
  seeded at init (no host entropy).
- Its surfaces (`program/`, `web/`, `stdio/`) are thin adapters
  over the same pure program.

That footprint is exactly the declaration's required capability
set: `display.framebuffer`, `input.keypad`, `timer.delay`,
`timer.sound`, `audio.beep`. Nothing else is declared, and the app
reaches for nothing else.

## Checking

```sh
python3 pkgs/id/platforms/fantasy-console/check_declarations.py
```

The checker parses both declarations, verifies the format fields
and each console's fixed caps (WASM-4: 160×160 / 4 colours / 64 KiB
/ 1 KiB disk / four gamepads; CHIP-8: the exact constants
`Game.roc` runs with), and re-derives the chip8 footprint from the
app's own files, failing if any used capability is undeclared or
any declared cap disagrees with the app. It then checks the minimal
profile and which declarations satisfy it. It takes no arguments;
anything on its command line is a usage error.
