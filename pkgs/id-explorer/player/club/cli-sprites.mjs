// Zero-dependency default pixel-art sprite bank for command-line style games.
// Shared by grid-canvas.mjs, playhouse.mjs, and touch/view.mjs (and gallery.mjs thumbnails).
// Runs identically in Node and browser environments with no external imports.

const FORBIDDEN_FILL = "#132245";
const HEX_COLOR_RE = /^#[0-9a-f]{6}([0-9a-f]{2})?$/i;

function isForbiddenFill(hex) {
  return typeof hex === "string" && hex.toLowerCase().startsWith(FORBIDDEN_FILL);
}

function sanitizeForbiddenFill(hex) {
  if (!isForbiddenFill(hex)) return hex;
  return "#142346" + hex.slice(FORBIDDEN_FILL.length);
}

export const CLI_GAME_TYPES = Object.freeze([
  "roguelike",
  "snake",
  "sokoban",
  "space-shooter",
  "maze-arcade",
  "bomber",
  "centipede",
  "tower-defense",
  "platformer-runner",
  "tetromino",
  "artillery-tank",
  "submarine-sonar",
  "lander",
  "minesweeper-logic",
  "horde-brawler",
  "sim-sandbox",
]);

function defSprite(matrix, palette) {
  const frozenMatrix = Object.freeze(matrix.slice());
  const frozenPalette = Object.freeze({ ...palette });
  return Object.freeze({ matrix: frozenMatrix, palette: frozenPalette });
}

const RAW_SPRITES = {
  // ---- Roguelike & Dungeon ----
  rogue_hero: defSprite([
    "..CCCC..",
    ".CCCCCC.",
    ".C#SS#C.",
    "..TTTT..",
    ".WTTTTB.",
    ".W.TT.B.",
    "..B..B..",
    ".DD..DD.",
  ], { C: "#38b6ff", "#": "#101830", S: "#ffd9b3", T: "#2563eb", W: "#e2e8f0", B: "#ffce61", D: "#6b4423" }),

  rogue_knight: defSprite([
    "..LLLL..",
    ".L####L.",
    ".L#SS#L.",
    ".SLLLLW.",
    ".SLLLLW.",
    ".S.LL...",
    "..B..B..",
    ".KK..KK.",
  ], { L: "#cbd5e1", "#": "#1e293b", S: "#38bdf8", W: "#ffce61", B: "#64748b", K: "#334155" }),

  rogue_valkyrie: defSprite([
    "W.GGGG.W",
    "WWGGGGWW",
    "..#SS#..",
    "..CCCC..",
    ".GCCCCY.",
    "..CCCCY.",
    "..B..B..",
    ".BB..BB.",
  ], { W: "#f8fafc", G: "#ffce61", "#": "#1e293b", S: "#ffd9b3", C: "#ec4899", Y: "#e2e8f0", B: "#94a3b8" }),

  rogue_wizard: defSprite([
    "...PP...",
    "..PPPP..",
    ".PPPPPP.",
    "..#SS#G.",
    "..PPPPY.",
    ".PPPPPY.",
    "..P..PY.",
    ".KK..KK.",
  ], { P: "#a855f7", "#": "#1e1b4b", S: "#fde68a", G: "#68dffa", Y: "#a16207", K: "#4c1d95" }),

  rogue_elf: defSprite([
    "..GGGG..",
    ".GGGGGG.",
    ".E#SS#E.",
    "..GGGGY.",
    ".GGGG.Y.",
    "..GG..Y.",
    "..B..B..",
    ".BB..BB.",
  ], { G: "#22c55e", E: "#ffd9b3", "#": "#14532d", S: "#fde68a", Y: "#d97706", B: "#78350f" }),

  rogue_ninja: defSprite([
    "..KKKK..",
    ".KKKKKK.",
    ".KCCCCK.",
    ".RKKKK..",
    "..KKKKW.",
    "..KKKK..",
    "..K..K..",
    ".DD..DD.",
  ], { K: "#1e293b", C: "#62ffce", R: "#ef4444", W: "#e2e8f0", D: "#0f172a" }),

  rogue_ninja_cloak: defSprite([
    "..PPPP..",
    ".PddddP.",
    ".PCCCCP.",
    "..dddd..",
    ".PddddP.",
    "..d..d..",
    ".P....P.",
    "........",
  ], { P: "#c084fc", d: "#581c87", C: "#68dffa" }),

  rat: defSprite([
    "........",
    ".PP..PP.",
    "..GGGG..",
    ".GGRGGG.",
    ".GGGGGGP",
    "..GGGG.P",
    "..G..G..",
    "........",
  ], { P: "#f9a8d4", G: "#94a3b8", R: "#ef4444" }),

  goblin: defSprite([
    "G..GG..G",
    "GGGGGGGG",
    ".GYGGYG.",
    "..GGGG..",
    ".BGGGGW.",
    "..BBBB..",
    "..G..G..",
    ".DD..DD.",
  ], { G: "#65a30d", Y: "#facc15", B: "#92400e", W: "#e2e8f0", D: "#3f6212" }),

  skeleton_archer: defSprite([
    "..WWWW..",
    ".W#WW#W.",
    "..WWWW..",
    "..W..WY.",
    ".WWWW.Y.",
    "..W..WY.",
    "..W..W..",
    ".WW..WW.",
  ], { W: "#f1f5f9", "#": "#0f172a", Y: "#d97706" }),

  mimic: defSprite([
    ".BBBBBB.",
    "BGGGGGGb",
    "BRRWWWRb",
    "BWWWWWWb",
    "B#R#R##b",
    "BBBBBBBb",
    ".B....b.",
    "........",
  ], { B: "#92400e", b: "#78350f", G: "#ffce61", R: "#ef4444", W: "#f8fafc", "#": "#1e1b4b" }),

  boss_warden: defSprite([
    "R..GG..R",
    "RRGGGGrr",
    ".R#YY#R.",
    "RRRRRRRR",
    "R#RRRR#R",
    ".RRRRRR.",
    ".RR..RR.",
    "KK....KK",
  ], { R: "#dc2626", r: "#991b1b", G: "#ffce61", "#": "#18181b", Y: "#fef08a", K: "#450a0a" }),

  ghost: defSprite([
    "..CCCC..",
    ".CCCCCC.",
    ".C#CC#C.",
    ".CCCCCC.",
    ".CCCCCC.",
    ".CCCCCC.",
    ".C.CC.C.",
    "........",
  ], { C: "#e0f2fe", "#": "#1e293b" }),

  spawner_pit: defSprite([
    "..PPPP..",
    ".PddddP.",
    "PdCCCCdP",
    "PdC##CdP",
    "PdC##CdP",
    "PdCCCCdP",
    ".PddddP.",
    "..PPPP..",
  ], { P: "#c084fc", d: "#581c87", C: "#f472b6", "#": "#0f0720" }),

  gold_pile: defSprite([
    "........",
    "...YY...",
    "..YGGY..",
    ".YGGGGY.",
    ".GGYYGG.",
    "YGGGGGGY",
    "GGGGGGGG",
    "........",
  ], { Y: "#fef08a", G: "#f59e0b" }),

  potion: defSprite([
    "...BB...",
    "...BB...",
    "..GGGG..",
    ".GRRRRG.",
    ".GRWWRG.",
    ".GRRRRG.",
    "..RRRR..",
    "........",
  ], { B: "#d97706", G: "#cbd5e1", R: "#ef4444", W: "#fecaca" }),

  scroll: defSprite([
    ".YYYYYY.",
    "YPPPPPPY",
    ".P####P.",
    ".PPRRPP.",
    ".P####P.",
    ".PPPPPP.",
    "YPPPPPPY",
    ".YYYYYY.",
  ], { Y: "#d97706", P: "#fef3c7", "#": "#78350f", R: "#dc2626" }),

  upgrade_gear: defSprite([
    "...CC...",
    "..CCCC..",
    ".CCYYCC.",
    "CCYYYYCC",
    "CCYYYYCC",
    ".CCYYCC.",
    "..CCCC..",
    "...CC...",
  ], { C: "#38bdf8", Y: "#fde047" }),

  key: defSprite([
    "..GGGG..",
    ".G....G.",
    ".G.YY.G.",
    "..GGGG..",
    "...GG...",
    "...GGG..",
    "...GG...",
    "...GGG..",
  ], { G: "#f59e0b", Y: "#fef08a" }),

  door_locked: defSprite([
    ".BBBBBB.",
    "BbbbbbbB",
    "BbBBBBbB",
    "BbBBYBbB",
    "BbBBBBbB",
    "BbBBBBbB",
    "BbbbbbbB",
    ".BBBBBB.",
  ], { B: "#92400e", b: "#78350f", Y: "#ffce61" }),

  door_exit: defSprite([
    ".GGGGGG.",
    "GMMMMMMG",
    "GMCCCCMG",
    "GMCWWCMG",
    "GMCWWCMG",
    "GMCCCCMG",
    "GMMMMMMG",
    "GG....GG",
  ], { G: "#16a34a", M: "#62ffce", C: "#68dffa", W: "#fff9e6" }),

  stairs_down: defSprite([
    "LLLLLLLL",
    "LddddddL",
    "LdLLLLLL",
    "LdddddLL",
    "LddLLLLL",
    "LddddLLL",
    "LdddLLLL",
    "LLLLLLLL",
  ], { L: "#e2e8f0", d: "#334155" }),

  amulet: defSprite([
    "...GG...",
    "..G..G..",
    "..CCCC..",
    ".CCWWCC.",
    ".CCCCCC.",
    "..CCCC..",
    "...GG...",
    "........",
  ], { G: "#ffce61", C: "#62ffce", W: "#ffffff" }),

  spike_trap: defSprite([
    "........",
    ".L....L.",
    ".L.LL.L.",
    "LL.LL.LL",
    "LL.LL.LL",
    "RRRRRRRR",
    "dddddddd",
    "........",
  ], { L: "#e2e8f0", R: "#ef4444", d: "#475569" }),

  food_roast: defSprite([
    "........",
    "..BBBB..",
    ".BBYYBB.",
    ".BBBBBB.",
    "..BBBBWW",
    "...BB.WW",
    "........",
    "........",
  ], { B: "#c2410c", Y: "#fb923c", W: "#f8fafc" }),

  shrine: defSprite([
    "RRRRRRRR",
    ".RGGGGGR",
    "..RRRR..",
    "..R..R..",
    "..RYYR..",
    "..R..R..",
    ".RRRRRR.",
    "........",
  ], { R: "#ef4444", G: "#ffce61", Y: "#68dffa" }),

  stone_wall: defSprite([
    "LLLLLLLL",
    "BBBdBBBd",
    "BBBdBBBd",
    "dddddddd",
    "dBBBdBBB",
    "dBBBdBBB",
    "dddddddd",
    "BBBBBBBB",
  ], { L: "#64748b", B: "#3b5280", d: "#1e2c4f" }),

  fog_floor: defSprite([
    "........",
    ".d....d.",
    "........",
    "...dd...",
    "........",
    ".d....d.",
    "........",
    "........",
  ], { d: "#2a3e66" }),

  vault_core: defSprite([
    "..CCCC..",
    ".CWWWWC.",
    "CWCCCCWC",
    "CWCYYCWC",
    "CWCYYCWC",
    "CWCCCCWC",
    ".CWWWWC.",
    "..CCCC..",
  ], { C: "#38bdf8", W: "#e0f2fe", Y: "#ffce61" }),

  security_eye: defSprite([
    "........",
    "..RRRR..",
    ".RWWWWR.",
    "RW#RR#WR",
    "RW#RR#WR",
    ".RWWWWR.",
    "..RRRR..",
    "........",
  ], { R: "#ef4444", W: "#ffffff", "#": "#18181b" }),

  security_eye_off: defSprite([
    "........",
    "..dddd..",
    ".dSSSSd.",
    "dSddddSd",
    "dSddddSd",
    ".dSSSSd.",
    "..dddd..",
    "........",
  ], { d: "#334155", S: "#64748b" }),

  relay_on: defSprite([
    "...CC...",
    "..CCCC..",
    ".CCWWCC.",
    "CCWYYWCC",
    ".CCWWCC.",
    "..CCCC..",
    "...CC...",
    "........",
  ], { C: "#22d3ee", W: "#ecfeff", Y: "#62ffce" }),

  relay_off: defSprite([
    "...dd...",
    "..dSSd..",
    ".dSddSd.",
    "dSddddSd",
    ".dSddSd.",
    "..dSSd..",
    "...dd...",
    "........",
  ], { d: "#334155", S: "#64748b" }),

  // ---- Snake ----
  snake_head: defSprite([
    "..MMMM..",
    ".MMMMMM.",
    "MW#MM#WM",
    "MMMMMMMM",
    ".MMMMMM.",
    "..MMMM..",
    "...RR...",
    "..R..R..",
  ], { M: "#34d399", W: "#ffffff", "#": "#0f172a", R: "#fb7185" }),

  snake_body: defSprite([
    "........",
    "..GGGG..",
    ".GMMMMG.",
    ".GMLMMG.",
    ".GMMMMG.",
    "..GGGG..",
    "........",
    "........",
  ], { G: "#059669", M: "#34d399", L: "#a7f3d0" }),

  rival_snake_head: defSprite([
    "..RRRR..",
    ".RRRRRR.",
    "RY#RR#YR",
    "RRRRRRRR",
    ".RRRRRR.",
    "..RRRR..",
    "...YY...",
    "..Y..Y..",
  ], { R: "#fb7185", Y: "#fef08a", "#": "#1e1b4b" }),

  rival_snake_body: defSprite([
    "........",
    "..dddd..",
    ".dRRRRd.",
    ".dRPRRd.",
    ".dRRRRd.",
    "..dddd..",
    "........",
    "........",
  ], { d: "#be123c", R: "#fb7185", P: "#fecdd3" }),

  apple_pellet: defSprite([
    "....GG..",
    "...G....",
    ".RRRRRR.",
    "RRWRRRRR",
    "RRRRRRRR",
    "RRRRRRRR",
    ".RRRRRR.",
    "..RRRR..",
  ], { G: "#4ade80", R: "#ef4444", W: "#fecaca" }),

  hazard_wall: defSprite([
    "RRYYRRYY",
    "RYYRRYYR",
    "YYRRYYRR",
    "YRRYYRRY",
    "RRYYRRYY",
    "RYYRRYYR",
    "YYRRYYRR",
    "YRRYYRRY",
  ], { R: "#dc2626", Y: "#fbbf24" }),

  warn_tile: defSprite([
    "...YY...",
    "..YYYY..",
    ".YY##YY.",
    "YYY##YYY",
    "YYY##YYY",
    "YYYYYYYY",
    "YYY##YYY",
    ".YYYYYY.",
  ], { Y: "#fbbf24", "#": "#1e1b4b" }),

  // ---- Sokoban ----
  worker: defSprite([
    "..YYYY..",
    ".YYYYYY.",
    "..#SS#..",
    "..BBBB..",
    ".SBBBBS.",
    "..BBBB..",
    "..B..B..",
    ".KK..KK.",
  ], { Y: "#facc15", "#": "#1e293b", S: "#ffd9b3", B: "#38bdf8", K: "#475569" }),

  worker_on_goal: defSprite([
    "M.YYYY.M",
    ".YYYYYY.",
    "..#SS#..",
    "..BBBB..",
    ".SBBBBS.",
    "..BBBB..",
    ".MB..BM.",
    "MMK..KMM",
  ], { M: "#62ffce", Y: "#facc15", "#": "#1e293b", S: "#ffd9b3", B: "#38bdf8", K: "#475569" }),

  crate: defSprite([
    "BBBBBBBB",
    "BYYYYYYB",
    "BYBYYBYB",
    "BYYBBYYB",
    "BYYBBYYB",
    "BYBYYBYB",
    "BYYYYYYB",
    "BBBBBBBB",
  ], { B: "#92400e", Y: "#f59e0b" }),

  crate_on_goal: defSprite([
    "GGGGGGGG",
    "GMMMMMMG",
    "GMGGGGMG",
    "GMGWWGMG",
    "GMGWWGMG",
    "GMGGGGMG",
    "GMMMMMMG",
    "GGGGGGGG",
  ], { G: "#059669", M: "#62ffce", W: "#fef08a" }),

  goal_pad: defSprite([
    "M......M",
    "........",
    "...MM...",
    "..MWWM..",
    "..MWWM..",
    "...MM...",
    "........",
    "M......M",
  ], { M: "#62ffce", W: "#fff9e6" }),

  boulder: defSprite([
    "..SSSS..",
    ".SLLLLS.",
    "SLLSSLLS",
    "SLSSSSdS",
    "SSSSdddS",
    "SSdddddS",
    ".SddddS.",
    "..dddd..",
  ], { L: "#cbd5e1", S: "#64748b", d: "#334155" }),

  skull_hazard: defSprite([
    "..WWWW..",
    ".WWWWWW.",
    ".W#WW#W.",
    ".WWWWWW.",
    "..WWWW..",
    "..W#W#..",
    "........",
    "........",
  ], { W: "#f1f5f9", "#": "#0f172a" }),

  // ---- Space Shooter & Tempest ----
  starfighter_right: defSprite([
    ".BB.....",
    "..BBB...",
    "O.CCCC..",
    "OOCCCWWC",
    "OOCCCWWC",
    "O.CCCC..",
    "..BBB...",
    ".BB.....",
  ], { B: "#38bdf8", C: "#e2e8f0", W: "#68dffa", O: "#fb923c" }),

  starfighter_left: defSprite([
    ".....BB.",
    "...BBB..",
    "..CCCC.O",
    "CWWCCCOO",
    "CWWCCCOO",
    "..CCCC.O",
    "...BBB..",
    ".....BB.",
  ], { B: "#38bdf8", C: "#e2e8f0", W: "#68dffa", O: "#fb923c" }),

  starfighter_up: defSprite([
    "...WW...",
    "...WW...",
    "..CCCC..",
    ".CCWWCC.",
    "BCCCCCCB",
    "BBCCCCBB",
    ".B.OO.B.",
    "...OO...",
  ], { W: "#ffffff", C: "#38bdf8", B: "#0284c7", O: "#fb923c" }),

  claw_blaster: defSprite([
    "Y......Y",
    "YY....YY",
    "YYY..YYY",
    ".YYYYYY.",
    "..YWWY..",
    ".YYYYYY.",
    "..Y..Y..",
    "........",
  ], { Y: "#facc15", W: "#ffffff" }),

  laser_h: defSprite([
    "........",
    "........",
    ".CCCCCC.",
    "CWWWWWWC",
    ".CCCCCC.",
    "........",
    "........",
    "........",
  ], { C: "#38bdf8", W: "#ffffff" }),

  laser_v: defSprite([
    "...CC...",
    "...WW...",
    "...WW...",
    "...WW...",
    "...WW...",
    "...WW...",
    "...CC...",
    "........",
  ], { C: "#ffce61", W: "#ffffff" }),

  alien_ufo: defSprite([
    "...GG...",
    "..GWWG..",
    ".GGGGGG.",
    "GGYGGYGG",
    "GGGGGGGG",
    ".G.GG.G.",
    "G......G",
    "........",
  ], { G: "#4ade80", W: "#bbf7d0", Y: "#fef08a" }),

  alien_mutant: defSprite([
    "P..PP..P",
    ".PPPPPP.",
    "PPYPPYPP",
    ".PPPPPP.",
    "P.PPPP.P",
    "P.P..P.P",
    "..P..P..",
    "........",
  ], { P: "#e879f9", Y: "#fde047" }),

  alien_bomber: defSprite([
    ".RRRRRR.",
    "ROOOOOOR",
    "ROYYYYOR",
    "ROY##YOR",
    "ROY##YOR",
    "ROYYYYOR",
    "ROOOOOOR",
    ".RRRRRR.",
  ], { R: "#ef4444", O: "#fb923c", Y: "#fde047", "#": "#18181b" }),

  flipper: defSprite([
    "R......R",
    "RR....RR",
    "RRY..YRR",
    ".RRRRRR.",
    ".RRRRRR.",
    "RRY..YRR",
    "RR....RR",
    "R......R",
  ], { R: "#fb7185", Y: "#fef08a" }),

  tanker: defSprite([
    "...PP...",
    "..PCCP..",
    ".PCWWCP.",
    "PCWPPWCP",
    "PCWPPWCP",
    ".PCWWCP.",
    "..PCCP..",
    "...PP...",
  ], { P: "#c084fc", C: "#38bdf8", W: "#ffffff" }),

  spiker: defSprite([
    "..GGGG..",
    ".G....G.",
    "G..GG..G",
    "G.GYYG.G",
    "G.GY.G.G",
    "G..GGG..",
    ".G......",
    "..GGGG..",
  ], { G: "#4ade80", Y: "#fef08a" }),

  spiker_trail: defSprite([
    "...GG...",
    "...YY...",
    "........",
    "...GG...",
    "...YY...",
    "........",
    "...GG...",
    "........",
  ], { G: "#22c55e", Y: "#fef08a" }),

  rim_rail: defSprite([
    "........",
    "........",
    "CCCCCCCC",
    "BBBBBBBB",
    "CCCCCCCC",
    "........",
    "........",
    "........",
  ], { C: "#38bdf8", B: "#1d4ed8" }),

  rim_alert: defSprite([
    "R..YY..R",
    ".RYYYYR.",
    "..RRRR..",
    "YYRRRRYY",
    "YYRRRRYY",
    "..RRRR..",
    ".RYYYYR.",
    "R..YY..R",
  ], { R: "#ef4444", Y: "#fef08a" }),

  humanoid: defSprite([
    "...SS...",
    "...SS...",
    "..CCCC..",
    ".SCCCCS.",
    "..CCCC..",
    "...CC...",
    "..C..C..",
    "..B..B..",
  ], { S: "#ffd9b3", C: "#ec4899", B: "#f8fafc" }),

  space_mine: defSprite([
    "...RR...",
    ".Y.RR.Y.",
    "..RRRR..",
    "RRRWWWRR",
    "RRRWWWRR",
    "..RRRR..",
    ".Y.RR.Y.",
    "...RR...",
  ], { R: "#ef4444", Y: "#fde047", W: "#ffffff" }),

  mountain_peak: defSprite([
    "...LL...",
    "..LLLL..",
    "..BBBB..",
    ".BBBBBB.",
    ".BBddBB.",
    "BBBddBBB",
    "BBBBBBBB",
    "dddddddd",
  ], { L: "#e2e8f0", B: "#9a5b3c", d: "#5c3322" }),

  fleet_ship_ally: defSprite([
    "...CC...",
    "..CWWC..",
    ".CCCCCC.",
    "CCWWWWCC",
    "CCCCCCCC",
    ".CC..CC.",
    ".O....O.",
    "........",
  ], { C: "#38bdf8", W: "#f0f9ff", O: "#62ffce" }),

  fleet_ship_enemy: defSprite([
    "R......R",
    "RR....RR",
    "RRRRRRRR",
    ".RRYYRR.",
    "..RRRR..",
    "..R..R..",
    "...RR...",
    "........",
  ], { R: "#f43f5e", Y: "#fde047" }),

  asteroid: defSprite([
    "..SSSS..",
    ".SSddSS.",
    "SSdSSSSS",
    "SSSSSSdS",
    "SSdSSSSS",
    "SSSSdSSS",
    ".SSSSSS.",
    "..SSSS..",
  ], { S: "#94a3b8", d: "#475569" }),

  nebula_cloud: defSprite([
    "..PP....",
    ".PCCP...",
    "PCCCCPP.",
    ".PPCCCP.",
    "..PPPPP.",
    "....PP..",
    "........",
    "........",
  ], { P: "#a855f7", C: "#38bdf8" }),

  wreckage: defSprite([
    ".S....R.",
    "..SS.O..",
    "...SO...",
    "..OS.SS.",
    ".R..S...",
    "....O.S.",
    "........",
    "........",
  ], { S: "#94a3b8", O: "#fb923c", R: "#ef4444" }),

  satellite: defSprite([
    "B......B",
    "BB.LL.BB",
    "BBLLLLBB",
    "BB.CC.BB",
    "BBLLLLBB",
    "B..LL..B",
    "...YY...",
    "........",
  ], { B: "#38bdf8", L: "#cbd5e1", C: "#62ffce", Y: "#facc15" }),

  // ---- Maze Arcade ----
  robot_sentry: defSprite([
    "..SSSS..",
    ".SRRRRS.",
    ".SSSSSS.",
    "SSSSSSSS",
    "S.SSSS.S",
    "..SSSS..",
    "..S..S..",
    ".KK..KK.",
  ], { S: "#94a3b8", R: "#ef4444", K: "#334155" }),

  evil_otto: defSprite([
    "..YYYY..",
    ".YYYYYY.",
    "YY#YY#YY",
    "YYYYYYYY",
    "Y#YYYY#Y",
    ".Y####Y.",
    "..YYYY..",
    "........",
  ], { Y: "#facc15", "#": "#18181b" }),

  enemy_shot: defSprite([
    "........",
    "...RR...",
    "..RYYR..",
    ".RYWWYR.",
    "..RYYR..",
    "...RR...",
    "........",
    "........",
  ], { R: "#ef4444", Y: "#fb923c", W: "#fff9e6" }),

  cyber_hero: defSprite([
    "..CCCC..",
    ".CCCCCC.",
    ".CWWWWC.",
    "..BBBB..",
    ".CBBBBC.",
    "..BBBB..",
    "..B..B..",
    ".CC..CC.",
  ], { C: "#62ffce", W: "#ffffff", B: "#0284c7" }),

  shield_core: defSprite([
    "..MMMM..",
    ".MWWWWM.",
    "MWCCCCWM",
    "MWCCCCWM",
    "MWCCCCWM",
    ".MWWWWM.",
    "..MMMM..",
    "........",
  ], { M: "#62ffce", W: "#ffffff", C: "#38bdf8" }),

  alien_bug: defSprite([
    ".P....P.",
    "..P..P..",
    ".PPPPPP.",
    "PPYPPYPP",
    "PPPPPPPP",
    "P.PPPP.P",
    "P.P..P.P",
    "..P..P..",
  ], { P: "#fb7185", Y: "#fef08a" }),

  pinball_bumper: defSprite([
    "..RRRR..",
    ".RYYYYR.",
    "RYWWWWYR",
    "RYWGGWYR",
    "RYWGGWYR",
    "RYWWWWYR",
    ".RYYYYR.",
    "..RRRR..",
  ], { R: "#ef4444", Y: "#facc15", W: "#ffffff", G: "#fb7185" }),

  pinball_ball: defSprite([
    "........",
    "..LLLL..",
    ".LWWLLL.",
    ".LWLLLL.",
    ".LLLLSS.",
    "..SSSS..",
    "........",
    "........",
  ], { L: "#e2e8f0", W: "#ffffff", S: "#64748b" }),

  qix_spinner: defSprite([
    "Y..PP..Y",
    ".Y.PP.Y.",
    "..PWWP..",
    "PPWWWWPP",
    "PPWWWWPP",
    "..PWWP..",
    ".Y.PP.Y.",
    "Y..PP..Y",
  ], { Y: "#facc15", P: "#e879f9", W: "#ffffff" }),

  bolt_up: defSprite([
    "...WW...",
    "..CCCC..",
    ".CCWWCC.",
    "...CC...",
    "...CC...",
    "...CC...",
    "........",
    "........",
  ], { W: "#ffffff", C: "#68dffa" }),

  bolt_down: defSprite([
    "........",
    "...CC...",
    "...CC...",
    "...CC...",
    ".CCWWCC.",
    "..CCCC..",
    "...WW...",
    "........",
  ], { W: "#ffffff", C: "#68dffa" }),

  bolt_left: defSprite([
    "........",
    "..CC....",
    ".CC.....",
    "WWCCCCC.",
    ".CC.....",
    "..CC....",
    "........",
    "........",
  ], { W: "#ffffff", C: "#68dffa" }),

  bolt_right: defSprite([
    "........",
    "....CC..",
    ".....CC.",
    ".CCCCCWW",
    ".....CC.",
    "....CC..",
    "........",
    "........",
  ], { W: "#ffffff", C: "#68dffa" }),

  // ---- Bomber ----
  bomber_hero: defSprite([
    "..WWWW..",
    ".WWWWWW.",
    ".W#SS#W.",
    "..BBBB..",
    ".WBBBBW.",
    "..BBBB..",
    "..R..R..",
    ".RR..RR.",
  ], { W: "#f8fafc", "#": "#1e293b", S: "#ffd9b3", B: "#38bdf8", R: "#ec4899" }),

  bomber_rival: defSprite([
    "..RRRR..",
    ".RRRRRR.",
    ".R#YY#R.",
    "..KKKK..",
    ".RKKKKR.",
    "..KKKK..",
    "..R..R..",
    ".RR..RR.",
  ], { R: "#ef4444", "#": "#18181b", Y: "#fef08a", K: "#334155" }),

  bomb_lit: defSprite([
    ".....YY.",
    "....OO..",
    "..KKKK..",
    ".KKWKKK.",
    ".KKKKKK.",
    ".KKKKKK.",
    "..KKKK..",
    "........",
  ], { Y: "#fef08a", O: "#fb923c", K: "#1e293b", W: "#94a3b8" }),

  blast_cross: defSprite([
    "...OO...",
    "..OYYO..",
    ".OYWWYO.",
    "OYWWWWYO",
    "OYWWWWYO",
    ".OYWWYO.",
    "..OYYO..",
    "...OO...",
  ], { O: "#ef4444", Y: "#facc15", W: "#fff9e6" }),

  soft_brick: defSprite([
    "OOOOOOOO",
    "OOBOOBOO",
    "OOBOOBOO",
    "BBBBBBBB",
    "BOOBOOBO",
    "BOOBOOBO",
    "BBBBBBBB",
    "OOOOOOOO",
  ], { O: "#d97706", B: "#78350f" }),

  pickup_bomb: defSprite([
    ".CCCCCC.",
    "C....YYC",
    "C..KKK.C",
    "C.KKWKKC",
    "C.KKKKKC",
    "C..KKK.C",
    ".CCCCCC.",
    "........",
  ], { C: "#38bdf8", Y: "#fef08a", K: "#1e293b", W: "#ffffff" }),

  pickup_flame: defSprite([
    ".YYYYYY.",
    "Y..OO..Y",
    "Y.OYYO.Y",
    "YOYYWWOY",
    "Y.OYYO.Y",
    "Y..OO..Y",
    ".YYYYYY.",
    "........",
  ], { Y: "#facc15", O: "#ef4444", W: "#ffffff" }),

  // ---- Centipede ----
  bug_blaster: defSprite([
    "...WW...",
    "..CCCC..",
    "..CCCC..",
    ".CCYYCC.",
    "CCCCCCCC",
    "CC.CC.CC",
    "C......C",
    "........",
  ], { W: "#ffffff", C: "#62ffce", Y: "#facc15" }),

  centipede_head: defSprite([
    "Y......Y",
    ".GGGGGG.",
    "GGRGGRGG",
    "GGGGGGGG",
    "GGGGGGGG",
    ".GGGGGG.",
    "Y..GG..Y",
    "........",
  ], { G: "#4ade80", R: "#ef4444", Y: "#facc15" }),

  centipede_queen: defSprite([
    "Y..YY..Y",
    ".PPPPPP.",
    "PPYPPYPP",
    "PPPPPPPP",
    "PPWPPWPP",
    ".PPPPPP.",
    "Y..PP..Y",
    "........",
  ], { P: "#c084fc", Y: "#facc15", W: "#ffffff" }),

  centipede_body: defSprite([
    "........",
    "..GGGG..",
    ".GMMMMG.",
    "GGMMMMGG",
    ".GMMMMG.",
    "Y.GGGG.Y",
    "........",
    "........",
  ], { G: "#16a34a", M: "#86efac", Y: "#facc15" }),

  mushroom_full: defSprite([
    "..RRRR..",
    ".RRWWRR.",
    "RRRRRRRR",
    "RWRRRRWR",
    "..WWWW..",
    "..WWWW..",
    "..SSSS..",
    "........",
  ], { R: "#ef4444", W: "#fef3c7", S: "#d6d3d1" }),

  mushroom_mid: defSprite([
    "........",
    "..RRRR..",
    ".RWRRRR.",
    ".RRRRRR.",
    "..WWWW..",
    "..SSSS..",
    "........",
    "........",
  ], { R: "#ef4444", W: "#fef3c7", S: "#d6d3d1" }),

  mushroom_low: defSprite([
    "........",
    "........",
    "........",
    "..RRRR..",
    "..WWWW..",
    "..SSSS..",
    "........",
    "........",
  ], { R: "#ef4444", W: "#fef3c7", S: "#d6d3d1" }),

  poison_mush_full: defSprite([
    "..PPPP..",
    ".PPMMPP.",
    "PPPPPPPP",
    "PMPPPPMP",
    "..MMMM..",
    "..MMMM..",
    "..dddd..",
    "........",
  ], { P: "#a855f7", M: "#62ffce", d: "#581c87" }),

  poison_mush_mid: defSprite([
    "........",
    "..PPPP..",
    ".PMPPPP.",
    ".PPPPPP.",
    "..MMMM..",
    "..dddd..",
    "........",
    "........",
  ], { P: "#a855f7", M: "#62ffce", d: "#581c87" }),

  poison_mush_low: defSprite([
    "........",
    "........",
    "........",
    "..PPPP..",
    "..MMMM..",
    "..dddd..",
    "........",
    "........",
  ], { P: "#a855f7", M: "#62ffce", d: "#581c87" }),

  flea: defSprite([
    "..CCCC..",
    ".CCYYCC.",
    ".CCCCCC.",
    "CCCCCCCC",
    "C.CCCC.C",
    "C..CC..C",
    ".C....C.",
    "........",
  ], { C: "#38bdf8", Y: "#fde047" }),

  spider: defSprite([
    "O......O",
    ".O.OO.O.",
    "OOYYYYOO",
    ".OOOOOO.",
    "O.OOOO.O",
    "O.O..O.O",
    "O......O",
    "........",
  ], { O: "#fb923c", Y: "#fef08a" }),

  scorpion: defSprite([
    ".....YY.",
    "......YY",
    "R..RR.Y.",
    ".RRRRRR.",
    "RRYRRRR.",
    ".RRRRRR.",
    "R.R..R..",
    "........",
  ], { R: "#ef4444", Y: "#facc15" }),

  // ---- Tower Defense ----
  turret_1: defSprite([
    "...CC...",
    "...CC...",
    "..SSSS..",
    ".SSCCSS.",
    ".SSSSSS.",
    ".SddddS.",
    "..dddd..",
    "........",
  ], { C: "#68dffa", S: "#94a3b8", d: "#334155" }),

  turret_2: defSprite([
    "..Y..Y..",
    "..Y..Y..",
    ".YYYYYY.",
    ".YSSSSY.",
    ".YSSSSY.",
    ".dddddd.",
    "..dddd..",
    "........",
  ], { Y: "#ffce61", S: "#e2e8f0", d: "#475569" }),

  turret_3: defSprite([
    ".P.WW.P.",
    ".P.WW.P.",
    "PPPPPPPP",
    "PRRWWWRP",
    "PRRRRRRP",
    ".dddddd.",
    "dddddddd",
    "........",
  ], { P: "#d39aff", W: "#ffffff", R: "#ef4444", d: "#3b0764" }),

  walker_enemy: defSprite([
    "..RRRR..",
    ".RYYYYR.",
    ".RRRRRR.",
    "RRRRRRRR",
    ".RRRRRR.",
    ".R....R.",
    "R......R",
    "........",
  ], { R: "#ef4444", Y: "#fef08a" }),

  spawn_gate: defSprite([
    "YYYYYYYY",
    "YOOOOOOY",
    "YO.OO.OY",
    "YO..OOOY",
    "YO..OOOY",
    "YO.OO.OY",
    "YOOOOOOY",
    "YYYYYYYY",
  ], { Y: "#ffce61", O: "#ef4444" }),

  build_cursor: defSprite([
    "CC....CC",
    "C......C",
    "........",
    "...CC...",
    "...CC...",
    "........",
    "C......C",
    "CC....CC",
  ], { C: "#62ffce" }),

  td_path: defSprite([
    "........",
    ".dd..dd.",
    ".dd..dd.",
    "........",
    "...dd...",
    "...dd...",
    "........",
    "........",
  ], { d: "#475569" }),

  td_rock: defSprite([
    "...SS...",
    "..SLLS..",
    ".SSLLSS.",
    "SSSSSSSS",
    "SSddddSS",
    ".dddddd.",
    "........",
    "........",
  ], { L: "#cbd5e1", S: "#64748b", d: "#334155" }),

  // ---- Platformer & Runner ----
  cart_runner: defSprite([
    "...YY...",
    "..YSSY..",
    ".BBBBBB.",
    "BBBBBBBW",
    "BBBBBBBB",
    ".KKKKKK.",
    ".KO..OK.",
    "........",
  ], { Y: "#facc15", S: "#ffd9b3", B: "#38bdf8", W: "#fef08a", K: "#334155", O: "#cbd5e1" }),

  cart_slide: defSprite([
    "........",
    "........",
    "........",
    ".YYBBBB.",
    "BBBBBBBW",
    ".KKKKKK.",
    ".KO..OK.",
    "........",
  ], { Y: "#facc15", B: "#38bdf8", W: "#fef08a", K: "#334155", O: "#cbd5e1" }),

  cart_shield: defSprite([
    ".MMMMMM.",
    "M..YY..M",
    "M.BBBB.M",
    "MBBBBBWM",
    "M.KKKK.M",
    "M.O..O.M",
    ".MMMMMM.",
    "........",
  ], { M: "#62ffce", Y: "#facc15", B: "#38bdf8", W: "#ffffff", K: "#334155", O: "#e2e8f0" }),

  track_rail: defSprite([
    "........",
    "LLLLLLLL",
    "SSSSSSSS",
    ".BB..BB.",
    ".BB..BB.",
    "........",
    "........",
    "........",
  ], { L: "#e2e8f0", S: "#64748b", B: "#92400e" }),

  coin: defSprite([
    "..YYYY..",
    ".YYWWYY.",
    "YYWGGWYY",
    "YYWGGWYY",
    "YYWGGWYY",
    ".YYGGYY.",
    "..YYYY..",
    "........",
  ], { Y: "#facc15", W: "#fef9c3", G: "#d97706" }),

  shield_pickup: defSprite([
    ".CCCCCC.",
    "CMMMMMMC",
    "CMWWWWMC",
    "CMWCCWMC",
    ".CMWWMC.",
    "..CMMC..",
    "...CC...",
    "........",
  ], { C: "#38bdf8", M: "#62ffce", W: "#ffffff" }),

  sawblade: defSprite([
    "...LL...",
    ".L.SS.L.",
    "..SSSS..",
    "LSSRRSSL",
    "LSSRRSSL",
    "..SSSS..",
    ".L.SS.L.",
    "...LL...",
  ], { L: "#f1f5f9", S: "#94a3b8", R: "#ef4444" }),

  climber: defSprite([
    "..CCCC..",
    ".CCWWCC.",
    "..#SS#..",
    ".BGGGG..",
    "..GGGGB.",
    "..BBBB..",
    ".B....B.",
    "........",
  ], { C: "#38bdf8", W: "#fef08a", "#": "#0f172a", S: "#ffd9b3", G: "#22c55e", B: "#475569" }),

  joust_rider: defSprite([
    "...CC...",
    "..CCCY..",
    ".YMMMM..",
    "YYMMMMM.",
    "..MMMMM.",
    "...MM...",
    "..Y..Y..",
    "........",
  ], { C: "#38bdf8", Y: "#facc15", M: "#62ffce" }),

  joust_enemy: defSprite([
    "...RR...",
    "..YRRR..",
    "..RRRRYY",
    ".RRRRRYY",
    ".RRRRR..",
    "...RR...",
    "..Y..Y..",
    "........",
  ], { R: "#ef4444", Y: "#fb923c" }),

  joust_egg: defSprite([
    "...GG...",
    "..GYYG..",
    ".GGGGGG.",
    ".GGYGGG.",
    ".GGGGYG.",
    "..GGGG..",
    "........",
    "........",
  ], { G: "#4ade80", Y: "#fef08a" }),

  lava_wave: defSprite([
    "........",
    ".YY..YY.",
    "OYYOOYYO",
    "OOOOOOOO",
    "RORRRROR",
    "RRRRRRRR",
    "RRRRRRRR",
    "........",
  ], { Y: "#fef08a", O: "#fb923c", R: "#dc2626" }),

  lemming_right: defSprite([
    "..GGGG..",
    ".GGGGGG.",
    "..SS#...",
    "..BBBB..",
    "..BBBB..",
    "..BBBB..",
    "..B..B..",
    "...B..B.",
  ], { G: "#4ade80", S: "#ffd9b3", "#": "#0f172a", B: "#38bdf8" }),

  lemming_left: defSprite([
    "..GGGG..",
    ".GGGGGG.",
    "...#SS..",
    "..BBBB..",
    "..BBBB..",
    "..BBBB..",
    "..B..B..",
    ".B..B...",
  ], { G: "#4ade80", S: "#ffd9b3", "#": "#0f172a", B: "#38bdf8" }),

  lemming_fall: defSprite([
    ".YYYYYY.",
    "Y.Y..Y.Y",
    "..GGGG..",
    "..#SS#..",
    ".BBBBBB.",
    "..BBBB..",
    "..B..B..",
    "........",
  ], { Y: "#facc15", G: "#4ade80", S: "#ffd9b3", "#": "#0f172a", B: "#38bdf8" }),

  lemming_block: defSprite([
    "..GGGG..",
    "..#SS#..",
    "RRRRRRRR",
    "R.BBBB.R",
    "..BBBB..",
    "..BBBB..",
    ".BB..BB.",
    "........",
  ], { G: "#4ade80", S: "#ffd9b3", "#": "#0f172a", R: "#ef4444", B: "#38bdf8" }),

  lemming_build: defSprite([
    "..GGGG..",
    "..SS#...",
    "..BBBBY.",
    "..BBBBYY",
    "..BBBB..",
    "..B..B..",
    "....YYYY",
    "........",
  ], { G: "#4ade80", S: "#ffd9b3", "#": "#0f172a", B: "#38bdf8", Y: "#f59e0b" }),

  lemming_dig: defSprite([
    "..GGGG..",
    "..#SS#..",
    ".BBBBBB.",
    "..BBBB..",
    "..B..B..",
    ".LL..LL.",
    "..LLLL..",
    "........",
  ], { G: "#4ade80", S: "#ffd9b3", "#": "#0f172a", B: "#38bdf8", L: "#cbd5e1" }),

  hatch: defSprite([
    "SSSSSSSS",
    "SYYYYYYS",
    "S######S",
    "S######S",
    "S.S..S.S",
    "S......S",
    "........",
    "........",
  ], { S: "#94a3b8", Y: "#facc15", "#": "#0f172a" }),

  steel_block: defSprite([
    "LLLLLLLL",
    "LSSSSSSL",
    "LSdSSdSL",
    "LSSSSSSL",
    "LSSSSSSL",
    "LSdSSdSL",
    "LSSSSSSL",
    "dddddddd",
  ], { L: "#cbd5e1", S: "#64748b", d: "#1e293b" }),

  frog: defSprite([
    ".W....W.",
    "W#G..G#W",
    ".GGGGGG.",
    "GGGGGGGG",
    ".GGMMGG.",
    "G.GGGG.G",
    "G......G",
    "........",
  ], { G: "#22c55e", M: "#86efac", W: "#ffffff", "#": "#0f172a" }),

  log_raft: defSprite([
    "........",
    "BBBBBBBB",
    "YYYYYYYY",
    "BBYBBYBB",
    "BBBBBBBB",
    "dddddddd",
    "........",
    "........",
  ], { B: "#92400e", Y: "#d97706", d: "#451a03" }),

  turtle: defSprite([
    "........",
    "..GGGG..",
    ".GMMMMG.",
    "GGMGMMGG",
    ".GMMMMG.",
    "G.GGGG.G",
    "........",
    "........",
  ], { G: "#15803d", M: "#4ade80" }),

  car: defSprite([
    "........",
    "..RRRR..",
    ".RCCCCR.",
    "RRRRRRRR",
    "YRRRRRRY",
    ".KK..KK.",
    "........",
    "........",
  ], { R: "#ef4444", C: "#68dffa", Y: "#fef08a", K: "#1e293b" }),

  bike_rider: defSprite([
    "...YY...",
    "..RYY...",
    "..RRR...",
    ".RRCCRR.",
    ".K....K.",
    "KWK..KWK",
    ".K....K.",
    "........",
  ], { Y: "#facc15", R: "#ef4444", C: "#38bdf8", K: "#1e293b", W: "#cbd5e1" }),

  checkered_flag: defSprite([
    ".BWWWWWW",
    ".BW#W#W#",
    ".B#W#W#W",
    ".BW#W#W#",
    ".B......",
    ".B......",
    ".B......",
    "BBB.....",
  ], { B: "#cbd5e1", W: "#ffffff", "#": "#1e293b" }),

  marble_orb: defSprite([
    "..CCCC..",
    ".CWWCCC.",
    "CWCCCCCC",
    "CCCCCCCC",
    "CCCCCBBC",
    "CCCBBBBC",
    ".CBBBBC.",
    "..BBBB..",
  ], { C: "#38bdf8", W: "#ffffff", B: "#1d4ed8" }),

  crystal_gem: defSprite([
    "...CC...",
    "..CWWC..",
    ".CWCCWC.",
    "CWCCCCWC",
    ".CCCCCC.",
    "..CCCC..",
    "...CC...",
    "........",
  ], { C: "#68dffa", W: "#ffffff" }),

  // ---- Tetromino & Blobs ----
  tetro_active: defSprite([
    "WWWWWWWW",
    "WMMMMMMd",
    "WMCCCCMd",
    "WMCCCCMd",
    "WMCCCCMd",
    "WMCCCCMd",
    "WMMMMMMd",
    "dddddddd",
  ], { W: "#ccfbf1", M: "#62ffce", C: "#2dd4bf", d: "#0f766e" }),

  tetro_locked: defSprite([
    "LLLLLLLL",
    "LBBBBBBd",
    "LBSSSSBd",
    "LBSSSSBd",
    "LBSSSSBd",
    "LBSSSSBd",
    "LBBBBBBd",
    "dddddddd",
  ], { L: "#93c5fd", B: "#3b82f6", S: "#60a5fa", d: "#1e3a8a" }),

  blob_red: defSprite([
    "..RRRR..",
    ".RWRRRR.",
    "RRRRRRRR",
    "R#WRR#WR",
    "RRRRRRRR",
    "RRRRRRRR",
    ".RRRRRR.",
    "..dddd..",
  ], { R: "#fb7185", W: "#ffffff", "#": "#18181b", d: "#be123c" }),

  blob_green: defSprite([
    "..GGGG..",
    ".GWGGGG.",
    "GGGGGGGG",
    "G#WGG#WG",
    "GGGGGGGG",
    "GGGGGGGG",
    ".GGGGGG.",
    "..dddd..",
  ], { G: "#4ade80", W: "#ffffff", "#": "#14532d", d: "#15803d" }),

  blob_blue: defSprite([
    "..BBBB..",
    ".BWBBBB.",
    "BBBBBBBB",
    "B#WBB#WB",
    "BBBBBBBB",
    "BBBBBBBB",
    ".BBBBBB.",
    "..dddd..",
  ], { B: "#60a5fa", W: "#ffffff", "#": "#1e3a8a", d: "#1d4ed8" }),

  blob_yellow: defSprite([
    "..YYYY..",
    ".YWYYYY.",
    "YYYYYYYY",
    "Y#WYY#WY",
    "YYYYYYYY",
    "YYYYYYYY",
    ".YYYYYY.",
    "..dddd..",
  ], { Y: "#facc15", W: "#ffffff", "#": "#713f12", d: "#ca8a04" }),

  blob_gray: defSprite([
    "..SSSS..",
    ".SWSSSS.",
    "SSSSSSSS",
    "S#WSS#WS",
    "SSSSSSSS",
    "SSSSSSSS",
    ".SSSSSS.",
    "..dddd..",
  ], { S: "#94a3b8", W: "#ffffff", "#": "#1e293b", d: "#475569" }),

  // ---- Artillery & Tank ----
  artillery_left: defSprite([
    ".....CC.",
    "....CC..",
    "..CCCC..",
    ".CCCCCC.",
    ".BBBBBB.",
    ".KK..KK.",
    "KWWKKWWK",
    ".KK..KK.",
  ], { C: "#68dffa", B: "#0284c7", K: "#1e293b", W: "#cbd5e1" }),

  artillery_right: defSprite([
    ".RR.....",
    "..RR....",
    "..RRRR..",
    ".RRRRRR.",
    ".dddddd.",
    ".KK..KK.",
    "KWWKKWWK",
    ".KK..KK.",
  ], { R: "#ff725c", d: "#b91c1c", K: "#1e293b", W: "#cbd5e1" }),

  missile_silo: defSprite([
    "...WW...",
    "..RRRR..",
    "..WWWW..",
    ".SSWWSS.",
    "SSSSSSSS",
    "SddSSddS",
    "dddddddd",
    "........",
  ], { W: "#f8fafc", R: "#ef4444", S: "#94a3b8", d: "#475569" }),

  silo_ruin: defSprite([
    "........",
    "........",
    "..O..S..",
    ".S.OR.S.",
    "SSddddSS",
    "dddddddd",
    "........",
    "........",
  ], { O: "#fb923c", R: "#ef4444", S: "#64748b", d: "#334155" }),

  city_skyline: defSprite([
    "....BB..",
    ".BB.BYB.",
    ".BY.BBB.",
    ".BB.BYBB",
    "BBYBBBBY",
    "BBBBBBBB",
    "dddddddd",
    "........",
  ], { B: "#38bdf8", Y: "#fef08a", d: "#1e3a8a" }),

  city_rubble: defSprite([
    "........",
    "........",
    "........",
    "...SS...",
    ".SSddSS.",
    "SddddddS",
    "dddddddd",
    "........",
  ], { S: "#64748b", d: "#334155" }),

  warhead: defSprite([
    "..O..O..",
    "...OO...",
    "..WWWW..",
    "..WWWW..",
    "..RRRR..",
    "...RR...",
    "...RR...",
    "........",
  ], { O: "#fb923c", W: "#e2e8f0", R: "#ef4444" }),

  interceptor: defSprite([
    "...CC...",
    "..CWWC..",
    "..WWWW..",
    "..WWWW..",
    ".CWWWWC.",
    "...OO...",
    "..OYYO..",
    "........",
  ], { C: "#68dffa", W: "#ffffff", O: "#fb923c", Y: "#fef08a" }),

  aim_reticle: defSprite([
    "...YY...",
    "..Y..Y..",
    ".Y....Y.",
    "Y..WW..Y",
    "Y..WW..Y",
    ".Y....Y.",
    "..Y..Y..",
    "...YY...",
  ], { Y: "#ffce61", W: "#ffffff" }),

  tank_player: defSprite([
    "...CC...",
    "KK.CC.KK",
    "KKCCCCKK",
    "KKCWWCKK",
    "KKCCCCKK",
    "KKCCCCKK",
    "KK....KK",
    "........",
  ], { C: "#34d399", W: "#a7f3d0", K: "#334155" }),

  tank_enemy: defSprite([
    "KK....KK",
    "KKRRRRKK",
    "KKRRRRKK",
    "KKRYYRKK",
    "KKRRRRKK",
    "KK.RR.KK",
    "...RR...",
    "........",
  ], { R: "#ef4444", Y: "#fef08a", K: "#334155" }),

  sling_post: defSprite([
    ".B....B.",
    ".B....B.",
    "..B..B..",
    "...BB...",
    "...BB...",
    "...BB...",
    "..BBBB..",
    "........",
  ], { B: "#d97706" }),

  target_bullseye: defSprite([
    "..RRRR..",
    ".RWWWWR.",
    "RWWRRWWR",
    "RWRYYRWR",
    "RWRYYRWR",
    "RWWRRWWR",
    ".RWWWWR.",
    "..RRRR..",
  ], { R: "#ef4444", W: "#ffffff", Y: "#facc15" }),

  // ---- Submarine & Sonar ----
  ocean_wave: defSprite([
    "........",
    "........",
    ".CC..CC.",
    "C..CC..C",
    "........",
    "..dd..dd",
    "........",
    "........",
  ], { C: "#2563eb", d: "#1d4ed8" }),

  sonar_reticle: defSprite([
    "...MM...",
    ".M.MM.M.",
    "..M..M..",
    "MM.WW.MM",
    "MM.WW.MM",
    "..M..M..",
    ".M.MM.M.",
    "...MM...",
  ], { M: "#62ffce", W: "#ffffff" }),

  submarine: defSprite([
    "....Y...",
    "....YY..",
    "...YYYY.",
    ".YYYYYYY",
    "YYCYYCYY",
    ".YYYYYYY",
    "........",
    "........",
  ], { Y: "#facc15", C: "#38bdf8" }),

  submarine_p2: defSprite([
    "...R....",
    "..RR....",
    ".RRRR...",
    "RRRRRRR.",
    "RRYRRYRR",
    "RRRRRRR.",
    "........",
    "........",
  ], { R: "#fb7185", Y: "#fef08a" }),

  sonar_decoy: defSprite([
    "...RR...",
    "...WW...",
    "..RRRR..",
    "..WWWW..",
    ".CCCCCC.",
    "..CCCC..",
    "........",
    "........",
  ], { R: "#ef4444", W: "#ffffff", C: "#38bdf8" }),

  depth_charge: defSprite([
    "C..WW..C",
    ".CWWWWC.",
    "..OOOO..",
    "WWOOOOOW",
    "WWOOOOOW",
    "..OOOO..",
    ".CWWWWC.",
    "C..WW..C",
  ], { C: "#68dffa", W: "#ffffff", O: "#fb923c" }),

  ping_direct: defSprite([
    "..RRRR..",
    ".RYYYYR.",
    "RYWWWWYR",
    "RYWRRWYR",
    "RYWRRWYR",
    "RYWWWWYR",
    ".RYYYYR.",
    "..RRRR..",
  ], { R: "#ef4444", Y: "#facc15", W: "#ffffff" }),

  ping_hot: defSprite([
    "..OOOO..",
    ".O....O.",
    "O..YY..O",
    "O.YWWY.O",
    "O.YWWY.O",
    "O..YY..O",
    ".O....O.",
    "..OOOO..",
  ], { O: "#fb923c", Y: "#facc15", W: "#fff9e6" }),

  ping_warm: defSprite([
    "..YYYY..",
    ".Y....Y.",
    "Y......Y",
    "Y..YY..Y",
    "Y..YY..Y",
    "Y......Y",
    ".Y....Y.",
    "..YYYY..",
  ], { Y: "#ffce61" }),

  ping_cool: defSprite([
    "........",
    "..CCCC..",
    ".C....C.",
    ".C.CC.C.",
    ".C.CC.C.",
    ".C....C.",
    "..CCCC..",
    "........",
  ], { C: "#68dffa" }),

  ping_cold: defSprite([
    "........",
    "........",
    "...CC...",
    "..C..C..",
    "..C..C..",
    "...CC...",
    "........",
    "........",
  ], { C: "#60a5fa" }),

  ping_flash: defSprite([
    "..PPPP..",
    ".P....P.",
    "....PP..",
    "...PP...",
    "...PP...",
    "........",
    "...WW...",
    "........",
  ], { P: "#d39aff", W: "#ffffff" }),

  seamount: defSprite([
    "...SS...",
    "..SSSS..",
    ".SSddSS.",
    "SSddddSS",
    "SddddddS",
    "dddddddd",
    "dddddddd",
    "........",
  ], { S: "#475569", d: "#1e293b" }),

  // ---- Lander ----
  lunar_lander: defSprite([
    "..GGGG..",
    ".GCCCCG.",
    ".GGGGGG.",
    "WWGGGGWW",
    "..GGGG..",
    ".S....S.",
    "S......S",
    "SS....SS",
  ], { G: "#facc15", C: "#68dffa", W: "#e2e8f0", S: "#94a3b8" }),

  thruster_flame: defSprite([
    "..WWWW..",
    ".WYYYYW.",
    ".OYYYYO.",
    "..OOOO..",
    "..ORRO..",
    "...RR...",
    "...R....",
    "........",
  ], { W: "#ffffff", Y: "#fef08a", O: "#fb923c", R: "#ef4444" }),

  crash_blast: defSprite([
    "R..OO..R",
    ".ROYYOR.",
    "OYYWWYYO",
    "OYWWWWYO",
    "OYYWWYYO",
    ".ROYYOR.",
    "R..OO..R",
    "........",
  ], { R: "#ef4444", O: "#fb923c", Y: "#facc15", W: "#ffffff" }),

  pad_1x: defSprite([
    "........",
    "........",
    "........",
    "C......C",
    "CCCCCCCC",
    "SSSSSSSS",
    ".S....S.",
    "........",
  ], { C: "#68dffa", S: "#64748b" }),

  pad_2x: defSprite([
    "........",
    "........",
    "M......M",
    "Y......Y",
    "YYYYYYYY",
    "MMMMMMMM",
    ".Y....Y.",
    "........",
  ], { M: "#62ffce", Y: "#ffce61" }),

  moon_peak: defSprite([
    "...LL...",
    "..LLLL..",
    ".LLSSLL.",
    ".LSSSSS.",
    "SSSdSSSS",
    "SSSSSSSS",
    "dddddddd",
    "........",
  ], { L: "#e2e8f0", S: "#94a3b8", d: "#475569" }),

  moon_crust: defSprite([
    "SSSSSSSS",
    "SSddSSSS",
    "SSddSSSS",
    "SSSSSSSS",
    "SSSSSdSS",
    "SddSSSSS",
    "dddddddd",
    "dddddddd",
  ], { S: "#64748b", d: "#334155" }),

  star_dot: defSprite([
    "........",
    "........",
    "...W....",
    "..WWW...",
    "...W....",
    "........",
    "........",
    "........",
  ], { W: "#e2e8f0" }),

  helicopter: defSprite([
    "LLLLLLLL",
    "...SS...",
    "..CCCC..",
    "SSCCWWCC",
    ".SCCCCCC",
    "...CC...",
    ".SSSSSS.",
    "........",
  ], { L: "#facc15", S: "#94a3b8", C: "#38bdf8", W: "#e0f2fe" }),

  space_probe: defSprite([
    "...WW...",
    "..CCCC..",
    "YYCCCCYY",
    "YYCWWCYY",
    "..CCCC..",
    "...OO...",
    "........",
    "........",
  ], { W: "#ffffff", C: "#68dffa", Y: "#ffce61", O: "#fb923c" }),

  gravity_well: defSprite([
    "..PPPP..",
    ".PPCCPP.",
    "PPCWWCPP",
    "PCW##WCP",
    "PCW##WCP",
    "PPCWWCPP",
    ".PPCCPP.",
    "..PPPP..",
  ], { P: "#a855f7", C: "#c084fc", W: "#f3e8ff", "#": "#1e1b4b" }),

  // ---- Minesweeper & Logic ----
  hidden_tile: defSprite([
    "LLLLLLLL",
    "LSSSSSSd",
    "LSSSSSSd",
    "LSSSSSSd",
    "LSSSSSSd",
    "LSSSSSSd",
    "LSSSSSSd",
    "dddddddd",
  ], { L: "#64748b", S: "#3b5280", d: "#1e293b" }),

  flag_red: defSprite([
    "..RRRR..",
    "..RRRRR.",
    "..RRRR..",
    "..W.....",
    "..W.....",
    "..W.....",
    ".WWW....",
    "........",
  ], { R: "#ef4444", W: "#e2e8f0" }),

  question_mark: defSprite([
    "..YYYY..",
    ".YY..YY.",
    ".....YY.",
    "...YYY..",
    "...YY...",
    "........",
    "...YY...",
    "........",
  ], { Y: "#ffce61" }),

  sea_mine: defSprite([
    "...KK...",
    ".K.KK.K.",
    "..KKKK..",
    "KKWKKKKK",
    "KKKKKKKK",
    "..KKKK..",
    ".K.KK.K.",
    "...KK...",
  ], { K: "#cbd5e1", W: "#ef4444" }),

  sea_mine_boom: defSprite([
    "R..YY..R",
    ".RYYYYR.",
    "RYWWWWYR",
    "RYWKKWYR",
    "RYWKKWYR",
    "RYWWWWYR",
    ".RYYYYR.",
    "R..YY..R",
  ], { R: "#ef4444", Y: "#facc15", W: "#ffffff", K: "#18181b" }),

  wrong_flag: defSprite([
    "R......R",
    ".R....R.",
    "..RRRR..",
    "...RR...",
    "...RR...",
    "..RRRR..",
    ".R....R.",
    "R......R",
  ], { R: "#ff4864" }),

  pine_tree: defSprite([
    "...GG...",
    "..GGGG..",
    ".GGMMGG.",
    "..GGGG..",
    ".GGGGGG.",
    "GGGGGGGG",
    "...BB...",
    "..BBBB..",
  ], { G: "#16a34a", M: "#4ade80", B: "#92400e" }),

  camp_tent: defSprite([
    "...YY...",
    "..YYYY..",
    ".YYOOYY.",
    ".YOOOOY.",
    "YYO##OYY",
    "YYO##OYY",
    "GGGGGGGG",
    "........",
  ], { Y: "#fef08a", O: "#f59e0b", "#": "#451a03", G: "#16a34a" }),

  tent_alert: defSprite([
    "...RR...",
    "..RRRR..",
    ".RRYYRR.",
    ".RYYYYR.",
    "RRY##YRR",
    "RRY##YRR",
    "RRRRRRRR",
    "........",
  ], { R: "#ef4444", Y: "#fef08a", "#": "#450a0a" }),

  lantern_lit: defSprite([
    "...BB...",
    "..YYYY..",
    ".YWWWWY.",
    ".YWYYWY.",
    ".YWWWWY.",
    "..YYYY..",
    "...BB...",
    "........",
  ], { B: "#92400e", Y: "#facc15", W: "#fff9e6" }),

  shutter: defSprite([
    "BBBBBBBB",
    "BYYYYYYB",
    "BBBBBBBB",
    "BYYYYYYB",
    "BBBBBBBB",
    "BYYYYYYB",
    "BBBBBBBB",
    "dddddddd",
  ], { B: "#78350f", Y: "#b45309", d: "#451a03" }),

  grass_tuft: defSprite([
    "........",
    "........",
    "........",
    ".G..G...",
    ".G.GG.G.",
    "GGGGGGG.",
    "........",
    "........",
  ], { G: "#22c55e" }),

  // ---- Horde & Brawler ----
  brawler_mage: defSprite([
    "...CC...",
    "..CCCC..",
    ".CCCCCC.",
    "..#SS#Y.",
    ".CCCCCCY",
    "..CCCC.Y",
    "..C..C..",
    ".BB..BB.",
  ], { C: "#38bdf8", "#": "#0f172a", S: "#ffd9b3", Y: "#ffce61", B: "#1e40af" }),

  brawler_mech: defSprite([
    "..MMMM..",
    ".MCCCCM.",
    "WMMMMMMW",
    "WMMMMMMW",
    "..MMMM..",
    "..M..M..",
    ".KK..KK.",
    "........",
  ], { M: "#62ffce", C: "#0ea5e9", W: "#facc15", K: "#334155" }),

  bat: defSprite([
    "........",
    "P......P",
    "PP.PP.PP",
    "PPRPPPPR",
    ".PPPPPP.",
    "..P..P..",
    "........",
    "........",
  ], { P: "#a855f7", R: "#ef4444" }),

  zombie: defSprite([
    "..GGGG..",
    ".G#GG#G.",
    "..GGGG..",
    "GGGGGGGG",
    "..BBBB..",
    "..BBBB..",
    "..G..G..",
    ".KK..KK.",
  ], { G: "#84cc16", "#": "#18181b", B: "#475569", K: "#1e293b" }),

  ogre: defSprite([
    "W..RR..W",
    ".RRRRRR.",
    ".R#YY#R.",
    "RRRRRRRR",
    "RRRRRRRR",
    ".RRRRRR.",
    ".RR..RR.",
    "KK....KK",
  ], { W: "#f8fafc", R: "#dc2626", "#": "#18181b", Y: "#facc15", K: "#450a0a" }),

  wolf: defSprite([
    ".S....S.",
    ".SS..SS.",
    ".SSSSSS.",
    "SSYSSYSS",
    ".SSSSSS.",
    "..S..S..",
    ".S....S.",
    "........",
  ], { S: "#94a3b8", Y: "#facc15" }),

  bull: defSprite([
    "W......W",
    "WWBBBBWW",
    ".BBYYBB.",
    ".BBBBBB.",
    "BBBBBBBB",
    ".BB..BB.",
    ".K....K.",
    "........",
  ], { W: "#f8fafc", B: "#b45309", Y: "#ef4444", K: "#451a03" }),

  wasp: defSprite([
    ".W....W.",
    "..WYYW..",
    "..#YY#..",
    ".YYYYYY.",
    "..####..",
    "...YY...",
    "....#...",
    "........",
  ], { W: "#e0f2fe", Y: "#facc15", "#": "#18181b" }),

  gem_xp: defSprite([
    "...CC...",
    "..CWWC..",
    ".CWWWWC.",
    "CWCCCCWC",
    ".CCCCCC.",
    "..CCCC..",
    "...CC...",
    "........",
  ], { C: "#38bdf8", W: "#ffffff" }),

  heart_pickup: defSprite([
    "........",
    ".RR..RR.",
    "RWRRRRWR",
    "RRRRRRRR",
    ".RRRRRR.",
    "..RRRR..",
    "...RR...",
    "........",
  ], { R: "#fb7185", W: "#fecdd3" }),

  magnet_pickup: defSprite([
    ".SS..SS.",
    ".RR..RR.",
    ".RR..RR.",
    ".RR..RR.",
    ".RRRRRR.",
    "..RRRR..",
    "........",
    "........",
  ], { S: "#e2e8f0", R: "#ef4444" }),

  gift_chest: defSprite([
    "..Y..Y..",
    ".YYYYYY.",
    "RRYYRRRR",
    "RRRRRRRR",
    "RRYYRRRR",
    "RRYYRRRR",
    "RRRRRRRR",
    "........",
  ], { Y: "#facc15", R: "#ef4444" }),

  hostage: defSprite([
    "...SS...",
    "..SSSS..",
    "S.YYYY.S",
    ".SYYYY..",
    "..YYYY..",
    "..B..B..",
    "..B..B..",
    "........",
  ], { S: "#ffd9b3", Y: "#facc15", B: "#38bdf8" }),

  // ---- Sim & Sandbox ----
  fish_right: defSprite([
    "........",
    "....OO..",
    "O..OOOO.",
    "OO.OO#WO",
    "OO.OOOOO",
    "O..OOOO.",
    "....OO..",
    "........",
  ], { O: "#fb923c", "#": "#0f172a", W: "#ffffff" }),

  fish_left: defSprite([
    "........",
    "..CC....",
    ".CCCC..C",
    "CW#CC.CC",
    "CCCCC.CC",
    ".CCCC..C",
    "..CC....",
    "........",
  ], { C: "#38bdf8", "#": "#0f172a", W: "#ffffff" }),

  fish_hungry: defSprite([
    "........",
    "...YY...",
    "Y.YYYY..",
    "YYY#Y...",
    "YYYYYY..",
    "Y.YYYY..",
    "...YY...",
    "........",
  ], { Y: "#facc15", "#": "#0f172a" }),

  kelp_plant: defSprite([
    "...G....",
    "..GG....",
    "...GG...",
    "..GG.G..",
    "...GG...",
    "..GG....",
    "..GGG...",
    "........",
  ], { G: "#22c55e" }),

  flame_fire: defSprite([
    "...O....",
    "..OO.O..",
    ".OOYYOO.",
    ".OYYYYO.",
    "OOYWWYOO",
    "OOYYYYOO",
    ".OOOOOO.",
    "........",
  ], { O: "#ef4444", Y: "#facc15", W: "#fff9e6" }),

  tree_dense: defSprite([
    "..GGGG..",
    ".GGMMGG.",
    "GGGGGGGG",
    "GGGMMGGG",
    ".GGGGGG.",
    "...BB...",
    "..BBBB..",
    "........",
  ], { G: "#15803d", M: "#4ade80", B: "#78350f" }),

  brush_scrub: defSprite([
    "........",
    "........",
    "..G..Y..",
    ".GYYGYG.",
    "GGGGGGGG",
    ".BBBBBB.",
    "........",
    "........",
  ], { G: "#65a30d", Y: "#a3e635", B: "#78350f" }),

  firebreak: defSprite([
    "........",
    "BBBBBBBB",
    "dddddddd",
    "BBBBBBBB",
    "dddddddd",
    "BBBBBBBB",
    "........",
    "........",
  ], { B: "#92400e", d: "#451a03" }),

  person_healthy: defSprite([
    "...CC...",
    "...CC...",
    "..CCCC..",
    ".CCCCCC.",
    "..CCCC..",
    "..C..C..",
    "..C..C..",
    "........",
  ], { C: "#38bdf8" }),

  person_infected: defSprite([
    "...RR...",
    "..RYYR..",
    ".RRRRRR.",
    "RRYRRRYR",
    ".RRRRRR.",
    "..R..R..",
    "..R..R..",
    "........",
  ], { R: "#ef4444", Y: "#fef08a" }),

  person_recovered: defSprite([
    "........",
    "...MM...",
    "..MMMM..",
    ".MMWWMM.",
    "..MMMM..",
    "...MM...",
    "........",
    "........",
  ], { M: "#62ffce", W: "#ffffff" }),

  ant_worker: defSprite([
    "........",
    ".B....B.",
    "..B..B..",
    ".BBBBBB.",
    "..B..B..",
    ".B....B.",
    "........",
    "........",
  ], { B: "#f59e0b" }),

  ant_carry: defSprite([
    "...GG...",
    ".B.GG.B.",
    "..B..B..",
    ".BBBBBB.",
    "..B..B..",
    ".B....B.",
    "........",
    "........",
  ], { G: "#4ade80", B: "#f59e0b" }),

  ant_nest: defSprite([
    "........",
    "...BB...",
    "..BBBB..",
    ".BB##BB.",
    "BBB##BBB",
    "BBBBBBBB",
    "dddddddd",
    "........",
  ], { B: "#d97706", "#": "#451a03", d: "#78350f" }),

  elevator_car: defSprite([
    ".YYYYYY.",
    "YCCCCCCY",
    "YCWWWWCY",
    "YCWWWWCY",
    "YCCCCCCY",
    "YSSSSSSY",
    ".YYYYYY.",
    "........",
  ], { Y: "#facc15", C: "#38bdf8", W: "#e0f2fe", S: "#475569" }),

  machine_emitter: defSprite([
    "SSSSSSSS",
    "SCCCCCCs",
    ".SCCCCs.",
    "..SCCs..",
    "...CC...",
    "..CWWC..",
    "........",
    "........",
  ], { S: "#94a3b8", s: "#475569", C: "#38bdf8", W: "#ffffff" }),

  machine_hopper: defSprite([
    "Y......Y",
    "YY....YY",
    ".YY..YY.",
    "..YYYY..",
    "..YGGY..",
    "..YYYY..",
    "........",
    "........",
  ], { Y: "#facc15", G: "#d97706" }),

  machine_furnace: defSprite([
    ".SSSSSS.",
    "SSOOOOSS",
    "SOYYYYOS",
    "SOYWWYOS",
    "SSOOOOSS",
    "SSSSSSSS",
    "dddddddd",
    "........",
  ], { S: "#64748b", O: "#ef4444", Y: "#facc15", W: "#ffffff", d: "#334155" }),

  belt_right: defSprite([
    "........",
    "..C..C..",
    "...C..C.",
    "CCCCCCC.",
    "...C..C.",
    "..C..C..",
    "........",
    "........",
  ], { C: "#68dffa" }),

  belt_left: defSprite([
    "........",
    "..C..C..",
    ".C..C...",
    ".CCCCCCC",
    ".C..C...",
    "..C..C..",
    "........",
    "........",
  ], { C: "#68dffa" }),

  domino_tile: defSprite([
    "..WWWW..",
    "..W#WW..",
    "..WWWW..",
    "..####..",
    "..WWWW..",
    "..WW#W..",
    "..WWWW..",
    "........",
  ], { W: "#f8fafc", "#": "#1e293b" }),

  truck: defSprite([
    "........",
    ".YYYY...",
    ".YYYYCC.",
    "YYYYYCCC",
    "YYYYYYYY",
    ".KK..KK.",
    "........",
    "........",
  ], { Y: "#facc15", C: "#68dffa", K: "#1e293b" }),

  car_right: defSprite([
    "........",
    "..RRRR..",
    ".RRRCCR.",
    "RRRRRRRY",
    ".RRRCCR.",
    "..RRRR..",
    "........",
    "........",
  ], { R: "#fb7185", C: "#68dffa", Y: "#fef08a" }),

  car_left: defSprite([
    "........",
    "..RRRR..",
    ".RCCRRR.",
    "YRRRRRRR",
    ".RCCRRR.",
    "..RRRR..",
    "........",
    "........",
  ], { R: "#fb7185", C: "#68dffa", Y: "#fef08a" }),

  car_up: defSprite([
    "...YY...",
    "..RRRR..",
    ".RCCCCR.",
    ".RRRRRR.",
    ".RRRRRR.",
    "..RRRR..",
    "........",
    "........",
  ], { R: "#fb7185", C: "#68dffa", Y: "#fef08a" }),

  car_down: defSprite([
    "........",
    "..RRRR..",
    ".RRRRRR.",
    ".RRRRRR.",
    ".RCCCCR.",
    "..RRRR..",
    "...YY...",
    "........",
  ], { R: "#fb7185", C: "#68dffa", Y: "#fef08a" }),

  signal_ns: defSprite([
    "...GG...",
    "..GGGG..",
    "...GG...",
    "...SS...",
    "...GG...",
    "..GGGG..",
    "...GG...",
    "........",
  ], { G: "#62ffce", S: "#475569" }),

  signal_ew: defSprite([
    "........",
    "........",
    ".G....G.",
    "GGSSSSGG",
    ".G....G.",
    "........",
    "........",
    "........",
  ], { G: "#ffce61", S: "#475569" }),

  pipe_v: defSprite([
    "..SLLS..",
    "..SLLS..",
    "..SLLS..",
    "..SLLS..",
    "..SLLS..",
    "..SLLS..",
    "..SLLS..",
    "..SLLS..",
  ], { S: "#475569", L: "#94a3b8" }),

  pipe_h: defSprite([
    "........",
    "........",
    "SSSSSSSS",
    "LLLLLLLL",
    "LLLLLLLL",
    "SSSSSSSS",
    "........",
    "........",
  ], { S: "#475569", L: "#94a3b8" }),

  pipe_ne: defSprite([
    "..SLLS..",
    "..SLLS..",
    "..SLLSSS",
    "..SLLLLL",
    "..SSLLLL",
    "...SSSSS",
    "........",
    "........",
  ], { S: "#475569", L: "#94a3b8" }),

  pipe_se: defSprite([
    "........",
    "........",
    "...SSSSS",
    "..SSLLLL",
    "..SLLLLL",
    "..SLLSSS",
    "..SLLS..",
    "..SLLS..",
  ], { S: "#475569", L: "#94a3b8" }),

  pipe_sw: defSprite([
    "........",
    "........",
    "SSSSS...",
    "LLLLSS..",
    "LLLLLS..",
    "SSSLLS..",
    "..SLLS..",
    "..SLLS..",
  ], { S: "#475569", L: "#94a3b8" }),

  pipe_nw: defSprite([
    "..SLLS..",
    "..SLLS..",
    "SSSLLS..",
    "LLLLLS..",
    "LLLLSS..",
    "SSSSS...",
    "........",
    "........",
  ], { S: "#475569", L: "#94a3b8" }),

  pipe_cross: defSprite([
    "..SLLS..",
    "..SLLS..",
    "SSSLLSSS",
    "LLLLLLLL",
    "LLLLLLLL",
    "SSSLLSSS",
    "..SLLS..",
    "..SLLS..",
  ], { S: "#475569", L: "#94a3b8" }),

  pipe_wet_v: defSprite([
    "..BWWB..",
    "..BWWB..",
    "..BWWB..",
    "..BWWB..",
    "..BWWB..",
    "..BWWB..",
    "..BWWB..",
    "..BWWB..",
  ], { B: "#0284c7", W: "#68dffa" }),

  pipe_wet_h: defSprite([
    "........",
    "........",
    "BBBBBBBB",
    "WWWWWWWW",
    "WWWWWWWW",
    "BBBBBBBB",
    "........",
    "........",
  ], { B: "#0284c7", W: "#68dffa" }),

  pipe_wet_ne: defSprite([
    "..BWWB..",
    "..BWWB..",
    "..BWWBBB",
    "..BWWWWW",
    "..BBWWWW",
    "...BBBBB",
    "........",
    "........",
  ], { B: "#0284c7", W: "#68dffa" }),

  pipe_wet_se: defSprite([
    "........",
    "........",
    "...BBBBB",
    "..BBWWWW",
    "..BWWWWW",
    "..BWWBBB",
    "..BWWB..",
    "..BWWB..",
  ], { B: "#0284c7", W: "#68dffa" }),

  pipe_wet_sw: defSprite([
    "........",
    "........",
    "BBBBB...",
    "WWWWBB..",
    "WWWWWB..",
    "BBBWWB..",
    "..BWWB..",
    "..BWWB..",
  ], { B: "#0284c7", W: "#68dffa" }),

  pipe_wet_nw: defSprite([
    "..BWWB..",
    "..BWWB..",
    "BBBWWB..",
    "WWWWWB..",
    "WWWWBB..",
    "BBBBB...",
    "........",
    "........",
  ], { B: "#0284c7", W: "#68dffa" }),

  pipe_wet_cross: defSprite([
    "..BWWB..",
    "..BWWB..",
    "BBBWWBBB",
    "WWWWWWWW",
    "WWWWWWWW",
    "BBBWWBBB",
    "..BWWB..",
    "..BWWB..",
  ], { B: "#0284c7", W: "#68dffa" }),

  track_fork: defSprite([
    "CY....YC",
    ".CY..YC.",
    "..CYYC..",
    "...YY...",
    "..SYYS..",
    "...YY...",
    "..SYYS..",
    "...YY...",
  ], { C: "#f97316", Y: "#ffd86b", S: "#94a3b8" }),

  bird_v: defSprite([
    "...YY...",
    "..BBBB..",
    ".WWBBWW.",
    "WWBBBBWW",
    "W..BB..W",
    "...BB...",
    "..S..S..",
    "........",
  ], { Y: "#ffd86b", B: "#38bdf8", W: "#e0f2fe", S: "#0284c7" }),

  bird_h: defSprite([
    "...WW...",
    "..WW....",
    ".SBB....",
    "SBBBBBY.",
    "SBBBBBY.",
    ".SBB....",
    "..WW....",
    "...WW...",
  ], { Y: "#ffd86b", B: "#38bdf8", W: "#e0f2fe", S: "#0284c7" }),
};

export const CLI_SPRITE_LIBRARY = Object.freeze(RAW_SPRITES);

// Explicit mapping of all known CLI / playhouse / touch game IDs to CLI_GAME_TYPES.
const GAME_ID_TO_TYPE = Object.freeze({
  // 8 Pure CLI games (grid-canvas.mjs)
  "rogue-fov-dungeon": "roguelike",
  "snake-arena": "snake",
  "sokoban": "sokoban",
  "cart-runner": "platformer-runner",
  "defender-scroll": "space-shooter",
  "tempest-tunnel": "space-shooter",
  "sonar-hunt": "submarine-sonar",
  "lunar-lander": "lander",

  // Extra grid-canvas / classic arcade games
  "abyss-ledger": "roguelike",
  "chomper-maze": "maze-arcade",
  "tunnel-digger": "maze-arcade",
  "slipstream-sleds": "platformer-runner",

  // 26 Playhouse defaultBoard() CLI games
  "artillery-wind": "artillery-tank",
  "binairo": "minesweeper-logic",
  "tents-and-trees": "minesweeper-logic",
  "shikaku": "minesweeper-logic",
  "elevator-dispatch": "sim-sandbox",
  "wildfire-spread": "sim-sandbox",
  "epidemic-grid": "sim-sandbox",
  "fish-tank-sim": "sim-sandbox",
  "bridge-builder": "sim-sandbox",
  "window-tax": "minesweeper-logic",
  "lantern-logic": "minesweeper-logic",
  "minesweeper": "minesweeper-logic",
  "reef-rush": "sim-sandbox",
  "centipede-trail": "centipede",
  "berzerk-rooms": "maze-arcade",
  "cave-copter": "lander",
  "maze-race": "maze-arcade",
  "particle-playground": "sim-sandbox",
  "domino-topple": "sim-sandbox",
  "bomber-arena": "bomber",
  "marble-roll": "platformer-runner",
  "river-crossing": "platformer-runner",
  "tower-defense-grid": "tower-defense",
  "orbit-arcade": "space-shooter",
  "lemming-rescue": "platformer-runner",
  "pipe-puzzle": "sim-sandbox",

  // 29 Touch tile-grid games (touch/arcade.mjs + touch/puzzles.mjs)
  "horde-survival": "horde-brawler",
  "joust-flap": "platformer-runner",
  "gauntlet-crawl": "roguelike",
  "missile-command": "artillery-tank",
  "stunt-bike-trials": "platformer-runner",
  "arc-sling": "artillery-tank",
  "chain-blobs": "tetromino",
  "tetromino-well": "tetromino",
  "bloodline-ascent": "roguelike",
  "core-arena": "maze-arcade",
  "echo-spire": "platformer-runner",
  "ghost-armada": "space-shooter",
  "horde-vanguard": "horde-brawler",
  "pinball-table": "maze-arcade",
  "sand-factory": "sim-sandbox",
  "stix-slice": "maze-arcade",
  "twinstick-arena": "horde-brawler",
  "vaultbreak": "roguelike",
  "vector-tank": "artillery-tank",
  "ant-colony-sim": "sim-sandbox",
  "copper-current": "platformer-runner",
  "axiom-blocks": "sokoban",
  "orb-merge": "sim-sandbox",
  "wireworld-lab": "sim-sandbox",
  "falling-sand-lab": "sim-sandbox",
  "traffic-flow-sim": "sim-sandbox",
  "boids-flock": "sim-sandbox",
  "gravity-slalom": "lander",
  "tangram": "sim-sandbox",
});

// Token -> sprite name tables per game type.
const TYPE_TOKEN_MAP = Object.freeze({
  roguelike: Object.freeze({
    "@": "rogue_hero",
    "#": "stone_wall",
    ",": "fog_floor",
    ">": "stairs_down",
    "*": "amulet",
    "r": "rat",
    "g": "goblin",
    "a": "skeleton_archer",
    "m": "mimic",
    "W": "boss_warden",
    "B": "boss_warden",
    "E": "ogre",
    "X": "goblin",
    "G": "ghost",
    "$": "gold_pile",
    "!": "potion",
    "?": "scroll",
    "+": "upgrade_gear",
    "^": "spike_trap",
    "k": "key",
    "K": "key",
    "D": "door_locked",
    "%": "food_roast",
    "S": "shrine",
    "V": "rogue_valkyrie",
    "Z": "rogue_wizard",
    "C": "rogue_ninja_cloak",
    "I": "robot_sentry",
    "R": "relay_on",
  }),

  snake: Object.freeze({
    "@": "snake_head",
    "o": "snake_body",
    "R": "rival_snake_head",
    "r": "rival_snake_body",
    "*": "apple_pellet",
    "#": "hazard_wall",
    "+": "warn_tile",
  }),

  sokoban: Object.freeze({
    "#": "stone_wall",
    "@": "worker",
    "+": "worker_on_goal",
    "$": "crate",
    "*": "crate_on_goal",
    ".": "goal_pad",
    "O": "boulder",
    "F": "flag_red",
    "~": "ocean_wave",
    "K": "key",
    "k": "key",
    "D": "door_locked",
    "X": "skull_hazard",
  }),

  "space-shooter": Object.freeze({
    ">": "starfighter_right",
    "<": "starfighter_left",
    "A": "starfighter_up",
    "C": "claw_blaster",
    "=": "laser_h",
    "|": "laser_v",
    "-": "laser_h",
    "L": "alien_ufo",
    "M": "alien_mutant",
    "B": "alien_bomber",
    "F": "flipper",
    "T": "tanker",
    "S": "spiker",
    ":": "spiker_trail",
    "!": "rim_alert",
    "H": "humanoid",
    "*": "space_mine",
    "^": "mountain_peak",
    "o": "satellite",
    "#": "asteroid",
    "~": "nebula_cloud",
    "x": "wreckage",
    "D": "fleet_ship_ally",
    "V": "fleet_ship_ally",
    "d": "fleet_ship_enemy",
    "c": "fleet_ship_enemy",
    "f": "fleet_ship_enemy",
    "v": "fleet_ship_enemy",
  }),

  "maze-arcade": Object.freeze({
    "@": "cyber_hero",
    "#": "stone_wall",
    "X": "crash_blast",
    "x": "crash_blast",
    "O": "evil_otto",
    "R": "robot_sentry",
    "G": "ghost",
    "E": "door_exit",
    "D": "door_locked",
    "k": "key",
    "*": "amulet",
    "!": "enemy_shot",
    "+": "upgrade_gear",
    "Q": "qix_spinner",
    "o": "pinball_ball",
    "U": "target_bullseye",
    "1": "alien_bug",
    "2": "alien_bug",
    "3": "alien_bug",
    "s": "alien_bug",
    "^": "bolt_up",
    "v": "bolt_down",
    "<": "bolt_left",
    ">": "bolt_right",
  }),

  bomber: Object.freeze({
    "P": "bomber_hero",
    "@": "bomber_hero",
    "R": "bomber_rival",
    "X": "crash_blast",
    "*": "blast_cross",
    "o": "bomb_lit",
    "#": "stone_wall",
    "+": "soft_brick",
    "b": "pickup_bomb",
    "r": "pickup_flame",
  }),

  centipede: Object.freeze({
    "@": "bug_blaster",
    "X": "crash_blast",
    "Q": "centipede_queen",
    "O": "centipede_head",
    "o": "centipede_body",
    "S": "spider",
    "F": "flea",
    "Z": "scorpion",
    "|": "laser_v",
    "M": "mushroom_full",
    "m": "mushroom_mid",
    ",": "mushroom_low",
    "P": "poison_mush_full",
    "p": "poison_mush_mid",
    ";": "poison_mush_low",
  }),

  "tower-defense": Object.freeze({
    "+": "build_cursor",
    "^": "td_rock",
    "1": "turret_1",
    "2": "turret_2",
    "3": "turret_3",
    "e": "walker_enemy",
    ">": "spawn_gate",
    ":": "td_path",
    "#": "stone_wall",
  }),

  "platformer-runner": Object.freeze({
    "@": "cart_runner",
    "_": "cart_slide",
    "&": "cart_shield",
    "*": "coin",
    "+": "shield_pickup",
    "#": "stone_wall",
    "=": "track_rail",
    "X": "crash_blast",
    "P": "joust_rider",
    "E": "door_exit",
    "o": "joust_egg",
    "~": "ocean_wave",
    "^": "spike_trap",
    "S": "sawblade",
    "|": "laser_v",
    "B": "crate",
    "G": "ghost",
    "W": "ghost",
    "C": "car",
    "Y": "frog",
    "F": "checkered_flag",
    "O": "marble_orb",
    ">": "lemming_right",
    "<": "lemming_left",
    "v": "lemming_fall",
    "T": "lemming_block",
    "/": "lemming_build",
    "U": "lemming_dig",
    "H": "hatch",
    "!": "amulet",
  }),

  tetromino: Object.freeze({
    "@": "tetro_active",
    "#": "tetro_locked",
    "R": "blob_red",
    "G": "blob_green",
    "B": "blob_blue",
    "Y": "blob_yellow",
  }),

  "artillery-tank": Object.freeze({
    "P": "artillery_left",
    "C": "artillery_right",
    "#": "stone_wall",
    "+": "aim_reticle",
    "v": "warhead",
    "V": "warhead",
    "^": "interceptor",
    "*": "crash_blast",
    "A": "missile_silo",
    "a": "missile_silo",
    "x": "silo_ruin",
    "_": "city_rubble",
    "=": "steel_block",
    "@": "tank_player",
    "Y": "sling_post",
    "T": "target_bullseye",
    "W": "crate",
    "w": "crate",
    "S": "boulder",
    "s": "boulder",
  }),

  "submarine-sonar": Object.freeze({
    "~": "ocean_wave",
    "^": "seamount",
    "+": "sonar_reticle",
    "S": "submarine",
    "1": "submarine",
    "2": "submarine_p2",
    "D": "sonar_decoy",
    "*": "depth_charge",
    "!": "ping_direct",
    "H": "ping_hot",
    "W": "ping_warm",
    "C": "ping_cool",
    ".": "ping_cold",
    "?": "ping_flash",
  }),

  lander: Object.freeze({
    "@": "lunar_lander",
    "V": "lunar_lander",
    "!": "thruster_flame",
    "X": "crash_blast",
    "*": "crash_blast",
    "^": "moon_peak",
    "#": "moon_crust",
    "_": "pad_1x",
    "=": "pad_2x",
    ".": "star_dot",
    "H": "helicopter",
    "S": "spawn_gate",
    "O": "gravity_well",
    "o": "gravity_well",
  }),

  "minesweeper-logic": Object.freeze({
    "#": "hidden_tile",
    "F": "flag_red",
    "?": "question_mark",
    "*": "sea_mine",
    "@": "sea_mine_boom",
    "x": "wrong_flag",
    "T": "pine_tree",
    "A": "camp_tent",
    "!": "tent_alert",
    "-": "grass_tuft",
    "L": "lantern_lit",
    "+": "build_cursor",
  }),

  "horde-brawler": Object.freeze({
    "@": "brawler_mage",
    "#": "stone_wall",
    "+": "heart_pickup",
    "b": "bat",
    "z": "zombie",
    "s": "zombie",
    "r": "wolf",
    "c": "bull",
    "x": "skeleton_archer",
    "w": "wasp",
    "B": "ogre",
    "E": "ogre",
    "S": "ogre",
    "X": "ghost",
    "*": "gem_xp",
    "o": "gem_xp",
    "O": "gem_xp",
    "$": "gift_chest",
    "H": "hostage",
  }),

  "sim-sandbox": Object.freeze({
    ">": "fish_right",
    "<": "fish_left",
    "}": "fish_hungry",
    "*": "flame_fire",
    "T": "tree_dense",
    "\"": "brush_scrub",
    ",": "grass_tuft",
    "=": "firebreak",
    "o": "person_healthy",
    "a": "ant_worker",
    "A": "ant_carry",
    "N": "ant_nest",
    "E": "elevator_car",
    "C": "machine_hopper",
    "F": "machine_furnace",
    "D": "domino_tile",
    "S": "domino_tile",
    "@": "build_cursor",
    "+": "build_cursor",
    "#": "stone_wall",
    ":": "kelp_plant",
    "~": "ocean_wave",
    "|": "signal_ns",
    "-": "signal_ew",
    "^": "car_up",
    "v": "car_down",
    // Unicode pipes (dry & wet)
    "│": "pipe_v",
    "─": "pipe_h",
    "└": "pipe_ne",
    "┌": "pipe_se",
    "┐": "pipe_sw",
    "┘": "pipe_nw",
    "┼": "pipe_cross",
    "┃": "pipe_wet_v",
    "━": "pipe_wet_h",
    "┗": "pipe_wet_ne",
    "┏": "pipe_wet_se",
    "┓": "pipe_wet_sw",
    "┛": "pipe_wet_nw",
    "╋": "pipe_wet_cross",
  }),

  "generic-cli": Object.freeze({
    "@": "rogue_hero",
    "#": "stone_wall",
    "*": "amulet",
    "$": "gold_pile",
    "+": "upgrade_gear",
    "!": "potion",
    ">": "stairs_down",
    "<": "starfighter_left",
    "^": "spike_trap",
    "v": "warhead",
    "~": "ocean_wave",
    "?": "scroll",
    "O": "boulder",
    "X": "crash_blast",
    "k": "key",
    "D": "door_locked",
    "E": "door_exit",
    "H": "humanoid",
    "T": "pine_tree",
  }),
});

// Fine-grained per-game overrides when two games share a CLI_GAME_TYPE but assign
// distinct meanings to the same ASCII character.
const GAME_ID_OVERRIDES = Object.freeze({
  "gauntlet-crawl": Object.freeze({
    "W": "rogue_knight",
    "V": "rogue_valkyrie",
    "Z": "rogue_wizard",
    "E": "rogue_elf",
    "g": "ghost",
    "r": "goblin",
    "G": "spawner_pit",
    "D": "door_locked",
    "k": "key",
    "%": "food_roast",
    "!": "potion",
    ">": "checkered_flag",
  }),
  "vaultbreak": Object.freeze({
    "@": "rogue_ninja",
    "C": "rogue_ninja_cloak",
    "E": "door_exit",
    "V": "vault_core",
    "S": "security_eye",
    "s": "security_eye_off",
    "I": "robot_sentry",
    "R": "relay_on",
    "r": "relay_off",
    "g": "ghost",
    "X": "wrong_flag",
  }),
  "tempest-tunnel": Object.freeze({
    "C": "claw_blaster",
    "=": "rim_rail",
    "!": "rim_alert",
    "F": "flipper",
    "T": "tanker",
    "S": "spiker",
    "|": "laser_v",
    "*": "space_mine",
    ":": "spiker_trail",
  }),
  "ghost-armada": Object.freeze({
    "D": "fleet_ship_ally",
    "C": "fleet_ship_ally",
    "F": "fleet_ship_ally",
    "V": "fleet_ship_ally",
    "d": "fleet_ship_enemy",
    "c": "fleet_ship_enemy",
    "f": "fleet_ship_enemy",
    "v": "fleet_ship_enemy",
    "#": "asteroid",
    "~": "nebula_cloud",
    "x": "wreckage",
  }),
  "missile-command": Object.freeze({
    "C": "city_skyline",
    "A": "missile_silo",
    "a": "missile_silo",
    "x": "silo_ruin",
    "_": "city_rubble",
    "v": "warhead",
    "V": "warhead",
    "^": "interceptor",
    "+": "aim_reticle",
    "*": "blast_cross",
  }),
  "joust-flap": Object.freeze({
    "P": "joust_rider",
    "E": "joust_enemy",
    "o": "joust_egg",
    "~": "lava_wave",
    "^": "lava_wave",
    "X": "crash_blast",
    "=": "steel_block",
  }),
  "echo-spire": Object.freeze({
    "@": "climber",
    "E": "door_exit",
    "^": "spike_trap",
    "S": "sawblade",
    "|": "laser_v",
    "B": "crate",
    "*": "crystal_gem",
    "G": "ghost",
    "W": "ghost",
    "C": "ghost",
    "X": "wrong_flag",
  }),
  "stunt-bike-trials": Object.freeze({
    "@": "bike_rider",
    "P": "flag_red",
    "F": "checkered_flag",
    "X": "crash_blast",
    "o": "pinball_ball",
  }),
  "river-crossing": Object.freeze({
    "Y": "frog",
    "@": "frog",
    "=": "log_raft",
    "o": "turtle",
    "C": "car",
    "#": "tree_dense",
    "~": "ocean_wave",
    "!": "amulet",
  }),
  "lemming-rescue": Object.freeze({
    "@": "lemming_right",
    ">": "lemming_right",
    "<": "lemming_left",
    "v": "lemming_fall",
    "T": "lemming_block",
    "/": "lemming_build",
    "U": "lemming_dig",
    "H": "hatch",
    "E": "door_exit",
    "=": "steel_block",
    "~": "ocean_wave",
  }),
  "marble-roll": Object.freeze({
    "O": "marble_orb",
    "=": "steel_block",
    "C": "flag_red",
    "G": "checkered_flag",
  }),
  "copper-current": Object.freeze({
    "@": "cart_runner",
    "=": "track_rail",
    "F": "checkered_flag",
    "Y": "track_fork",
  }),
  "core-arena": Object.freeze({
    "@": "cyber_hero",
    "O": "shield_core",
    "R": "alien_bug",
    "*": "relay_on",
    "+": "relay_on",
  }),
  "pinball-table": Object.freeze({
    "O": "pinball_bumper",
    "o": "pinball_ball",
    "*": "coin",
    "^": "coin",
    "R": "spawn_gate",
    "U": "target_bullseye",
  }),
  "stix-slice": Object.freeze({
    "@": "cyber_hero",
    "Q": "qix_spinner",
    "*": "enemy_shot",
    "x": "crash_blast",
  }),
  "twinstick-arena": Object.freeze({
    "@": "brawler_mech",
    "c": "alien_bug",
    "s": "snake_head",
    "S": "ogre",
    "o": "enemy_shot",
    "H": "hostage",
    "+": "crate",
  }),
  "horde-vanguard": Object.freeze({
    "*": "magnet_pickup",
    "$": "gift_chest",
  }),
  "chain-blobs": Object.freeze({
    "#": "blob_gray",
  }),
  "window-tax": Object.freeze({
    "#": "shutter",
  }),
  "fish-tank-sim": Object.freeze({
    ">": "fish_right",
    "<": "fish_left",
    "}": "fish_hungry",
    "*": "coin",
  }),
  "epidemic-grid": Object.freeze({
    "*": "person_infected",
    "o": "person_healthy",
    ".": "person_recovered",
  }),
  "ant-colony-sim": Object.freeze({
    "*": "apple_pellet",
    "a": "ant_worker",
    "A": "ant_carry",
    "N": "ant_nest",
  }),
  "sand-factory": Object.freeze({
    "E": "machine_emitter",
    "C": "machine_hopper",
    "F": "machine_furnace",
    ">": "belt_right",
    "<": "belt_left",
    "@": "build_cursor",
  }),
  "traffic-flow-sim": Object.freeze({
    ">": "car_right",
    "<": "car_left",
    "^": "car_up",
    "v": "car_down",
    "|": "signal_ns",
    "-": "signal_ew",
  }),
  "bridge-builder": Object.freeze({
    "T": "truck",
    "@": "build_cursor",
    "!": "warn_tile",
    "x": "wrong_flag",
  }),
  "particle-playground": Object.freeze({
    "E": "machine_emitter",
    "@": "gravity_well",
    "U": "machine_hopper",
    "o": "pinball_ball",
    "=": "steel_block",
  }),
  "domino-topple": Object.freeze({
    "S": "domino_tile",
    "D": "domino_tile",
    "o": "pinball_ball",
    "F": "flag_red",
    "f": "wrong_flag",
    "*": "coin",
  }),
  "reef-rush": Object.freeze({
    "+": "sonar_reticle",
    "*": "fish_right",
    ":": "kelp_plant",
    "#": "seamount",
  }),
  "gravity-slalom": Object.freeze({
    "@": "space_probe",
    "S": "spawn_gate",
    "O": "gravity_well",
    "o": "gravity_well",
  }),
  "boids-flock": Object.freeze({
    "P": "joust_enemy",
    "O": "boulder",
    "G": "amulet",
    "+": "amulet",
    ">": "fish_right",
    "<": "fish_left",
    "^": "bolt_up",
    "v": "bolt_down",
    "|": "bird_v",
    "-": "bird_h",
  }),
  "orb-merge": Object.freeze({
    "v": null,
  }),
});

const GENRE_KEYWORDS = [
  [/rogue|dungeon|crawl|vault|stealth/i, "roguelike"],
  [/snake|worm|serpent/i, "snake"],
  [/sokoban|push|crate|block-push/i, "sokoban"],
  [/shooter|shmup|space|star|galax|defender|tempest|armada/i, "space-shooter"],
  [/maze|pac|chomper|berzerk|pinball|qix|stix/i, "maze-arcade"],
  [/bomb/i, "bomber"],
  [/centipede|millipede|bug/i, "centipede"],
  [/tower.?def|td\b/i, "tower-defense"],
  [/platform|runner|jump|lemming|joust|frog|river|climb|bike|cart/i, "platformer-runner"],
  [/tetro|tetris|puyo|blob|falling.?block/i, "tetromino"],
  [/artillery|tank|missile|cannon|sling/i, "artillery-tank"],
  [/sonar|sub|navy|battleship|ocean/i, "submarine-sonar"],
  [/lander|lunar|copter|heli|gravity|orbit/i, "lander"],
  [/mine|logic|binairo|shikaku|tent|lantern|window|puzzle/i, "minesweeper-logic"],
  [/horde|brawl|surviv|vanguard|twinstick|arena/i, "horde-brawler"],
  [/sim|sandbox|factory|colony|ant|fish|wildfire|epidemic|traffic|boid|pipe|elevator|bridge|domino/i, "sim-sandbox"],
];

function safeString(v) {
  if (typeof v === "string") return v;
  if (v == null || typeof v === "symbol") return "";
  try { return String(v); } catch { return ""; }
}

function flattenRows(rows) {
  if (!Array.isArray(rows) || !rows.length) return "";
  return rows.map(r => (Array.isArray(r) ? r.map(safeString).join("") : safeString(r))).join("\n");
}

/**
 * Resolve a CLI game's sprite pack type from its ID, optional ASCII rows, and optional catalog metadata.
 * Always returns one of CLI_GAME_TYPES or "generic-cli".
 */
export function resolveCliGameType(id, rows, meta) {
  const normId = typeof id === "string" ? id.trim().toLowerCase() : "";
  if (normId && Object.hasOwn(GAME_ID_TO_TYPE, normId)) {
    return GAME_ID_TO_TYPE[normId];
  }

  // Check ID slug heuristics for unknown/future games
  if (normId) {
    for (const [re, type] of GENRE_KEYWORDS) {
      if (re.test(normId)) return type;
    }
  }

  // Check catalog metadata genres if supplied
  if (meta && typeof meta === "object") {
    const genreTokens = [
      typeof meta.primaryGenre === "string" ? meta.primaryGenre : "",
      ...(Array.isArray(meta.genres) ? meta.genres.filter(g => typeof g === "string") : []),
      typeof meta.family === "string" ? meta.family : "",
    ].join(" ");
    if (genreTokens.trim()) {
      for (const [re, type] of GENRE_KEYWORDS) {
        if (re.test(genreTokens)) return type;
      }
    }
  }

  // ASCII board token heuristics
  const text = flattenRows(rows);
  if (text) {
    if (/[│─└┌┐┘┼┃━┗┏┓┛╋]/.test(text)) return "sim-sandbox";
    const tildeCount = (text.match(/~/g) || []).length;
    if (tildeCount >= 8 && /[+S^HWC!]/.test(text)) return "submarine-sonar";
    if (text.includes("$") && text.includes("#") && text.includes("@") && text.includes(".") && !/[rgamW]/.test(text)) {
      return "sokoban";
    }
    if (text.includes("@") && text.includes("#") && (text.includes(">") || /[rgamW]/.test(text))) {
      return "roguelike";
    }
    if (text.includes("@") && text.includes("o") && text.includes("*") && !text.includes("M")) {
      return "snake";
    }
    if (/[MmPp]/.test(text) && text.includes("O") && text.includes("o") && text.includes("@")) {
      return "centipede";
    }
    if (text.includes("=") && text.includes("@") && (text.includes("_") || text.includes("&") || text.includes("*"))) {
      return "platformer-runner";
    }
    if (/[<>]/.test(text) && text.includes("^") && /[LMB]/.test(text)) {
      return "space-shooter";
    }
    if (text.includes("C") && text.includes("=") && /[FTS]/.test(text)) {
      return "space-shooter";
    }
    if (text.includes("P") && text.includes("R") && text.includes("o") && text.includes("+")) {
      return "bomber";
    }
    if (text.includes("e") && text.includes(">") && /[123]/.test(text)) {
      return "tower-defense";
    }
    if (/[_]=|[_]{2,}/.test(text) && text.includes("^") && /[@V!]/.test(text)) {
      return "lander";
    }
    if (text.includes("F") && text.includes("#") && /[1-8]/.test(text)) {
      return "minesweeper-logic";
    }
  }

  return "generic-cli";
}

function parseHexRgb(hex) {
  if (typeof hex !== "string" || !/^#[0-9a-f]{6}$/i.test(hex)) return null;
  return [
    parseInt(hex.slice(1, 3), 16),
    parseInt(hex.slice(3, 5), 16),
    parseInt(hex.slice(5, 7), 16),
  ];
}

function formatHexRgb(r, g, b) {
  const clampByte = v => Math.max(0, Math.min(255, Math.round(v)));
  const hex = "#" + [clampByte(r), clampByte(g), clampByte(b)]
    .map(v => v.toString(16).padStart(2, "0"))
    .join("");
  // Guarantee forbidden fill #132245 can never be produced by blending.
  return isForbiddenFill(hex) ? "#142346" : hex;
}

function blendHex(baseHex, tintHex, strength = 0.25) {
  const a = parseHexRgb(baseHex);
  const b = parseHexRgb(tintHex);
  if (!a || !b) return baseHex;
  const t = Math.max(0, Math.min(1, Number.isFinite(strength) ? strength : 0.25));
  return formatHexRgb(
    a[0] + (b[0] - a[0]) * t,
    a[1] + (b[1] - a[1]) * t,
    a[2] + (b[2] - a[2]) * t,
  );
}

function applyThemeToPalette(palette, theme) {
  if (!theme || typeof theme !== "object") return palette;
  const accent = typeof theme.light === "string" && parseHexRgb(theme.light)
    ? theme.light
    : (typeof theme.rim === "string" && parseHexRgb(theme.rim) ? theme.rim : null);
  if (!accent) return palette;
  const out = {};
  for (const [k, v] of Object.entries(palette)) {
    out[k] = blendHex(v, accent, 0.14);
  }
  return out;
}

/**
 * Resolve a sprite descriptor `{ name, matrix, palette, bg? }` for `(gameType, token, options)`.
 * Returns `null` for blank space, preserved puzzle digits, or unmapped tokens.
 */
export function resolveCliSprite(gameType, token, options = {}) {
  if (typeof token !== "string" && typeof token !== "number") return null;
  const raw = String(token);
  if (!raw || raw === " " || raw === "·") return null;
  const key = raw.length === 1 ? raw : raw.trim();
  if (!key) return null;

  if (options?.preserveDigits && /^\d+$/.test(key)) {
    return null;
  }

  const normId = typeof options?.id === "string" ? options.id.trim().toLowerCase() : "";

  // Open floor dots stay clean unless a game gives '.' explicit sprite meaning.
  const dotHasSprite = gameType === "sokoban" || gameType === "submarine-sonar" ||
    gameType === "lander" || normId === "epidemic-grid";
  if (key === "." && !dotHasSprite) return null;

  let spriteName = null;

  if (normId && Object.hasOwn(GAME_ID_OVERRIDES, normId) && Object.hasOwn(GAME_ID_OVERRIDES[normId], key)) {
    spriteName = GAME_ID_OVERRIDES[normId][key];
    if (spriteName === null) return null;
  }

  if (!spriteName && typeof gameType === "string" && Object.hasOwn(TYPE_TOKEN_MAP, gameType)) {
    const table = TYPE_TOKEN_MAP[gameType];
    if (Object.hasOwn(table, key)) {
      spriteName = table[key];
    }
  }

  if (!spriteName && key !== "." && Object.hasOwn(TYPE_TOKEN_MAP["generic-cli"], key)) {
    spriteName = TYPE_TOKEN_MAP["generic-cli"][key];
  }

  if (!spriteName || !Object.hasOwn(CLI_SPRITE_LIBRARY, spriteName)) {
    return null;
  }

  const base = CLI_SPRITE_LIBRARY[spriteName];
  const theme = options?.theme;
  const palette = theme ? applyThemeToPalette(base.palette, theme) : base.palette;

  const result = {
    name: spriteName,
    matrix: base.matrix,
    palette,
  };

  if (theme && typeof theme.floor === "string" && !isForbiddenFill(theme.floor)) {
    result.bg = theme.floor;
  }
  return result;
}

/**
 * Draw a run-length-merged pixel-art sprite strictly within `[x, x + w] × [y, y + h]`.
 * Never reads `ctx.fillStyle` (write-only in test recorders) and falls back to
 * `ctx.beginPath(); ctx.roundRect(px, py, pw, ph, 0); ctx.fill()` when `ctx.fillRect` is absent.
 * Returns `true` if at least one pixel run was drawn, `false` otherwise.
 */
export function drawPixelSprite(ctx, sprite, x, y, w, h, options = {}) {
  if (!ctx || typeof ctx !== "object") return false;
  if (!sprite || !Array.isArray(sprite.matrix) || !sprite.matrix.length || !sprite.palette || typeof sprite.palette !== "object") {
    return false;
  }
  if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(w) || !Number.isFinite(h) || w <= 0 || h <= 0) {
    return false;
  }
  if (!Number.isFinite(x + w) || !Number.isFinite(y + h)) {
    return false;
  }

  const hasFillRect = typeof ctx.fillRect === "function";
  const hasRoundRect = typeof ctx.beginPath === "function" && typeof ctx.roundRect === "function" && typeof ctx.fill === "function";
  if (!hasFillRect && !hasRoundRect) return false;

  const matrix = sprite.matrix;
  const palette = sprite.palette;
  const rows = matrix.length;
  const cols = typeof matrix[0] === "string" ? matrix[0].length : 0;
  if (cols < 1) return false;

  const rawPad = Number.isFinite(options?.pad) ? Math.max(0, options.pad) : 0;
  const pad = Math.min(rawPad, w * 0.45, h * 0.45);
  const ix = x + pad;
  const iy = y + pad;
  const iw = w - pad * 2;
  const ih = h - pad * 2;
  if (!(iw > 0 && ih > 0)) return false;

  const tint = typeof options?.tint === "string" && parseHexRgb(options.tint) ? options.tint : null;
  const tintStrength = Number.isFinite(options?.tintStrength) ? options.tintStrength : 0.28;
  const colorCache = new Map();

  const resolveColor = ch => {
    if (ch === "." || ch === " ") return null;
    if (colorCache.has(ch)) return colorCache.get(ch);
    const base = Object.hasOwn(palette, ch) ? palette[ch] : null;
    if (typeof base !== "string" || !HEX_COLOR_RE.test(base)) {
      colorCache.set(ch, null);
      return null;
    }
    let resolved = tint ? blendHex(base, tint, tintStrength) : base;
    if (isForbiddenFill(resolved)) resolved = sanitizeForbiddenFill(resolved);
    colorCache.set(ch, resolved);
    return resolved;
  };

  let lastColor = null;
  let drawn = false;
  const maxX = x + w;
  const maxY = y + h;

  for (let r = 0; r < rows; r++) {
    const line = matrix[r];
    if (typeof line !== "string") continue;
    const py0 = iy + (r / rows) * ih;
    const py1 = iy + ((r + 1) / rows) * ih;
    const py = Math.max(y, Math.min(maxY, py0));
    const ph = Math.max(0, Math.min(maxY, py1) - py);
    if (!(ph > 0 && Number.isFinite(py) && Number.isFinite(ph))) continue;

    let c = 0;
    const rowCols = Math.min(cols, line.length);
    while (c < rowCols) {
      const color = resolveColor(line[c]);
      if (!color) {
        c++;
        continue;
      }
      const c0 = c;
      c++;
      while (c < rowCols && resolveColor(line[c]) === color) {
        c++;
      }
      const px0 = ix + (c0 / cols) * iw;
      const px1 = ix + (c / cols) * iw;
      const px = Math.max(x, Math.min(maxX, px0));
      const pw = Math.max(0, Math.min(maxX, px1) - px);
      if (!(pw > 0 && Number.isFinite(px) && Number.isFinite(pw))) continue;

      if (color !== lastColor) {
        ctx.fillStyle = color;
        lastColor = color;
      }
      if (hasFillRect) {
        ctx.fillRect(px, py, pw, ph);
      } else {
        ctx.beginPath();
        ctx.roundRect(px, py, pw, ph, 0);
        ctx.fill();
      }
      drawn = true;
    }
  }

  return drawn;
}

export const CLI_RENDER_TIERS = Object.freeze([
  "dos-canvas",
  "kitty",
  "unicode-tiles",
  "ascii",
]);

export const CLI_ASSET_FALLBACK_CHAIN = Object.freeze([
  "graph-asset",
  "cli-sprites",
  "unicode-tiles",
  "ascii",
]);

const VALID_GRAPH_ASSET_EXT_RE = /\.(png|svg|gif|webp|tileset\.json)(\?|#|$)/i;

/**
 * Negotiate the best rendering tier for a CLI game across web and terminal/SSH hosts.
 * Order: dos-canvas -> kitty -> unicode-tiles -> ascii (always preserved compat mode).
 */
export function resolveCliRenderTier(env = {}) {
  const requested = typeof env?.preferredTier === "string"
    ? env.preferredTier.trim().toLowerCase()
    : "";
  if (CLI_RENDER_TIERS.includes(requested)) {
    // Only honor higher tiers if the host explicitly supports or does not forbid them.
    if (requested === "ascii") return "ascii";
    if (requested === "unicode-tiles") return env?.asciiOnly ? "ascii" : "unicode-tiles";
    if (requested === "kitty") {
      if (env?.asciiOnly) return "ascii";
      if (env?.kitty === false) return env?.unicode === false ? "ascii" : "unicode-tiles";
      return "kitty";
    }
    if (requested === "dos-canvas") {
      if (env?.asciiOnly) return "ascii";
      if (env?.canvas === false) {
        if (env?.kitty === true) return "kitty";
        return env?.unicode === false ? "ascii" : "unicode-tiles";
      }
      return "dos-canvas";
    }
  }

  if (env?.asciiOnly) return "ascii";
  const hasWebCanvas = env?.canvas === true || (env?.canvas !== false && env?.platform === "web");
  if (hasWebCanvas && env?.terminal !== true && env?.ssh !== true) {
    return "dos-canvas";
  }

  const term = typeof env?.term === "string" ? env.term.toLowerCase() : "";
  const termProgram = typeof env?.termProgram === "string" ? env.termProgram.toLowerCase() : "";
  const isDumbTerm = term === "dumb" || term === "unknown";
  if (isDumbTerm) return "ascii";

  const hasKitty = env?.kitty === true
    || Boolean(env?.kittyWindowId)
    || term.includes("kitty")
    || termProgram === "kitty"
    || termProgram === "wezterm"
    || termProgram === "ghostty";
  if (hasKitty) return "kitty";

  const hasUnicode = env?.unicode !== false && (
    env?.unicode === true
    || env?.utf8 === true
    || /utf-?8/i.test(String(env?.lang ?? ""))
    || /256color|truecolor|xterm|screen|tmux|alacritty|iterm|rxvt/i.test(term)
    || Boolean(env?.ansi256)
  );
  if (hasUnicode) return "unicode-tiles";

  return "ascii";
}

function isUsableGraphAsset(url) {
  if (typeof url !== "string") return false;
  const trimmed = url.trim();
  if (!trimmed) return false;
  if (/^(https?:\/\/|\/|\.\/|data:image\/(png|svg\+xml|gif|webp))/i.test(trimmed)) {
    return /^data:image\//i.test(trimmed) || VALID_GRAPH_ASSET_EXT_RE.test(trimmed);
  }
  return false;
}

/**
 * Resolve the asset source along the canonical fallback chain:
 * custom graph PNG/SVG/GIF/tileset -> cli-sprites pixel bank -> unicode-tiles -> ascii.
 */
export function resolveCliAssetSource(options = {}) {
  const tier = resolveCliRenderTier(options.env ?? options);
  const gameType = options.gameType || resolveCliGameType(options.id || "", options.rows, options.meta);
  const graphAssetUrl = typeof options.graphAssetUrl === "string" ? options.graphAssetUrl.trim() : "";
  const hasGraphAsset = isUsableGraphAsset(graphAssetUrl);
  const hasSpriteBank = Boolean(options.hasSpriteBank !== false && CLI_GAME_TYPES.includes(gameType));
  const chain = CLI_ASSET_FALLBACK_CHAIN;

  if (tier === "ascii") {
    return { source: "ascii", tier, gameType, graphAssetUrl: null, fallbackChain: chain };
  }
  if (tier === "unicode-tiles") {
    return {
      source: "unicode-tiles",
      tier,
      gameType,
      graphAssetUrl: hasGraphAsset ? graphAssetUrl : null,
      fallbackChain: chain,
    };
  }
  if (hasGraphAsset) {
    return { source: "graph-asset", tier, gameType, graphAssetUrl, fallbackChain: chain };
  }
  if (hasSpriteBank) {
    return { source: "cli-sprites", tier, gameType, graphAssetUrl: null, fallbackChain: chain };
  }
  return { source: "unicode-tiles", tier, gameType, graphAssetUrl: null, fallbackChain: chain };
}

export const CLI_UNICODE_TILES = Object.freeze({
  "@": Object.freeze({ glyph: "☺", fg: 226, ascii: "@" }),
  "#": Object.freeze({ glyph: "▓", fg: 244, ascii: "#" }),
  ".": Object.freeze({ glyph: "·", fg: 240, ascii: "." }),
  " ": Object.freeze({ glyph: " ", fg: 0, ascii: " " }),
  "$": Object.freeze({ glyph: "♦", fg: 220, ascii: "$" }),
  "*": Object.freeze({ glyph: "★", fg: 214, ascii: "*" }),
  "~": Object.freeze({ glyph: "≈", fg: 39, ascii: "~" }),
  "^": Object.freeze({ glyph: "▲", fg: 203, ascii: "^" }),
  "X": Object.freeze({ glyph: "✕", fg: 196, ascii: "X" }),
  "O": Object.freeze({ glyph: "◉", fg: 171, ascii: "O" }),
  "o": Object.freeze({ glyph: "○", fg: 117, ascii: "o" }),
  "=": Object.freeze({ glyph: "═", fg: 178, ascii: "=" }),
  "|": Object.freeze({ glyph: "│", fg: 246, ascii: "|" }),
  "-": Object.freeze({ glyph: "─", fg: 246, ascii: "-" }),
  "+": Object.freeze({ glyph: "┼", fg: 250, ascii: "+" }),
  ">": Object.freeze({ glyph: "▸", fg: 84, ascii: ">" }),
  "<": Object.freeze({ glyph: "◂", fg: 84, ascii: "<" }),
  "!": Object.freeze({ glyph: "‼", fg: 208, ascii: "!" }),
});

/**
 * Resolve a Dwarf Fortress-style Unicode tile and ANSI 256 color for a cell token.
 */
export function resolveCliUnicodeTile(token, gameType = "roguelike") {
  const ch = typeof token === "string" && token.length ? token[0] : " ";
  const entry = CLI_UNICODE_TILES[ch];
  if (entry) return entry;
  // Color fallback based on game genre for unknown entity letters.
  const fg = gameType === "space-shooter" ? 51
    : gameType === "snake" ? 82
    : gameType === "sokoban" ? 214
    : 252;
  const ascii = /[\x20-\x7e]/.test(ch) ? ch : "?";
  return { glyph: ch, fg, ascii };
}

