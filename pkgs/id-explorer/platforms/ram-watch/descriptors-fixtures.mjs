/**
 * Verified Option 1 (`id.vm-watch/v1`) descriptors for bundled playable fixtures
 * covering ALL 25 cartridge-machine VMs with exact verified on-disk SHA-256 hashes.
 * Pure portable static ESM (zero `node:*`).
 */

export const FIXTURE_WATCH_DESCRIPTORS = Object.freeze([
  // 1. WASM-4
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "wasm4/counter-save",
    systemId: "wasm4",
    cartridgeId: "wasm4/counter-save",
    cartridgeSha256: "09aa27bbb7e3d14efeb9745ac10a14472134cfab4c1a4f34df92a9014a6471ee",
    extends: "pattern:persistent-slot-counter",
    params: { addr: 0, type: "u32le", metric: "presses", label: "Button Counter", maxDelta: 64 },
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "wasm4/beacon",
    systemId: "wasm4",
    cartridgeId: "wasm4/beacon",
    cartridgeSha256: "f5bfd2be3af8450a633270f98960bde11e80627fe113b26d590e7f8ccfccb560",
    fields: {
      pings: {
        domain: "text",
        source: "trace",
        regex: "beacon:ping",
        parse: "count",
      },
      startedBeacon: {
        domain: "text",
        source: "trace",
        contains: "beacon:start",
      },
    },
    boards: [
      {
        boardId: "main",
        label: "Beacon Pings",
        kind: "score",
        metric: "pings",
        sort: "desc",
        value: { ref: "pings", default: 0 },
        metrics: { startedBeacon: { ref: "startedBeacon" } },
      },
    ],
  }),

  // 2. MicroW8
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "microw8/beacon",
    systemId: "microw8",
    cartridgeId: "microw8/beacon",
    cartridgeSha256: "7d62063d7d197fbea740ac730bd5f648b87e7c0483f8ed5e1d2ea16b688a0845",
    extends: "pattern:classic-console-ram",
    params: { scoreAddr: 0x00040, scoreType: "u32le", metric: "timeMs", label: "Elapsed Time (ms)", maxDelta: 5000 },
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "microw8/beacon-wasm",
    systemId: "microw8",
    cartridgeId: "microw8/beacon-wasm",
    cartridgeSha256: "78472c84ae31fdba28db4bf595d7e332cbf6a0d9d8f6dda372c42f757a9f67bd",
    extends: "pattern:classic-console-ram",
    params: { scoreAddr: 0x00040, scoreType: "u32le", metric: "timeMs", label: "Elapsed Time (ms)", maxDelta: 5000 },
  }),

  // 3. CHIP-8 / 4. Super-CHIP / 5. XO-CHIP
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "chip8/beacon",
    systemId: "chip8",
    cartridgeId: "chip8/beacon",
    cartridgeSha256: "81d9da860d1d51311f06b6a4132780982f7f8bf9eba7b4eb793624627e2b746e",
    extends: "pattern:chip8-vreg-or-bcd",
    params: { maxScore: 255, label: "Key-5 Pings", metric: "pings" },
    fields: {
      score: { domain: "register", name: "V5" },
      loops: { domain: "register", name: "V4" },
      x: { domain: "register", name: "V0" },
    },
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "superchip/beacon-schip",
    systemId: "superchip",
    cartridgeId: "superchip/beacon-schip",
    cartridgeSha256: "36e4d1120e9b7f55fbb0353b147b93bb9da20e460115abf580b7c92c61bfb7f7",
    extends: "pattern:chip8-vreg-or-bcd",
    params: { maxScore: 255, label: "S-CHIP Loop Counter", metric: "loops" },
    fields: {
      score: { domain: "register", name: "V4" },
    },
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "xochip/beacon-xochip",
    systemId: "xochip",
    cartridgeId: "xochip/beacon-xochip",
    cartridgeSha256: "1d30a7da6e08389f544a98b8023d7b7229ddcfe9345e3ce22ccc1e13a1a26717",
    extends: "pattern:chip8-vreg-or-bcd",
    params: { maxScore: 255, label: "XO-CHIP Loop Counter", metric: "loops" },
    fields: {
      score: { domain: "register", name: "V4" },
    },
  }),

  // 6. TIC-80
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "tic80/beacon",
    systemId: "tic80",
    cartridgeId: "tic80/beacon",
    cartridgeSha256: "671c947fb2a4f6dc76c691844abd0ef315b246e925b3e08cedb3c95e1d85d2b4",
    extends: "pattern:persistent-slot-counter",
    params: { addr: 0, type: "i32le", metric: "pings", label: "TIC-80 Beacon Pings", maxDelta: 64 },
    fields: {
      pingsVar: { domain: "variable", name: "pings", optional: true },
      tracePings: { domain: "text", source: "trace", regex: "tic80:beacon:ping", parse: "count", optional: true },
    },
  }),

  // 7. PICO-8
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pico8/beacon",
    systemId: "pico8",
    cartridgeId: "pico8/beacon",
    cartridgeSha256: "029f725e0889f1cba4438e7fc3365847fc9b1ec1aa14ce2be4fb5abb76fe3871",
    extends: "pattern:persistent-slot-counter",
    params: { addr: 0, type: "i32le", metric: "pings", label: "PICO-8 Beacon Pings", maxDelta: 64 },
    fields: {
      pingsVar: { domain: "variable", name: "pings", optional: true },
      tracePings: { domain: "text", source: "trace", regex: "pico8:beacon:ping", parse: "count", optional: true },
    },
  }),

  // 8. LIKO-12
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "liko12/scout",
    systemId: "liko12",
    cartridgeId: "liko12/scout",
    cartridgeSha256: "97af0c7dc390e0899dc3bc44a636c3ddeda62f6dc5ffd644f543b2f5f63f16d3",
    extends: "pattern:persistent-slot-counter",
    params: { addr: 0, type: "u8", metric: "pings", label: "LIKO-12 Scout Pings", maxDelta: 64 },
    fields: {
      pingsVar: { domain: "variable", name: "pings", optional: true },
    },
  }),

  // 9. Pyxel
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pyxel/beacon",
    systemId: "pyxel",
    cartridgeId: "pyxel/beacon",
    cartridgeSha256: "0a23562e75732976dfecff05e3ba95894b6bfa2e30e7690b04e039f17c27ccb3",
    extends: "pattern:persistent-slot-counter",
    params: { addr: 0, type: "u8", metric: "pings", label: "Pyxel Beacon Pings", maxDelta: 64 },
    fields: {
      selfPings: { domain: "variable", name: "self.pings", optional: true },
    },
  }),

  // 10. LowRes NX
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "lowres-nx/starbox",
    systemId: "lowres-nx",
    cartridgeId: "lowres-nx/starbox",
    cartridgeSha256: "481dfc573671e580f00f2e3141ccb0c10869c612f8b87ffdd23a61f7f1542375",
    extends: "pattern:persistent-slot-counter",
    params: { addr: 0, type: "u8", metric: "pings", label: "Starbox Pings", maxDelta: 64 },
    fields: {
      pingsVar: { domain: "variable", name: "PINGS", optional: true },
    },
  }),

  // 11. Uxn
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "uxn/beacon",
    systemId: "uxn",
    cartridgeId: "uxn/beacon",
    cartridgeSha256: "f5beef74c1d68c8cc460bed4cec7a784a82852f4221382535096e31a9c1092f6",
    extends: "pattern:classic-console-ram",
    params: { scoreAddr: 0x04, scoreType: "u8", metric: "frames", label: "Uxn Beacon Frames", maxDelta: 64 },
    fields: {
      x: { domain: "ram", addr: 0x00, type: "u16be" },
      y: { domain: "ram", addr: 0x02, type: "u16be" },
    },
  }),

  // 12. Vircon32
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "vircon32/beacon",
    systemId: "vircon32",
    cartridgeId: "vircon32/beacon",
    cartridgeSha256: "10d3222d134f5d0ff5115e744e4d2e6da895ba783b4bbe2a479b3e059e5a084f",
    extends: "pattern:persistent-slot-counter",
    params: { addr: 0, type: "u32le", metric: "frames", label: "Vircon32 Beacon Frames", maxDelta: 64 },
    fields: {
      x: { domain: "storage", addr: 4, type: "u32le" },
      y: { domain: "storage", addr: 8, type: "u32le" },
    },
  }),

  // 13. ZZT
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "zzt/beacon-hall",
    systemId: "zzt",
    cartridgeId: "zzt/beacon_hall",
    cartridgeSha256: "def791c8ee2603265935c9e1234d6b57d13ba970ae300906fd491f695ae7ecea",
    extends: "pattern:zzt-world-standard",
  }),

  // 14. MakeCode Arcade
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "makecode-arcade/sprite-dash",
    systemId: "makecode-arcade",
    cartridgeId: "makecode-arcade/sprite_dash",
    cartridgeSha256: "dcf65928715da3eaaba1762b31d24fcd8442dd39850526b7e466ea8f04366a14",
    extends: "pattern:makecode-info-score",
    fields: {
      speed: { domain: "variable", name: "speed", optional: true },
    },
  }),

  // 15. Z-Machine (beacon.z3 & beacon.z5 use text milestones, NOT globalsAddr+2)
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "zmachine/beacon-z3",
    systemId: "zmachine",
    cartridgeId: "zmachine/beacon",
    cartridgeSha256: "db8c6c64b30be7fc3c9b0882cba6827a7c12710816e8df29e7ba8e9e3ffb6e65",
    fields: {
      tookLantern: { domain: "text", source: "output", contains: "Taken: brass lantern." },
      litBeacon: { domain: "text", source: "output", contains: "You light the beacon" },
      halted: { domain: "register", name: "halted" },
      milestoneScore: {
        expr: {
          op: "add",
          args: [
            { op: "if", cond: { ref: "tookLantern" }, then: 50, else: 0 },
            { op: "if", cond: { ref: "litBeacon" }, then: 50, else: 0 },
          ],
        },
      },
    },
    boards: [
      {
        boardId: "main",
        label: "Beacon Milestones",
        kind: "score",
        metric: "points",
        sort: "desc",
        value: { ref: "milestoneScore" },
        metrics: {
          tookLantern: { ref: "tookLantern" },
          litBeacon: { ref: "litBeacon" },
        },
      },
    ],
    lifecycle: {
      terminalWhen: {
        op: "or",
        args: [{ flag: "halted", eq: true }, { ref: "litBeacon" }],
      },
    },
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "zmachine/beacon-z5",
    systemId: "zmachine",
    cartridgeId: "zmachine/beacon-z5",
    cartridgeSha256: "f592752e5a55d25246f295edd7848562e318e892d4858009842643565ce29bab",
    extends: "zmachine/beacon-z3",
  }),

  // 16. Glulx
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "glulx/beacon-ulx",
    systemId: "glulx",
    cartridgeId: "glulx/beacon",
    cartridgeSha256: "0595a66550a750282f416ccc4838e3a5abd316c3a546ae4609bde2a2cb69fdc8",
    fields: {
      tookLantern: { domain: "text", source: "output", contains: "Taken: lantern." },
      sweptBeacon: { domain: "text", source: "output", contains: "You sweep the beacon across the bay." },
      halted: { domain: "register", name: "halted" },
      milestoneScore: {
        expr: {
          op: "add",
          args: [
            { op: "if", cond: { ref: "tookLantern" }, then: 50, else: 0 },
            { op: "if", cond: { ref: "sweptBeacon" }, then: 50, else: 0 },
          ],
        },
      },
    },
    boards: [
      {
        boardId: "main",
        label: "Glulx Beacon Milestones",
        kind: "score",
        metric: "points",
        sort: "desc",
        value: { ref: "milestoneScore" },
        metrics: {
          tookLantern: { ref: "tookLantern" },
          sweptBeacon: { ref: "sweptBeacon" },
        },
      },
    ],
    lifecycle: {
      terminalWhen: {
        op: "or",
        args: [{ flag: "halted", eq: true }, { ref: "sweptBeacon" }],
      },
    },
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "glulx/beacon-gblorb",
    systemId: "glulx",
    cartridgeId: "glulx/beacon-gblorb",
    cartridgeSha256: "7decd6d5724b513335c17daf6a055a8ea6657e28e5411730928387d0fb3f89bd",
    extends: "glulx/beacon-ulx",
  }),

  // 17. NES
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "nes/homebrew",
    systemId: "nes",
    cartridgeId: "nes/homebrew",
    cartridgeSha256: "15e99f4765d4c7653c77dfc231ac5e8ecfa192aff5a6d308229fb498b9042bf7",
    extends: "pattern:persistent-slot-counter",
    params: { addr: 0, type: "u16le", metric: "presses", label: "NES A-Press Counter", maxDelta: 64 },
    fields: {
      zpFrame: { domain: "ram", region: "wram", addr: 0x0003, type: "u8", optional: true },
    },
  }),

  // 18. Game Boy / 19. Game Boy Color (0xA000 returns open-bus 0xFFFF before boot enables MBC SRAM)
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "gb/homebrew",
    systemId: "gb",
    cartridgeId: "gb/homebrew",
    cartridgeSha256: "78b7f0cf3159d52e51a755544690bdcf0b3c340cb4323e7dcb86275cfa522ce1",
    extends: "pattern:classic-console-ram",
    params: { scoreAddr: 0xa000, scoreType: "u16le", metric: "presses", label: "GB A-Press Counter", maxDelta: 64 },
    lifecycle: {
      startWhen: { op: "lt", left: { ref: "score" }, right: 0xffff },
    },
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "gbc/homebrew",
    systemId: "gbc",
    cartridgeId: "gbc/homebrew",
    cartridgeSha256: "8b4f0beb2d42b444937f075999914579cd7ea4bd137f233d40b23d3989401978",
    extends: "pattern:classic-console-ram",
    params: { scoreAddr: 0xa000, scoreType: "u16le", metric: "presses", label: "GBC A-Press Counter", maxDelta: 64 },
    lifecycle: {
      startWhen: { op: "lt", left: { ref: "score" }, right: 0xffff },
    },
  }),

  // 20. GBA
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "gba/homebrew",
    systemId: "gba",
    cartridgeId: "gba/homebrew",
    cartridgeSha256: "1b6aa4ba5f63b87ff2fd122293ec3507fe00a658c6b8e49ab5e0b54650626c74",
    extends: "pattern:persistent-slot-counter",
    params: { addr: 2, type: "u8", metric: "presses", label: "GBA A-Press Counter", maxDelta: 64 },
    fields: {
      iwramFrame: { domain: "ram", region: "iwram", addr: 0x011c, type: "u32le", optional: true },
    },
  }),

  // 21. DOS
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "dos/homebrew",
    systemId: "dos",
    cartridgeId: "dos/homebrew",
    cartridgeSha256: "a446fe06835fe1e9f2f33b0cc542d370f64807aa0046ea30e3cce3fc385e9f1d",
    extends: "pattern:classic-console-ram",
    params: { scoreAddr: 0x10300, scoreType: "u16le", metric: "frames", label: "DOS Frame Counter", maxDelta: 64 },
  }),

  // 22. SNES (.sfc & .smc)
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "snes/homebrew",
    systemId: "snes",
    cartridgeId: "snes/homebrew",
    cartridgeSha256: "6c1a3c26cc11972f3a67e82421fa1e23fd19c9806cd89f475706f773959d9d63",
    extends: "pattern:persistent-slot-counter",
    params: { addr: 0, type: "u8", metric: "writes", label: "SNES SRAM Counter", maxDelta: 64 },
    fields: {
      wramFrames: { domain: "ram", addr: 0x0000, type: "u16le", optional: true },
    },
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "snes/homebrew-smc",
    systemId: "snes",
    cartridgeId: "snes/homebrew-smc",
    cartridgeSha256: "cd0e9a45a272721658d4d5ff81427b9367e8be03dfebfe6c9dd0c88736ee5340",
    extends: "snes/homebrew",
  }),

  // 23. Genesis
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "genesis/homebrew",
    systemId: "genesis",
    cartridgeId: "genesis/homebrew-genesis",
    cartridgeSha256: "f627a734d33f7efebf22b0d5fad900ff554c5fb6c787f0675ddf555d995ada93",
    extends: "pattern:classic-console-ram",
    params: { scoreAddr: 0x0000, scoreType: "u32be", metric: "frames", label: "Genesis Frame Counter", maxDelta: 64 },
  }),

  // 24. PSX
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "psx/homebrew",
    systemId: "psx",
    cartridgeId: "psx/homebrew",
    cartridgeSha256: "3c0e74378b22ffe78d6aa6ae5b619e76a818374f5a0ce1aca91ebef0ab2c6214",
    extends: "pattern:classic-console-ram",
    params: { scoreAddr: 0x20000, scoreType: "u32le", metric: "frames", label: "PSX Frame Counter", maxDelta: 64 },
  }),

  // 25. N64
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "n64/homebrew",
    systemId: "n64",
    cartridgeId: "n64/homebrew",
    cartridgeSha256: "eae5eb86d6dc7d2a6a0c6c33854599f8fa5447c8beaea3834e528edc6541d099",
    extends: "pattern:classic-console-ram",
    params: { scoreAddr: 0x10000, scoreType: "u32be", metric: "frames", label: "N64 Frame Counter", maxDelta: 64 },
  }),
]);
