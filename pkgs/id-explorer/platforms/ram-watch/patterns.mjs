/**
 * Reusable Option 1 (`id.vm-watch/v1`) pattern families.
 * Pure portable static ESM (Node, Browser, Cloudflare Workers `workerd` — zero `node:*`).
 *
 * Includes canonical reusable pattern families (plus engine-convention `autoMatchSystem` patterns):
 *  1. `pattern:zmachine-v3-standard` (auto-matches Z-Machine stories)
 *  2. `pattern:zzt-world-standard` (auto-matches all ZZT worlds)
 *  3. `pattern:makecode-info-score` (auto-matches all MakeCode Arcade bundles)
 *  4. `pattern:persistent-slot-counter`
 *  5. `pattern:fantasy-var-hud`
 *  6. `pattern:chip8-vreg-or-bcd`
 *  7. `pattern:classic-console-ram`
 *  8. `pattern:racing-time-trial`
 *  9. `pattern:platformer-kda-combat`
 * 10. `pattern:glulx-score-hud` (auto-matches Glulx IF stories via text output)
 * 11. `pattern:tic80-var-hud` (auto-matches TIC-80 carts via multi-alias variables)
 * 12. `pattern:liko12-var-hud` (auto-matches LIKO-12 carts via multi-alias variables)
 * 13. `pattern:pyxel-var-hud` (auto-matches Pyxel carts via multi-alias variables)
 * 14. `pattern:lowres-nx-var-hud` (auto-matches LowRes NX carts via BASIC variables)
 * 15. `pattern:dos-vga-text-hud` (DOS 80x25 VGA text-mode VRAM HUD; SHA-pinned, non-autoMatch)
 * 16. `pattern:uxn-varvara-zp-watch` (Uxn Varvara zero-page counter + halted flag; SHA-pinned, non-autoMatch)
 */

export const BUILTIN_WATCH_PATTERNS = Object.freeze([
  // 1. Standard Z-Machine v3 story layout (Zork I/II/III, Infocom v3 stories)
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pattern:zmachine-v3-standard",
    label: "Z-Machine v3 Standard Score & Moves",
    systemId: "zmachine",
    autoMatchSystem: true,
    params: {
      maxScore: 350,
      maxScoreDelta: 100,
    },
    fields: {
      room: {
        domain: "ram",
        addr: { op: "add", args: [{ reg: "globalsAddr" }, 0] },
        type: "u16be",
      },
      score: {
        domain: "ram",
        addr: { op: "add", args: [{ reg: "globalsAddr" }, 2] },
        type: "i16be",
      },
      moves: {
        domain: "ram",
        addr: { op: "add", args: [{ reg: "globalsAddr" }, 4] },
        type: "u16be",
      },
      halted: {
        domain: "register",
        name: "halted",
      },
    },
    boards: [
      {
        boardId: "main",
        label: "High Score",
        kind: "score",
        metric: "points",
        sort: "desc",
        value: { ref: "score" },
        tieBreakers: [{ metric: "moves", sort: "asc", value: { ref: "moves" } }],
        metrics: {
          score: { ref: "score" },
          moves: { ref: "moves" },
          room: { ref: "room" },
        },
      },
      {
        boardId: "min-moves-win",
        label: "Fewest Moves (Max Score)",
        kind: "speedrun",
        metric: "moves",
        sort: "asc",
        value: { ref: "moves" },
        eligibleWhen: {
          op: "gte",
          left: { ref: "score" },
          right: { param: "maxScore", default: 350 },
        },
        metrics: {
          score: { ref: "score" },
          moves: { ref: "moves" },
        },
      },
    ],
    lifecycle: {
      startWhen: { op: "gt", left: { ref: "moves" }, right: 0 },
      levelKey: { ref: "room" },
      terminalWhen: {
        op: "or",
        args: [
          { flag: "halted", eq: true },
          { op: "gte", left: { ref: "score" }, right: { param: "maxScore", default: 350 } },
        ],
      },
    },
    invariants: [
      { kind: "monotonic", ref: "moves", direction: "non_decreasing" },
      { kind: "deltaMax", ref: "score", maxDelta: { param: "maxScoreDelta", default: 100 } },
    ],
  }),

  // 2. ZZT universal world-header registers (auto-matches ALL ZZT worlds!)
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pattern:zzt-world-standard",
    label: "ZZT Standard World Score, Gems & Boards",
    systemId: "zzt",
    autoMatchSystem: true,
    fields: {
      score: { domain: "register", name: "score" },
      health: { domain: "register", name: "health" },
      gems: { domain: "register", name: "gems" },
      ammo: { domain: "register", name: "ammo" },
      torches: { domain: "register", name: "torches" },
      boardIndex: { domain: "register", name: "boardIndex" },
      boardCount: { domain: "register", name: "boardCount" },
    },
    boards: [
      {
        boardId: "main",
        label: "High Score",
        kind: "score",
        metric: "points",
        sort: "desc",
        value: { ref: "score" },
        tieBreakers: [
          { metric: "gems", sort: "desc", value: { ref: "gems" } },
          { metric: "health", sort: "desc", value: { ref: "health" } },
        ],
        metrics: {
          gems: { ref: "gems" },
          health: { ref: "health" },
          boardIndex: { ref: "boardIndex" },
          boardCount: { ref: "boardCount" },
        },
      },
      {
        boardId: "gems",
        label: "Most Gems",
        kind: "score",
        metric: "gems",
        sort: "desc",
        value: { ref: "gems" },
        metrics: {
          score: { ref: "score" },
          health: { ref: "health" },
        },
      },
    ],
    lifecycle: {
      levelKey: { ref: "boardIndex" },
      terminalWhen: { op: "lte", left: { ref: "health" }, right: 0 },
    },
    invariants: [
      { kind: "range", ref: "score", min: 0, max: 32767 },
    ],
  }),

  // 3. MakeCode Arcade universal info.score() register (auto-matches ALL .mkcd bundles!)
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pattern:makecode-info-score",
    label: "MakeCode Arcade Info Score",
    systemId: "makecode-arcade",
    autoMatchSystem: true,
    fields: {
      score: { domain: "register", name: "score" },
      halted: { domain: "register", name: "halted" },
    },
    boards: [
      {
        boardId: "main",
        label: "High Score",
        kind: "score",
        metric: "points",
        sort: "desc",
        value: { ref: "score" },
        metrics: {
          timeMs: { op: "frameTimeMs" },
        },
      },
    ],
    lifecycle: {
      terminalWhen: { flag: "halted", eq: true },
    },
    invariants: [
      { kind: "deltaMax", ref: "score", maxDelta: 10000 },
    ],
  }),

  // 4. Persistent storage slot counter (WASM-4 disk, PICO-8 cartdata, TIC-80 pmem, SRAM, etc.)
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pattern:persistent-slot-counter",
    label: "Persistent Storage Counter",
    systemId: "*",
    systemIds: [
      "wasm4",
      "pico8",
      "tic80",
      "liko12",
      "pyxel",
      "lowres-nx",
      "vircon32",
      "nes",
      "gb",
      "gbc",
      "gba",
      "snes",
      "genesis",
      "n64",
      "psx",
    ],
    params: {
      addr: 0,
      type: "u32le",
      metric: "points",
      label: "High Score",
      maxDelta: 1000,
    },
    fields: {
      counter: {
        domain: "storage",
        addr: { param: "addr", default: 0 },
        type: { param: "type", default: "u32le" },
      },
    },
    boards: [
      {
        boardId: "main",
        label: { param: "label", default: "High Score" },
        kind: "score",
        metric: { param: "metric", default: "points" },
        sort: "desc",
        value: { ref: "counter" },
        metrics: {
          timeMs: { op: "frameTimeMs" },
        },
      },
    ],
    invariants: [
      { kind: "range", ref: "counter", min: 0 },
      { kind: "deltaMax", ref: "counter", maxDelta: { param: "maxDelta", default: 1000 } },
    ],
  }),

  // 5. Fantasy console variable HUD (PICO-8, TIC-80, LIKO-12, Pyxel, LowRes NX, MakeCode)
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pattern:fantasy-var-hud",
    label: "Fantasy Console Variable HUD",
    systemId: "*",
    systemIds: [
      "pico8",
      "tic80",
      "liko12",
      "pyxel",
      "lowres-nx",
      "makecode-arcade",
    ],
    params: {
      scoreVar: "score",
      levelVar: "level",
      livesVar: "lives",
      metric: "points",
      label: "High Score",
    },
    fields: {
      score: {
        domain: "variable",
        name: { param: "scoreVar", default: "score" },
        default: 0,
      },
      level: {
        domain: "variable",
        name: { param: "levelVar", default: "level" },
        optional: true,
      },
      lives: {
        domain: "variable",
        name: { param: "livesVar", default: "lives" },
        optional: true,
      },
    },
    boards: [
      {
        boardId: "main",
        label: { param: "label", default: "High Score" },
        kind: "score",
        metric: { param: "metric", default: "points" },
        sort: "desc",
        value: { ref: "score" },
        metrics: {
          level: { ref: "level" },
          lives: { ref: "lives" },
          timeMs: { op: "frameTimeMs" },
        },
      },
    ],
    lifecycle: {
      levelKey: { ref: "level" },
    },
  }),

  // 6. CHIP-8 / S-CHIP / XO-CHIP unpacked-BCD (FX33) or V-register score
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pattern:chip8-vreg-or-bcd",
    label: "CHIP-8 FX33 BCD or V-Register Score",
    systemId: "*",
    systemIds: ["chip8", "superchip", "xochip"],
    params: {
      bcdAddr: 0x04ea,
      bcdBytes: 3,
      maxScore: 999,
      label: "High Score",
      metric: "points",
    },
    fields: {
      score: {
        domain: "ram",
        addr: { param: "bcdAddr", default: 0x04ea },
        type: "bcd_unpacked_be",
        bytes: { param: "bcdBytes", default: 3 },
      },
    },
    boards: [
      {
        boardId: "main",
        label: { param: "label", default: "High Score" },
        kind: "score",
        metric: { param: "metric", default: "points" },
        sort: "desc",
        value: { ref: "score" },
        metrics: {
          timeMs: { op: "frameTimeMs" },
        },
      },
    ],
    invariants: [
      { kind: "range", ref: "score", min: 0, max: { param: "maxScore", default: 999 } },
    ],
  }),

  // 7. Classic console RAM scalar watcher
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pattern:classic-console-ram",
    label: "Classic Console RAM Score",
    systemId: "*",
    systemIds: [
      "nes",
      "gb",
      "gbc",
      "gba",
      "snes",
      "genesis",
      "dos",
      "psx",
      "n64",
      "uxn",
      "microw8",
      "wasm4",
      "vircon32",
    ],
    params: {
      scoreAddr: 0,
      scoreType: "u16le",
      region: "",
      metric: "points",
      label: "High Score",
      maxDelta: 50000,
    },
    fields: {
      score: {
        domain: "ram",
        region: { param: "region", default: "" },
        addr: { param: "scoreAddr", default: 0 },
        type: { param: "scoreType", default: "u16le" },
      },
    },
    boards: [
      {
        boardId: "main",
        label: { param: "label", default: "High Score" },
        kind: "score",
        metric: { param: "metric", default: "points" },
        sort: "desc",
        value: { ref: "score" },
        metrics: {
          timeMs: { op: "frameTimeMs" },
        },
      },
    ],
    invariants: [
      { kind: "deltaMax", ref: "score", maxDelta: { param: "maxDelta", default: 50000 } },
    ],
  }),

  // 8. Racing / Time-Trial multi-board ASC pattern (laps, splitsMs, bestLapMs, totalTimeMs)
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pattern:racing-time-trial",
    label: "Racing Time Trial & Best Lap",
    systemId: "*",
    params: {
      lapAddr: 0,
      lapType: "u8",
      totalLaps: 3,
      timeAddr: 4,
      timeType: "u32le",
      useFrameTime: true,
      trackId: "track-1",
    },
    fields: {
      laps: {
        domain: "ram",
        addr: { param: "lapAddr", default: 0 },
        type: { param: "lapType", default: "u8" },
      },
      ramTimeMs: {
        domain: "ram",
        addr: { param: "timeAddr", default: 4 },
        type: { param: "timeType", default: "u32le" },
        optional: true,
      },
      totalTimeMs: {
        expr: {
          op: "if",
          cond: { param: "useFrameTime", default: true },
          then: { op: "frameTimeMs" },
          else: { ref: "ramTimeMs", default: 0 },
        },
      },
      finished: {
        expr: {
          op: "gte",
          left: { ref: "laps", default: 0 },
          right: { param: "totalLaps", default: 3 },
        },
      },
    },
    boards: [
      {
        boardId: "time-trial",
        label: "Time Trial",
        kind: "time_trial",
        metric: "timeMs",
        sort: "asc",
        value: { ref: "totalTimeMs" },
        eligibleWhen: { ref: "finished" },
        metrics: {
          trackId: { param: "trackId", default: "track-1" },
          laps: { ref: "laps" },
          totalLaps: { param: "totalLaps", default: 3 },
          bestLapMs: { reg: "__bestLapMs" },
          totalTimeMs: { ref: "totalTimeMs" },
        },
      },
      {
        boardId: "best-lap",
        label: "Best Lap",
        kind: "lap_time",
        metric: "bestLapMs",
        sort: "asc",
        value: { reg: "__bestLapMs" },
        eligibleWhen: { op: "gt", left: { reg: "__lapsCompleted", default: 0 }, right: 0 },
        metrics: {
          trackId: { param: "trackId", default: "track-1" },
          laps: { ref: "laps" },
          bestLapMs: { reg: "__bestLapMs" },
        },
      },
    ],
    lifecycle: {
      startWhen: { op: "gte", left: { ref: "laps", default: 0 }, right: 1 },
      lapKey: { ref: "laps" },
      terminalWhen: { ref: "finished" },
    },
    invariants: [
      { kind: "monotonic", ref: "laps", direction: "non_decreasing" },
      { kind: "monotonic", ref: "totalTimeMs", direction: "non_decreasing" },
    ],
  }),

  // 9. Platformer + Combat KDA / Win-Loss multi-board pattern
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pattern:platformer-kda-combat",
    label: "Platformer Progression & Combat KDA",
    systemId: "*",
    params: {
      totalLevels: 10,
      maxScoreDelta: 5000,
    },
    fields: {
      score: { domain: "variable", name: "score", default: 0, optional: true },
      level: { domain: "variable", name: "level", default: 1, optional: true },
      coins: { domain: "variable", name: "coins", default: 0, optional: true },
      deaths: { domain: "variable", name: "deaths", default: 0, optional: true },
      kills: { domain: "variable", name: "kills", default: 0, optional: true },
      assists: { domain: "variable", name: "assists", default: 0, optional: true },
      wins: { domain: "variable", name: "wins", default: 0, optional: true },
      losses: { domain: "variable", name: "losses", default: 0, optional: true },
      draws: { domain: "variable", name: "draws", default: 0, optional: true },
      completionPct: {
        expr: {
          op: "clamp",
          value: {
            op: "div",
            left: { op: "mul", args: [{ ref: "level", default: 0 }, 100] },
            right: { param: "totalLevels", default: 10 },
            floor: true,
          },
          min: 0,
          max: 100,
        },
      },
    },
    combat: {
      wins: { ref: "wins", default: 0 },
      losses: { ref: "losses", default: 0 },
      draws: { ref: "draws", default: 0 },
      kills: { ref: "kills", default: 0 },
      deaths: { ref: "deaths", default: 0 },
      assists: { ref: "assists", default: 0 },
    },
    boards: [
      {
        boardId: "main",
        label: "High Score",
        kind: "score",
        metric: "points",
        sort: "desc",
        value: { ref: "score" },
        metrics: {
          level: { ref: "level" },
          completionPct: { ref: "completionPct" },
          coins: { ref: "coins" },
          deaths: { ref: "deaths" },
          timeMs: { op: "frameTimeMs" },
        },
      },
      {
        boardId: "speedrun",
        label: "Any% Completion Speedrun",
        kind: "speedrun",
        metric: "timeMs",
        sort: "asc",
        value: { op: "frameTimeMs" },
        eligibleWhen: { op: "gte", left: { ref: "completionPct", default: 0 }, right: 100 },
        metrics: {
          level: { ref: "level" },
          completionPct: { ref: "completionPct" },
          deaths: { ref: "deaths" },
        },
      },
      {
        boardId: "kda",
        label: "Combat KDA",
        kind: "kda",
        metric: "kda",
        sort: "desc",
        value: {
          op: "kda",
          kills: { ref: "kills", default: 0 },
          deaths: { ref: "deaths", default: 0 },
          assists: { ref: "assists", default: 0 },
        },
        metrics: {
          wins: { ref: "wins", default: 0 },
          losses: { ref: "losses", default: 0 },
          draws: { ref: "draws", default: 0 },
          kills: { ref: "kills", default: 0 },
          deaths: { ref: "deaths", default: 0 },
          assists: { ref: "assists", default: 0 },
        },
      },
    ],
    lifecycle: {
      levelKey: { ref: "level" },
    },
    invariants: [
      { kind: "deltaMax", ref: "score", maxDelta: { param: "maxScoreDelta", default: 5000 } },
    ],
  }),

  // 10. Glulx standard Inform text HUD (auto-matches Glulx stories without explicit SHA pin)
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pattern:glulx-score-hud",
    label: "Glulx Inform Score & Moves HUD",
    systemId: "glulx",
    autoMatchSystem: true,
    fields: {
      score: {
        domain: "text",
        source: "output",
        regex: "(?:Score|Points):\\s*([0-9]{1,7})",
        flags: "i",
        lastMatch: true,
        group: 1,
        parse: "int",
        default: 0,
      },
      moves: {
        domain: "text",
        source: "output",
        regex: "(?:Moves|Turns):\\s*([0-9]{1,7})",
        flags: "i",
        lastMatch: true,
        group: 1,
        parse: "int",
        default: 0,
        optional: true,
      },
      halted: {
        domain: "register",
        name: "halted",
      },
    },
    boards: [
      {
        boardId: "main",
        label: "High Score",
        kind: "score",
        metric: "points",
        sort: "desc",
        value: { ref: "score", default: 0 },
        tieBreakers: [{ metric: "moves", sort: "asc", value: { ref: "moves", default: 0 } }],
        metrics: {
          score: { ref: "score", default: 0 },
          moves: { ref: "moves", default: 0 },
        },
      },
    ],
    lifecycle: {
      terminalWhen: { flag: "halted", eq: true },
    },
    invariants: [
      { kind: "deltaMax", ref: "score", maxDelta: 10000 },
    ],
  }),

  // 11. TIC-80 multi-alias variable HUD (auto-matches TIC-80 carts)
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pattern:tic80-var-hud",
    label: "TIC-80 Standard Variable HUD",
    systemId: "tic80",
    autoMatchSystem: true,
    fields: {
      scoreVar: { domain: "variable", name: "score", optional: true },
      ptsVar: { domain: "variable", name: "pts", optional: true },
      pointsVar: { domain: "variable", name: "points", optional: true },
      levelVar: { domain: "variable", name: "level", optional: true },
      stageVar: { domain: "variable", name: "stage", optional: true },
      livesVar: { domain: "variable", name: "lives", optional: true },
      hpVar: { domain: "variable", name: "hp", optional: true },
      score: {
        expr: {
          op: "if",
          cond: { op: "exists", ref: "scoreVar" },
          then: { ref: "scoreVar" },
          else: {
            op: "if",
            cond: { op: "exists", ref: "ptsVar" },
            then: { ref: "ptsVar" },
            else: {
              op: "if",
              cond: { op: "exists", ref: "pointsVar" },
              then: { ref: "pointsVar" },
              else: 0,
            },
          },
        },
      },
      level: {
        expr: {
          op: "if",
          cond: { op: "exists", ref: "levelVar" },
          then: { ref: "levelVar" },
          else: { ref: "stageVar" },
        },
      },
      lives: {
        expr: {
          op: "if",
          cond: { op: "exists", ref: "livesVar" },
          then: { ref: "livesVar" },
          else: { ref: "hpVar" },
        },
      },
    },
    boards: [
      {
        boardId: "main",
        label: "High Score",
        kind: "score",
        metric: "points",
        sort: "desc",
        value: { ref: "score", default: 0 },
        metrics: {
          level: { ref: "level" },
          lives: { ref: "lives" },
          timeMs: { op: "frameTimeMs" },
        },
      },
    ],
    lifecycle: {
      levelKey: { ref: "level" },
    },
  }),

  // 12. LIKO-12 multi-alias variable HUD (auto-matches LIKO-12 carts)
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pattern:liko12-var-hud",
    label: "LIKO-12 Standard Variable HUD",
    systemId: "liko12",
    autoMatchSystem: true,
    fields: {
      scoreVar: { domain: "variable", name: "score", optional: true },
      ptsVar: { domain: "variable", name: "pts", optional: true },
      pointsVar: { domain: "variable", name: "points", optional: true },
      levelVar: { domain: "variable", name: "level", optional: true },
      stageVar: { domain: "variable", name: "stage", optional: true },
      livesVar: { domain: "variable", name: "lives", optional: true },
      hpVar: { domain: "variable", name: "hp", optional: true },
      score: {
        expr: {
          op: "if",
          cond: { op: "exists", ref: "scoreVar" },
          then: { ref: "scoreVar" },
          else: {
            op: "if",
            cond: { op: "exists", ref: "ptsVar" },
            then: { ref: "ptsVar" },
            else: {
              op: "if",
              cond: { op: "exists", ref: "pointsVar" },
              then: { ref: "pointsVar" },
              else: 0,
            },
          },
        },
      },
      level: {
        expr: {
          op: "if",
          cond: { op: "exists", ref: "levelVar" },
          then: { ref: "levelVar" },
          else: { ref: "stageVar" },
        },
      },
      lives: {
        expr: {
          op: "if",
          cond: { op: "exists", ref: "livesVar" },
          then: { ref: "livesVar" },
          else: { ref: "hpVar" },
        },
      },
    },
    boards: [
      {
        boardId: "main",
        label: "High Score",
        kind: "score",
        metric: "points",
        sort: "desc",
        value: { ref: "score", default: 0 },
        metrics: {
          level: { ref: "level" },
          lives: { ref: "lives" },
          timeMs: { op: "frameTimeMs" },
        },
      },
    ],
    lifecycle: {
      levelKey: { ref: "level" },
    },
  }),

  // 13. Pyxel multi-alias variable HUD (auto-matches Pyxel carts)
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pattern:pyxel-var-hud",
    label: "Pyxel Standard Variable HUD",
    systemId: "pyxel",
    autoMatchSystem: true,
    fields: {
      selfScoreVar: { domain: "variable", name: "self.score", optional: true },
      scoreVar: { domain: "variable", name: "score", optional: true },
      ptsVar: { domain: "variable", name: "pts", optional: true },
      selfLevelVar: { domain: "variable", name: "self.level", optional: true },
      levelVar: { domain: "variable", name: "level", optional: true },
      stageVar: { domain: "variable", name: "stage", optional: true },
      selfLivesVar: { domain: "variable", name: "self.lives", optional: true },
      livesVar: { domain: "variable", name: "lives", optional: true },
      hpVar: { domain: "variable", name: "hp", optional: true },
      score: {
        expr: {
          op: "if",
          cond: { op: "exists", ref: "selfScoreVar" },
          then: { ref: "selfScoreVar" },
          else: {
            op: "if",
            cond: { op: "exists", ref: "scoreVar" },
            then: { ref: "scoreVar" },
            else: {
              op: "if",
              cond: { op: "exists", ref: "ptsVar" },
              then: { ref: "ptsVar" },
              else: 0,
            },
          },
        },
      },
      level: {
        expr: {
          op: "if",
          cond: { op: "exists", ref: "selfLevelVar" },
          then: { ref: "selfLevelVar" },
          else: {
            op: "if",
            cond: { op: "exists", ref: "levelVar" },
            then: { ref: "levelVar" },
            else: { ref: "stageVar" },
          },
        },
      },
      lives: {
        expr: {
          op: "if",
          cond: { op: "exists", ref: "selfLivesVar" },
          then: { ref: "selfLivesVar" },
          else: {
            op: "if",
            cond: { op: "exists", ref: "livesVar" },
            then: { ref: "livesVar" },
            else: { ref: "hpVar" },
          },
        },
      },
    },
    boards: [
      {
        boardId: "main",
        label: "High Score",
        kind: "score",
        metric: "points",
        sort: "desc",
        value: { ref: "score", default: 0 },
        metrics: {
          level: { ref: "level" },
          lives: { ref: "lives" },
          timeMs: { op: "frameTimeMs" },
        },
      },
    ],
    lifecycle: {
      levelKey: { ref: "level" },
    },
  }),

  // 14. LowRes NX BASIC multi-alias variable HUD (auto-matches LowRes NX carts)
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pattern:lowres-nx-var-hud",
    label: "LowRes NX Standard Variable HUD",
    systemId: "lowres-nx",
    autoMatchSystem: true,
    fields: {
      scoreVar: { domain: "variable", name: "SCORE", optional: true },
      ptsVar: { domain: "variable", name: "PTS", optional: true },
      pointsVar: { domain: "variable", name: "POINTS", optional: true },
      levelVar: { domain: "variable", name: "LEVEL", optional: true },
      stageVar: { domain: "variable", name: "STAGE", optional: true },
      livesVar: { domain: "variable", name: "LIVES", optional: true },
      hpVar: { domain: "variable", name: "HP", optional: true },
      score: {
        expr: {
          op: "if",
          cond: { op: "exists", ref: "scoreVar" },
          then: { ref: "scoreVar" },
          else: {
            op: "if",
            cond: { op: "exists", ref: "ptsVar" },
            then: { ref: "ptsVar" },
            else: {
              op: "if",
              cond: { op: "exists", ref: "pointsVar" },
              then: { ref: "pointsVar" },
              else: 0,
            },
          },
        },
      },
      level: {
        expr: {
          op: "if",
          cond: { op: "exists", ref: "levelVar" },
          then: { ref: "levelVar" },
          else: { ref: "stageVar" },
        },
      },
      lives: {
        expr: {
          op: "if",
          cond: { op: "exists", ref: "livesVar" },
          then: { ref: "livesVar" },
          else: { ref: "hpVar" },
        },
      },
    },
    boards: [
      {
        boardId: "main",
        label: "High Score",
        kind: "score",
        metric: "points",
        sort: "desc",
        value: { ref: "score", default: 0 },
        metrics: {
          level: { ref: "level" },
          lives: { ref: "lives" },
          timeMs: { op: "frameTimeMs" },
        },
      },
    ],
    lifecycle: {
      levelKey: { ref: "level" },
    },
  }),

  // 15. DOS 80x25 VGA text-mode HUD (0xB8000 character cells; SHA-pinned, no autoMatchSystem)
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pattern:dos-vga-text-hud",
    label: "DOS VGA Text-Mode HUD",
    systemId: "dos",
    params: {
      label: "High Score",
      metric: "points",
      maxDelta: 50000,
    },
    fields: {
      score: {
        domain: "text",
        source: "dos_vram",
        regex: "(?:Score|Points|Pts|Gold|Lines|Moves):?\\s*([0-9]{1,7})",
        flags: "i",
        lastMatch: true,
        tailChars: 2048,
        group: 1,
        parse: "int",
        default: 0,
      },
      level: {
        domain: "text",
        source: "dos_vram",
        regex: "(?:Level|Stage|Floor|Wave):?\\s*([0-9]{1,4})",
        flags: "i",
        lastMatch: true,
        tailChars: 2048,
        group: 1,
        parse: "int",
        optional: true,
      },
    },
    boards: [
      {
        boardId: "main",
        label: { param: "label", default: "High Score" },
        kind: "score",
        metric: { param: "metric", default: "points" },
        sort: "desc",
        value: { ref: "score", default: 0 },
        metrics: {
          level: { ref: "level" },
          timeMs: { op: "frameTimeMs" },
        },
      },
    ],
    lifecycle: {
      levelKey: { ref: "level" },
    },
    invariants: [
      { kind: "deltaMax", ref: "score", maxDelta: { param: "maxDelta", default: 50000 } },
    ],
  }),

  // 16. Uxn Varvara zero-page counter + halted flag (SHA-pinned, no autoMatchSystem)
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pattern:uxn-varvara-zp-watch",
    label: "Uxn Varvara Zero-Page Counter",
    systemId: "uxn",
    params: {
      scoreAddr: 0x00,
      scoreType: "u16be",
      metric: "points",
      label: "High Score",
      maxDelta: 50000,
    },
    fields: {
      score: {
        domain: "ram",
        addr: { param: "scoreAddr", default: 0x00 },
        type: { param: "scoreType", default: "u16be" },
      },
      halted: {
        domain: "register",
        name: "halted",
      },
    },
    boards: [
      {
        boardId: "main",
        label: { param: "label", default: "High Score" },
        kind: "score",
        metric: { param: "metric", default: "points" },
        sort: "desc",
        value: { ref: "score", default: 0 },
        metrics: {
          timeMs: { op: "frameTimeMs" },
        },
      },
    ],
    lifecycle: {
      terminalWhen: { flag: "halted", eq: true },
    },
    invariants: [
      { kind: "deltaMax", ref: "score", maxDelta: { param: "maxDelta", default: 50000 } },
    ],
  }),
]);
