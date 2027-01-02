import lib.RocJson
import lib.Screen
import lib.Key
import lib.RocText
import rng.Rng
import primitives.OptionalCap
import primitives.Cohort

# Ember Quest — top-down action-adventure inspired by classic 8-bit dungeon quests.
#
# Connected 8-room world:
#   Overworld (rooms 0..3): Village Shrine, Whispering Forest, Ruined Bridge, Ember Crag
#   Ember Keep Dungeon (rooms 4..7): Entry Hall, Guarded Vault, Armory Vault, Ember Sanctum
#
# Controls:
#   Move:      WASD / Arrow keys
#   Sword:     Space / J / Z / Enter  (slashes facing tile, knockback + hitstun, cuts bushes)
#   Shield:    F / X              (raises shield 4 ticks; blocks frontal pebbles & embers)
#   Boomerang: B / K              (5-tile arc; stuns enemies/boss & fetches pickups)
#   Bomb:      E / C              (3-tick fuse, 3x3 blast; breaks '%' walls & boss armor)
#   Pause:     P                  (stops time.tick subscription)
#   Help:      ? / H              (filled help overlay)
#   Restart:   R                  (preserves best_score; Enter/R after win starts Quest+1)
#   Words:     up/down/left/right, slash, shield, boom, bomb, pause, help,
#              restart, next/continue, tick/wait, reset -- any case, [bracketed] ok
#
# Sprite data uses the authentic 33-color Grove palette (`""` transparent + 32 hexes)
# and compact 8x8 ASCII pixel matrices (`byte - 48` matching id-sprites) without any
# dependency on the gitignored `id-sprites/Gallery.roc`.

Dir : I64 # 0=N, 1=E, 2=S, 3=W

Enemy : {
    id : I64,
    kind : I64, # 0=slime, 1=octo, 2=knight, 3=ghost, 4=warden(boss)
    x : I64,
    y : I64,
    hp : I64,
    max_hp : I64,
    dir : I64,
    cd : I64,
    stun : I64,
    tele : I64, # telegraph frames for Charging Knight / Boss burst
}

Proj : {
    x : I64,
    y : I64,
    dx : I64,
    dy : I64,
    life : I64,
    kind : I64, # 0=pebble, 1=ember
}

Pickup : {
    id : I64,
    kind : I64, # 0=rupee, 1=heart, 2=key, 3=bomb, 4=heart_container, 5=crest, 6=crown
    x : I64,
    y : I64,
    room : I64,
    value : I64,
}

Boom : {
    on : I64,
    x : I64,
    y : I64,
    dx : I64,
    dy : I64,
    ret : I64, # 0=outbound, 1=returning
    steps : I64,
}

Bomb : {
    on : I64,
    room : I64,
    x : I64,
    y : I64,
    fuse : I64,
}

Model : {
    phase : Str, # "playing", "paused", "won", "lost"
    quest : I64, # 1, 2, ... (New Game+ cycle)
    room : I64, # 0..7
    px : I64, # 0..19
    py : I64, # 0..10
    dir : I64, # 0=N, 1=E, 2=S, 3=W
    hp : I64,
    max_hp : I64,
    rupees : I64,
    keys : I64,
    bombs : I64,
    sword_dmg : I64,
    score : I64,
    best_score : I64,
    secrets : I64,
    ticks : I64,
    rng : U64,
    iframe : I64,
    shield_t : I64,
    slash_t : I64,
    slash_x : I64,
    slash_y : I64,
    blast_t : I64,
    blast_x : I64,
    blast_y : I64,
    switches : List(I64), # room IDs whose switch is pressed
    unlocked_doors : List(I64), # room IDs whose locked door is unlocked
    cracked_open : List(I64), # room IDs whose cracked secret wall is blasted
    collected : List(I64), # static pickup IDs already collected
    bushes_cut : List(I64), # packed room*256 + y*20 + x
    enemies : List(Enemy),
    projs : List(Proj),
    dyn_pickups : List(Pickup), # drops from enemies/bushes/boss
    boom : Boom,
    bomb : Bomb,
    boss_hp : I64,
    boss_max_hp : I64,
    boss_phase : I64,
    boss_defeated : I64,
    crown_on : I64,
    help_open : I64,
    banner : Str,
    banner_t : I64,
    audio_cues : List(Str),
    refused_caps : List(Str),
    difficulty : Str,
}

Game := {}.{
    State : Model

    palette : List(Str)
    palette = grove_palette

    sprites : List({ name : Str, w : I64, h : I64, data : Str })
    sprites = sprite_table

    sprite_manifest_json : Str
    sprite_manifest_json = build_sprite_manifest_json

    mml_tracks : { overworld : Str, dungeon : Str, boss : Str, victory : Str }
    mml_tracks = {
        overworld: mml_overworld,
        dungeon: mml_dungeon,
        boss: mml_boss,
        victory: mml_victory,
    }

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }
}

# --- constants ---------------------------------------------------------------

room_w : I64
room_w = 20

room_h : I64
room_h = 11

screen_w : U64
screen_w = 38

screen_h : U64
screen_h = 18

max_enemies : U64
max_enemies = 12

max_projs : U64
max_projs = 20

max_dyn_pickups : U64
max_dyn_pickups = 16

# --- authentic Grove palette (index 0 transparent + 32 hexes) ----------------

grove_palette : List(Str)
grove_palette = [
    "",
    "#15182f", "#303753", "#596482", "#9dacc2", "#fff9e4", "#48283b", "#905041", "#d8864e",
    "#ffd499", "#802e49", "#e44948", "#ff8837", "#ffc94c", "#fff191", "#114844", "#20805b",
    "#6ab844", "#c4ea75", "#103f60", "#107986", "#35d6bd", "#abffee", "#253677", "#3e68ce",
    "#5bbaf8", "#c2eaff", "#4b276d", "#9252b6", "#d497ff", "#ffd4e7", "#b83377", "#ff7ca6",
]

# 8x8 indexed sprites encoded as ASCII (byte - 48 => palette index 0..32)
# Index quick ref: 0='0', 1='1'(#15182f), 5='5'(#fff9e4), 7='7'(#905041), 8='8'(#d8864e),
# 9='9'(#ffd499), ;=';'(#e44948), <='<'(#ff8837), =='='(#ffc94c), >='>'(#fff191),
# @='@'(#20805b), A='A'(#6ab844), B='B'(#c4ea75), H='H'(#3e68ce), I='I'(#5bbaf8), J='J'(#c2eaff)
sprite_table : List({ name : Str, w : I64, h : I64, data : Str })
sprite_table = [
    { name: "hero", w: 8, h: 8, data: "00AAAA0000A==A00009191000=@@@@=00@AAAA@007@@@@700070070000700700" },
    { name: "hero_slash", w: 8, h: 8, data: "00AAAA>000A==A>0009191>00=@@@@500@AAAA5007@@@@700070070000700700" },
    { name: "slime", w: 8, h: 8, data: "00000000000BB00000AAAA000A1AA1A0AAAAAAAAA@@@@@@A0@@@@@@000000000" },
    { name: "octo", w: 8, h: 8, data: "00;;;;000;<<<<;0;;1;;1;;0;;;;;;00;0;;0;0;00;;00;0000000000000000" },
    { name: "knight", w: 8, h: 8, data: "0033330003444430031111300433334043;==;34033333300320023002200220" },
    { name: "ghost", w: 8, h: 8, data: "00JJJJ000JIIIIJ00I1II1I00IIIIII00IIHHII00IHHIHH0I0I00I0I00000000" },
    { name: "warden", w: 8, h: 8, data: "0=0>>0=00<====<00;;;;;;0<;1;;1;<;;<<<<;;0;;;;;;00<;00;<000000000" },
    { name: "crown", w: 8, h: 8, data: "00000000>00>>00>=0>==>0>========0=;;;;=00======00000000000000000" },
    { name: "heart", w: 8, h: 8, data: "000000000;;00;;0;;5;;;;;;<;;;;;;0;;;;;;000;;;;00000;;00000000000" },
    { name: "key", w: 8, h: 8, data: "0000000000====000=0000=000====00000==000000====0000==000000====0" },
    { name: "bomb", w: 8, h: 8, data: "0000>0000000<000002222000233222023222222222222220222222000222200" },
    { name: "boomerang", w: 8, h: 8, data: "00====000=8888=00=8008=000000==000000==00000===000000=0000000000" },
    { name: "rupee", w: 8, h: 8, data: "000AA00000ABBA000ABBAAA00AAAAAA00AA@@AA000A@@A00000@@00000000000" },
    { name: "chest", w: 8, h: 8, data: "00000000088888808======8888==88887777778877==7788777777808888880" },
]

build_sprite_manifest_json : Str
build_sprite_manifest_json = {
    names = join_strs(List.map(sprite_table, |s| "\"${s.name}\""))
    "{\"palette\":\"grove\",\"w\":8,\"h\":8,\"names\":[${names}]}"
}

# --- M2-compatible MML tracks (strictly t/v/o/l, a-g/r, #/-, durations, <512B) -

mml_overworld : Str
mml_overworld = "t136 v10 o4 l8 d4. d16d16 d4 f#a >d4. c#4< b4 a4 g4. gb a4 f#4 d4 r4 e4. eg f#4 d4 <a4> d4 f#4. a4"

mml_dungeon : Str
mml_dungeon = "t104 v9 o3 l8 d4 f4 a4 g#4 g4 f4 d4 r4 e4 g4 b-4 a4 f4 e4 d4 r4 c4 e4 g4 a4 f4 d4 c#4 r4"

mml_boss : Str
mml_boss = "t162 v12 o4 l16 a>c<a>e<a>c<a>f <a>e<a>d<a4 g>c<g>d<g>e<g>d <g>c<g>b<g4 faf>c<faf>d egb>e<e4"

mml_victory : Str
mml_victory = "t132 v12 o5 l8 c4 e4 g4 >c4 <b4 >c4 d4 r4 g4 f4 e4 d4 c2 r2"

# --- world map (8 connected rooms, 20x11 each) -------------------------------

room_name : I64 -> Str
room_name = |r|
    if r == 0 { "Village Shrine" }
    else if r == 1 { "Whispering Forest" }
    else if r == 2 { "Ruined Bridge" }
    else if r == 3 { "Ember Crag" }
    else if r == 4 { "Entry Hall" }
    else if r == 5 { "Guarded Vault" }
    else if r == 6 { "Armory Vault" }
    else { "Ember Sanctum" }

room_zone : I64 -> Str
room_zone = |r| if r < 4 { "overworld" } else { "dungeon" }

room_rows : I64 -> List(Str)
room_rows = |r|
    if r == 0 {
        [
            "WWWWWWWWW..WWWWWWWWW",
            "W..................W",
            "W..t...t....t...t..W",
            "W..................W",
            "W........S.........W",
            "W...................",
            "W..................W",
            "W..t............t..W",
            "W......tt..tt......W",
            "W..................W",
            "WWWWWWWWWWWWWWWWWWWW",
        ]
    } else if r == 1 {
        [
            "WWWWWWWWW..WWWWWWWWW",
            "W..t..........W....W",
            "W..t..tt......WW%WWW",
            "W..................W",
            "W.....t.....t......W",
            "...................W",
            "W..................W",
            "W..t.....tt.....t..W",
            "W..t............t..W",
            "W..................W",
            "WWWWWWWWWWWWWWWWWWWW",
        ]
    } else if r == 2 {
        [
            "WWWWWWWWWWWWWWWWWWWW",
            "W....W~~...........W",
            "W....G==...........W",
            "W....W~~...........W",
            "WWWWWW~~...........W",
            "W.....==............",
            "W.....~~...........W",
            "W.....~~...........W",
            "W.....~~...._......W",
            "W.....~~...........W",
            "WWWWWWWWW..WWWWWWWWW",
        ]
    } else if r == 3 {
        [
            "WWWWWWWWWDDWWWWWWWWW",
            "W..................W",
            "W...WW........WW...W",
            "W...W..........W...W",
            "W..................W",
            "...................W",
            "W..................W",
            "W...W..........W...W",
            "W...WW........WW...W",
            "W..................W",
            "WWWWWWWWW..WWWWWWWWW",
        ]
    } else if r == 4 {
        [
            "WWWWWWWWW..WWWWWWWWW",
            "W.......WLLW.......W",
            "W.._....W..W.......W",
            "W..................W",
            "W................WWW",
            "W.................G.",
            "W................WWW",
            "W...WW........WW...W",
            "W..................W",
            "W..................W",
            "WWWWWWWWWDDWWWWWWWWW",
        ]
    } else if r == 5 {
        [
            "WWWWWWWWWWWWWWWWWWWW",
            "W..~~~........~~~..W",
            "W..~~~........~~~..W",
            "W..................W",
            "W.......W..W.......W",
            "...................W",
            "W.......W..W.......W",
            "W..................W",
            "W..~~~........~~~..W",
            "W..~~~........~~~..W",
            "WWWWWWWWWWWWWWWWWWWW",
        ]
    } else if r == 6 {
        [
            "WWWWWWWWWWWWWWWWWWWW",
            "W...W..............W",
            "W...%..............W",
            "W...W..............W",
            "WWWWW............WWW",
            "W.................L.",
            "W................WWW",
            "W...WW........WW...W",
            "W..................W",
            "W..................W",
            "WWWWWWWWW..WWWWWWWWW",
        ]
    } else {
        [
            "WWWWWWWWWWWWWWWWWWWW",
            "W~~~............~~~W",
            "W~~~............~~~W",
            "W..................W",
            "W..................W",
            "...................W",
            "W..................W",
            "W..................W",
            "W~~~............~~~W",
            "W~~~............~~~W",
            "WWWWWWWWWWWWWWWWWWWW",
        ]
    }

room_exit_n : I64 -> I64
room_exit_n = |r|
    if r == 0 { 2 }
    else if r == 1 { 3 }
    else if r == 3 { 4 }
    else if r == 4 { 6 }
    else { -1 }

room_exit_s : I64 -> I64
room_exit_s = |r|
    if r == 2 { 0 }
    else if r == 3 { 1 }
    else if r == 4 { 3 }
    else if r == 6 { 4 }
    else { -1 }

room_exit_e : I64 -> I64
room_exit_e = |r|
    if r == 0 { 1 }
    else if r == 2 { 3 }
    else if r == 4 { 5 }
    else if r == 6 { 7 }
    else { -1 }

room_exit_w : I64 -> I64
room_exit_w = |r|
    if r == 1 { 0 }
    else if r == 3 { 2 }
    else if r == 5 { 4 }
    else if r == 7 { 6 }
    else { -1 }

# Static world pickups (IDs 1..14)
static_pickups : List(Pickup)
static_pickups = [
    { id: 1, kind: 0, x: 5, y: 5, room: 0, value: 10 }, # Village rupee
    { id: 2, kind: 1, x: 14, y: 5, room: 0, value: 2 }, # Village heart
    { id: 3, kind: 4, x: 16, y: 1, room: 1, value: 2 }, # Secret forest Heart Container!
    { id: 4, kind: 0, x: 12, y: 6, room: 1, value: 15 }, # Forest rupee
    { id: 5, kind: 3, x: 4, y: 8, room: 1, value: 2 }, # Forest bombs
    { id: 6, kind: 2, x: 2, y: 2, room: 2, value: 1 }, # Bridge Key #1 (behind gate)
    { id: 7, kind: 3, x: 14, y: 4, room: 3, value: 2 }, # Crag bombs
    { id: 8, kind: 2, x: 16, y: 5, room: 5, value: 1 }, # Vault Key #2
    { id: 9, kind: 1, x: 14, y: 3, room: 5, value: 2 }, # Vault heart
    { id: 10, kind: 3, x: 14, y: 7, room: 5, value: 3 }, # Vault bombs
    { id: 11, kind: 5, x: 10, y: 3, room: 6, value: 1 }, # Armory Ember Crest (+1 sword dmg)
    { id: 12, kind: 2, x: 10, y: 7, room: 6, value: 1 }, # Armory Key #3
    { id: 13, kind: 3, x: 2, y: 1, room: 6, value: 4 }, # Secret armory bombs!
    { id: 14, kind: 0, x: 2, y: 3, room: 6, value: 50 }, # Secret armory gold rupee!
]

spawn_room_enemies : I64, I64, I64 -> List(Enemy)
spawn_room_enemies = |r, quest, boss_defeated| {
    bonus = if quest > 1 { quest - 1 } else { 0 }
    if r == 1 {
        [
            { id: 10, kind: 0, x: 9, y: 3, hp: 2 + bonus, max_hp: 2 + bonus, dir: 2, cd: 2, stun: 0, tele: 0 },
            { id: 11, kind: 0, x: 12, y: 7, hp: 2 + bonus, max_hp: 2 + bonus, dir: 3, cd: 3, stun: 0, tele: 0 },
            { id: 12, kind: 1, x: 15, y: 5, hp: 2 + bonus, max_hp: 2 + bonus, dir: 3, cd: 4, stun: 0, tele: 0 },
        ]
    } else if r == 2 {
        [
            { id: 20, kind: 1, x: 15, y: 3, hp: 2 + bonus, max_hp: 2 + bonus, dir: 2, cd: 3, stun: 0, tele: 0 },
            { id: 21, kind: 3, x: 3, y: 7, hp: 3 + bonus, max_hp: 3 + bonus, dir: 1, cd: 2, stun: 0, tele: 0 },
        ]
    } else if r == 3 {
        [
            { id: 30, kind: 2, x: 10, y: 4, hp: 4 + bonus, max_hp: 4 + bonus, dir: 2, cd: 2, stun: 0, tele: 0 },
            { id: 31, kind: 0, x: 14, y: 6, hp: 2 + bonus, max_hp: 2 + bonus, dir: 3, cd: 2, stun: 0, tele: 0 },
        ]
    } else if r == 4 {
        [
            { id: 40, kind: 0, x: 13, y: 6, hp: 2 + bonus, max_hp: 2 + bonus, dir: 3, cd: 2, stun: 0, tele: 0 },
            { id: 41, kind: 3, x: 6, y: 4, hp: 3 + bonus, max_hp: 3 + bonus, dir: 1, cd: 3, stun: 0, tele: 0 },
        ]
    } else if r == 5 {
        [
            { id: 50, kind: 2, x: 12, y: 5, hp: 4 + bonus, max_hp: 4 + bonus, dir: 3, cd: 2, stun: 0, tele: 0 },
            { id: 51, kind: 1, x: 15, y: 3, hp: 2 + bonus, max_hp: 2 + bonus, dir: 2, cd: 3, stun: 0, tele: 0 },
        ]
    } else if r == 6 {
        [
            { id: 60, kind: 2, x: 14, y: 5, hp: 4 + bonus, max_hp: 4 + bonus, dir: 3, cd: 2, stun: 0, tele: 0 },
            { id: 61, kind: 3, x: 8, y: 3, hp: 3 + bonus, max_hp: 3 + bonus, dir: 1, cd: 3, stun: 0, tele: 0 },
        ]
    } else if r == 7 and boss_defeated == 0 {
        bmax = 12 + bonus * 4
        [
            { id: 70, kind: 4, x: 13, y: 5, hp: bmax, max_hp: bmax, dir: 3, cd: 2, stun: 0, tele: 0 },
        ]
    } else {
        []
    }
}

# --- lifecycle ---------------------------------------------------------------

init : U64 -> Model
init = |seed| fresh_quest(seed, 1, 0, 0, 6)

fresh_quest : U64, I64, I64, I64, I64 -> Model
fresh_quest = |seed, quest, score, best, max_hp| {
    bmax = 12 + (quest - 1) * 4
    {
        phase: "playing",
        quest: quest,
        room: 0,
        px: 9,
        py: 6,
        dir: 0,
        hp: max_hp,
        max_hp: max_hp,
        rupees: 0,
        keys: 0,
        bombs: 4,
        sword_dmg: if quest > 1 { 2 } else { 1 },
        score: score,
        best_score: best,
        secrets: 0,
        ticks: 0,
        rng: Rng.initialize(seed),
        iframe: 0,
        shield_t: 0,
        slash_t: 0,
        slash_x: 0,
        slash_y: 0,
        blast_t: 0,
        blast_x: 0,
        blast_y: 0,
        switches: [],
        unlocked_doors: [],
        cracked_open: [],
        collected: [],
        bushes_cut: [],
        enemies: spawn_room_enemies(0, quest, 0),
        projs: [],
        dyn_pickups: [],
        boom: { on: 0, x: 0, y: 0, dx: 0, dy: 0, ret: 0, steps: 0 },
        bomb: { on: 0, room: -1, x: 0, y: 0, fuse: 0 },
        boss_hp: bmax,
        boss_max_hp: bmax,
        boss_phase: 1,
        boss_defeated: 0,
        crown_on: 0,
        help_open: 0,
        banner: if quest > 1 { "Quest ${i64_str(quest)} begins!" } else { "Find the Crown of Embers!" },
        banner_t: 6,
        audio_cues: [],
        refused_caps: [],
        difficulty: "normal",
    }
}

# --- tile queries ------------------------------------------------------------

pack_bush : I64, I64, I64 -> I64
pack_bush = |r, x, y| r * 256 + y * room_w + x

list_has : List(I64), I64 -> Bool
list_has = |xs, target| List.any(xs, |v| v == target)

add_unique : List(I64), I64 -> List(I64)
add_unique = |xs, v| if list_has(xs, v) { xs } else { List.append(xs, v) }

raw_tile_at : I64, I64, I64 -> U8
raw_tile_at = |r, x, y| {
    if x < 0 or x >= room_w or y < 0 or y >= room_h {
        87 # 'W'
    } else {
        match List.get(room_rows(r), i64_to_u64(y)) {
            Ok(row) => match List.get(Str.to_utf8(row), i64_to_u64(x)) {
                Ok(b) => b
                Err(_) => 87
            }
            Err(_) => 87
        }
    }
}

tile_at : Model, I64, I64 -> U8
tile_at = |m, x, y| {
    b = raw_tile_at(m.room, x, y)
    if b == 71 and list_has(m.switches, m.room) {
        46 # 'G' opened -> '.'
    } else if b == 76 and list_has(m.unlocked_doors, m.room) {
        46 # 'L' unlocked -> '.'
    } else if b == 37 and list_has(m.cracked_open, m.room) {
        46 # '%' blasted -> '.'
    } else if b == 116 and list_has(m.bushes_cut, pack_bush(m.room, x, y)) {
        46 # 't' cut -> '.'
    } else {
        b
    }
}

is_solid_for_player : U8 -> Bool
is_solid_for_player = |t| t == 87 or t == 126 or t == 116 or t == 37 or t == 71 or t == 76

is_solid_for_ground_enemy : U8 -> Bool
is_solid_for_ground_enemy = |t| is_solid_for_player(t) or t == 68

is_solid_for_ghost : U8 -> Bool
is_solid_for_ghost = |t| t == 87 or t == 37 or t == 71 or t == 76

is_solid_for_proj : U8 -> Bool
is_solid_for_proj = |t| t == 87 or t == 37 or t == 71 or t == 76

dir_dx : I64 -> I64
dir_dx = |d| if d == 1 { 1 } else if d == 3 { -1 } else { 0 }

dir_dy : I64 -> I64
dir_dy = |d| if d == 0 { -1 } else if d == 2 { 1 } else { 0 }

add_cue : Model, Str -> Model
add_cue = |m, cue|
    if List.any(m.audio_cues, |c| c == cue) { m }
    else { { ..m, audio_cues: List.append(m.audio_cues, cue) } }

set_banner : Model, Str, I64 -> Model
set_banner = |m, text, ticks| { ..m, banner: text, banner_t: ticks }

update_best : Model -> Model
update_best = |m| if m.score > m.best_score { { ..m, best_score: m.score } } else { m }

clamp_i64 : I64, I64, I64 -> I64
clamp_i64 = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

abs_i64 : I64 -> I64
abs_i64 = |v| if v < 0 { 0 - v } else { v }

i64_to_u64 : I64 -> U64
i64_to_u64 = |v| if v <= 0 { 0 } else { v.to_u64_wrap() }

i64_str : I64 -> Str
i64_str = |v| v.to_str()

# --- update dispatch ---------------------------------------------------------

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, pid, raw| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, raw)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, banner: cap_res.notice }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _from, raw| {
    # Clear per-tick audio cues at start of every new event
    m0 = { ..model, audio_cues: [] }
    cmd = canonical_cmd(raw)
    if Str.contains(raw, "\"time.tick\"") or cmd == "tick" {
        if m0.phase == "playing" and m0.help_open == 0 {
            step_tick(m0)
        } else {
            m0
        }
    } else if cmd == "reset" {
        # Hard reset always starts Quest 1; "restart"/R after a win is Quest+1.
        fresh_quest(Rng.step(m0.rng), 1, 0, m0.best_score, 6)
    } else if cmd != "" {
        List.fold(Key.parse(cmd), m0, apply_key)
    } else {
        keys = Key.parse(raw)
        if List.is_empty(keys) {
            m0
        } else {
            List.fold(keys, m0, apply_key)
        }
    }
}

# Word commands (text box / Quake terminal / button deck) canonicalised to the
# same single keys the keyboard sends, BEFORE Key.parse -- otherwise "slash"
# would be read letter-by-letter (s=down, a=left, h=help...) and "HELP" would
# open help, drop a bomb, and pause. Case-insensitive; "[Slash]" deck labels
# and surrounding whitespace are accepted. Returns "" for non-word input
# (single keys, arrows, escape sequences), which falls through to Key.parse.
canonical_cmd : Str -> Str
canonical_cmd = |raw| {
    t = RocText.lowercase(RocText.trim(raw))
    w = RocText.drop_suffix(RocText.drop_prefix(t, "["), "]")
    if w == "up" or w == "north" { "w" }
    else if w == "down" or w == "south" { "s" }
    else if w == "left" or w == "west" { "a" }
    else if w == "right" or w == "east" { "d" }
    else if w == "slash" or w == "attack" or w == "sword" { " " }
    else if w == "shield" or w == "block" { "f" }
    else if w == "boomerang" or w == "boom" { "b" }
    else if w == "bomb" { "e" }
    else if w == "pause" { "p" }
    else if w == "help" { "h" }
    else if w == "restart" { "r" }
    else if w == "enter" or w == "next" or w == "continue" { "\r" }
    else if w == "tick" or w == "wait" { "tick" }
    else if w == "reset" { "reset" }
    else { "" }
}

apply_key : Model, Key -> Model
apply_key = |m, key|
    match key {
        Char("p") | Char("P") =>
            if m.phase == "playing" { { ..m, phase: "paused", help_open: 0 } }
            else if m.phase == "paused" { { ..m, phase: "playing", help_open: 0 } }
            else { m }

        Char("?") | Char("h") | Char("H") =>
            if m.help_open == 1 { { ..m, help_open: 0 } }
            else { { ..m, help_open: 1 } }

        Char("r") | Char("R") =>
            if m.help_open == 1 {
                m
            } else if m.phase == "won" {
                fresh_quest(Rng.step(m.rng), m.quest + 1, m.score, m.best_score, m.max_hp)
            } else {
                fresh_quest(Rng.step(m.rng), 1, 0, m.best_score, 6)
            }

        Escape =>
            if m.help_open == 1 { { ..m, help_open: 0 } }
            else if m.phase == "paused" { { ..m, phase: "playing" } }
            else { m }

        Enter =>
            if m.help_open == 1 {
                m
            } else if m.phase == "won" {
                fresh_quest(Rng.step(m.rng), m.quest + 1, m.score, m.best_score, m.max_hp)
            } else if m.phase == "lost" {
                fresh_quest(Rng.step(m.rng), 1, 0, m.best_score, 6)
            } else if m.phase == "playing" {
                do_slash(m)
            } else {
                m
            }

        _ =>
            if m.phase != "playing" or m.help_open == 1 {
                m
            } else {
                match key {
                    Up | Char("w") | Char("W") => move_player(m, 0)
                    Right | Char("d") | Char("D") => move_player(m, 1)
                    Down | Char("s") | Char("S") => move_player(m, 2)
                    Left | Char("a") | Char("A") => move_player(m, 3)
                    Char(" ") | Char("j") | Char("J") | Char("z") | Char("Z") => do_slash(m)
                    Char("f") | Char("F") | Char("x") | Char("X") => do_shield(m)
                    Char("b") | Char("B") | Char("k") | Char("K") => do_boomerang(m)
                    Char("e") | Char("E") | Char("c") | Char("C") => do_bomb(m)
                    Char("t") | Char("T") | Char(".") => step_tick(m)
                    _ => m
                }
            }
    }

# --- player movement & room transitions -------------------------------------

move_player : Model, I64 -> Model
move_player = |m, d| {
    nx = m.px + dir_dx(d)
    ny = m.py + dir_dy(d)
    m1 = { ..m, dir: d }

    # Check room transitions on edges
    if ny <= 0 and tile_at(m1, nx, 0) != 87 and tile_at(m1, nx, 0) != 37 and room_exit_n(m1.room) >= 0 {
        transition_room(m1, room_exit_n(m1.room), clamp_i64(nx, 1, room_w - 2), room_h - 2)
    } else if ny >= room_h - 1 and tile_at(m1, nx, room_h - 1) != 87 and tile_at(m1, nx, room_h - 1) != 37 and room_exit_s(m1.room) >= 0 {
        transition_room(m1, room_exit_s(m1.room), clamp_i64(nx, 1, room_w - 2), 1)
    } else if nx >= room_w - 1 and tile_at(m1, room_w - 1, ny) != 87 and tile_at(m1, room_w - 1, ny) != 37 and room_exit_e(m1.room) >= 0 {
        transition_room(m1, room_exit_e(m1.room), 1, clamp_i64(ny, 1, room_h - 2))
    } else if nx <= 0 and tile_at(m1, 0, ny) != 87 and tile_at(m1, 0, ny) != 37 and room_exit_w(m1.room) >= 0 {
        transition_room(m1, room_exit_w(m1.room), room_w - 2, clamp_i64(ny, 1, room_h - 2))
    } else {
        t = tile_at(m1, nx, ny)
        # Locked door unlock with key
        if t == 76 {
            if m1.keys > 0 {
                m2 = {
                    ..m1,
                    keys: m1.keys - 1,
                    unlocked_doors: add_unique(m1.unlocked_doors, m1.room),
                    px: nx,
                    py: ny,
                }
                add_cue(set_banner(m2, "Door unlocked!", 5), "door")
            } else {
                set_banner(m1, "Need a key!", 4)
            }
        } else if t == 71 {
            set_banner(m1, "Barred! Find switch _", 4)
        } else if is_solid_for_player(t) {
            if t == 37 { set_banner(m1, "Cracked wall: bomb it!", 4) }
            else if t == 116 { set_banner(m1, "Bush: slash it!", 4) }
            else if t == 126 { set_banner(m1, "Water/lava blocks you!", 4) }
            else { m1 }
        } else {
            m2 = { ..m1, px: nx, py: ny }
            m3 = check_floor_effects(m2, t)
            collect_pickups(m3)
        }
    }
}

transition_room : Model, I64, I64, I64 -> Model
transition_room = |m, next_room, nx, ny| {
    is_boss_room = next_room == 7 and m.boss_defeated == 0
    # Crown respawn on Sanctum entry is in dyn_pickups below: clearing it
    # used to delete the Crown while boss_defeated stayed 1 (win softlock).
    base = {
        ..m,
        room: next_room,
        px: nx,
        py: ny,
        projs: [],
        dyn_pickups: if next_room == 7 and m.crown_on == 1 {
            [{ id: 9999, kind: 6, x: 11, y: 5, room: 7, value: 1 }]
        } else { [] },
        slash_t: 0,
        blast_t: 0,
        boom: { on: 0, x: 0, y: 0, dx: 0, dy: 0, ret: 0, steps: 0 },
        enemies: spawn_room_enemies(next_room, m.quest, m.boss_defeated),
        banner: if is_boss_room { "EMBER WARDEN!" }
            else if next_room == 7 and m.crown_on == 1 { "Claim the Crown!" }
            else { room_name(next_room) },
        banner_t: 5,
    }
    m1 = if next_room == 4 and m.room == 3 { add_cue(base, "door") }
        else if is_boss_room { add_cue(base, "boss_roar") }
        else { base }
    collect_pickups(m1)
}

check_floor_effects : Model, U8 -> Model
check_floor_effects = |m, t|
    if t == 95 { # '_' pressure switch
        if list_has(m.switches, m.room) { m }
        else {
            m1 = {
                ..m,
                switches: add_unique(m.switches, m.room),
                secrets: m.secrets + 1,
                score: m.score + 50,
            }
            add_cue(update_best(set_banner(m1, "Gate opened!", 6)), "secret")
        }
    } else if t == 83 { # 'S' healing shrine
        if m.hp < m.max_hp {
            add_cue(set_banner({ ..m, hp: m.max_hp }, "Shrine heals you!", 5), "pickup")
        } else {
            m
        }
    } else {
        m
    }

collect_pickups : Model -> Model
collect_pickups = |m| {
    # Static pickups in this room
    m1 = List.fold(static_pickups, m, |acc, p| {
        if p.room == acc.room and p.x == acc.px and p.y == acc.py and Bool.not(list_has(acc.collected, p.id)) {
            apply_pickup({ ..acc, collected: List.append(acc.collected, p.id) }, p)
        } else {
            acc
        }
    })
    # Dynamic pickups
    kept = List.fold(m1.dyn_pickups, { model: m1, rem: [] }, |acc, p| {
        if p.room == acc.model.room and p.x == acc.model.px and p.y == acc.model.py {
            { model: apply_pickup(acc.model, p), rem: acc.rem }
        } else {
            { model: acc.model, rem: List.append(acc.rem, p) }
        }
    })
    { ..kept.model, dyn_pickups: kept.rem }
}

apply_pickup : Model, Pickup -> Model
apply_pickup = |m, p|
    if p.kind == 0 { # rupee
        update_best(add_cue({ ..m, rupees: m.rupees + p.value, score: m.score + p.value * 2 }, "pickup"))
    } else if p.kind == 1 { # heart
        nhp = clamp_i64(m.hp + p.value, 0, m.max_hp)
        add_cue({ ..m, hp: nhp }, "pickup")
    } else if p.kind == 2 { # key
        update_best(add_cue(set_banner({ ..m, keys: clamp_i64(m.keys + p.value, 0, 9), score: m.score + 40 }, "Found a Key!", 5), "key"))
    } else if p.kind == 3 { # bomb pack
        update_best(add_cue(set_banner({ ..m, bombs: clamp_i64(m.bombs + p.value, 0, 20), score: m.score + 20 }, "+${i64_str(p.value)} Bombs!", 4), "pickup"))
    } else if p.kind == 4 { # heart container
        nmax = clamp_i64(m.max_hp + p.value, 4, 12)
        update_best(add_cue(set_banner({ ..m, max_hp: nmax, hp: nmax, secrets: m.secrets + 1, score: m.score + 100 }, "HEART CONTAINER!", 6), "secret"))
    } else if p.kind == 5 { # Ember Crest (+1 sword dmg)
        update_best(add_cue(set_banner({ ..m, sword_dmg: m.sword_dmg + 1, secrets: m.secrets + 1, score: m.score + 150 }, "EMBER CREST! DMG+1", 6), "secret"))
    } else { # Crown of Embers (VICTORY!)
        bonus = 500 + m.rupees * 10 + m.secrets * 150 + m.hp * 25
        m_win = {
            ..m,
            crown_on: 0,
            phase: "won",
            score: m.score + bonus,
            banner: "CROWN CLAIMED! Enter=NG+",
            banner_t: 99,
        }
        add_cue(update_best(m_win), "victory")
    }

# --- combat actions: sword, shield, boomerang, bomb -------------------------

do_slash : Model -> Model
do_slash = |m| {
    sx = m.px + dir_dx(m.dir)
    sy = m.py + dir_dy(m.dir)
    m1 = add_cue({ ..m, slash_t: 2, slash_x: sx, slash_y: sy }, "slash")
    # Cut bush if present
    m2 = if tile_at(m1, sx, sy) == 116 {
        cut_bush(m1, sx, sy)
    } else {
        m1
    }
    # Strike enemies at (sx, sy)
    hit_enemies_at(m2, sx, sy, m2.sword_dmg, m2.dir, Bool.False)
}

cut_bush : Model, I64, I64 -> Model
cut_bush = |m, x, y| {
    code = pack_bush(m.room, x, y)
    r1 = Rng.step(m.rng)
    drop_roll = r1 % 4
    m1 = { ..m, rng: r1, bushes_cut: add_unique(m.bushes_cut, code), score: m.score + 5 }
    if drop_roll == 0 {
        spawn_drop(m1, 0, x, y, 5)
    } else if drop_roll == 1 {
        spawn_drop(m1, 1, x, y, 2)
    } else {
        m1
    }
}

spawn_drop : Model, I64, I64, I64, I64 -> Model
spawn_drop = |m, kind, x, y, value|
    if List.len(m.dyn_pickups) >= max_dyn_pickups { m }
    else {
        p = { id: 1000 + m.ticks * 7 + x * 3 + y, kind: kind, x: x, y: y, room: m.room, value: value }
        { ..m, dyn_pickups: List.append(m.dyn_pickups, p) }
    }

hit_enemies_at : Model, I64, I64, I64, I64, Bool -> Model
hit_enemies_at = |m, tx, ty, base_dmg, push_dir, from_bomb|
    (hit_enemies_at_ex(m, tx, ty, base_dmg, push_dir, from_bomb, [])).model

hit_enemies_at_ex : Model, I64, I64, I64, I64, Bool, List(I64) -> { model : Model, hit_ids : List(I64) }
hit_enemies_at_ex = |m, tx, ty, base_dmg, push_dir, from_bomb, skip_ids| {
    res = List.fold(m.enemies, { model: m, list: [], hit_any: Bool.False, hit_ids: skip_ids }, |acc, e| {
        if e.x == tx and e.y == ty and Bool.not(list_has(acc.hit_ids, e.id)) {
            dmg = compute_damage(e, base_dmg, push_dir, from_bomb)
            nhp = e.hp - dmg
            m_hit = acc.model
            next_ids = List.append(acc.hit_ids, e.id)
            if nhp <= 0 {
                # Enemy defeated!
                pts = enemy_points(e.kind)
                m_sc = update_best({ ..m_hit, score: m_hit.score + pts })
                m_fin = if e.kind == 4 {
                    # Boss defeated -> spawn Crown of Embers!
                    crown = { id: 9999, kind: 6, x: 11, y: 5, room: 7, value: 1 }
                    m_b = {
                        ..m_sc,
                        boss_hp: 0,
                        boss_defeated: 1,
                        crown_on: 1,
                        projs: [],
                        dyn_pickups: List.append(m_sc.dyn_pickups, crown),
                    }
                    add_cue(set_banner(m_b, "CROWN OF EMBERS APPEARS!", 10), "secret")
                } else {
                    r1 = Rng.step(m_sc.rng)
                    m_d = { ..m_sc, rng: r1 }
                    if r1 % 3 == 0 { spawn_drop(m_d, 0, e.x, e.y, 10) }
                    else if r1 % 3 == 1 { spawn_drop(m_d, 1, e.x, e.y, 2) }
                    else { m_d }
                }
                { model: m_fin, list: acc.list, hit_any: Bool.True, hit_ids: next_ids }
            } else {
                # Knockback 1 tile if walkable
                kx = e.x + dir_dx(push_dir)
                ky = e.y + dir_dy(push_dir)
                kt = tile_at(m_hit, kx, ky)
                can_kb = if e.kind == 3 or e.kind == 4 { Bool.not(is_solid_for_ghost(kt)) } else { Bool.not(is_solid_for_ground_enemy(kt)) }
                ex2 = if can_kb { kx } else { e.x }
                ey2 = if can_kb { ky } else { e.y }
                nstun = if from_bomb and e.kind == 4 { 5 } else if e.stun > 0 { e.stun } else { 1 }
                e2 = { ..e, hp: nhp, x: ex2, y: ey2, stun: nstun }
                m_boss = if e.kind == 4 {
                    maybe_enrage_boss({ ..m_hit, boss_hp: nhp }, e2)
                } else {
                    m_hit
                }
                { model: m_boss, list: List.append(acc.list, e2), hit_any: Bool.True, hit_ids: next_ids }
            }
        } else {
            { model: acc.model, list: List.append(acc.list, e), hit_any: acc.hit_any, hit_ids: acc.hit_ids }
        }
    })
    m_out = { ..res.model, enemies: res.list }
    { model: if res.hit_any { add_cue(m_out, "hit") } else { m_out }, hit_ids: res.hit_ids }
}

compute_damage : Enemy, I64, I64, Bool -> I64
compute_damage = |e, base_dmg, push_dir, from_bomb|
    if from_bomb {
        if e.kind == 4 { 4 } else { base_dmg }
    } else if e.kind == 4 {
        # Ember Warden armored normally; vulnerable while stunned!
        if e.stun > 0 { base_dmg + 2 } else { 1 }
    } else if e.kind == 2 and e.stun == 0 {
        # Charging Knight resists frontal sword strikes
        opp = (e.dir + 2) % 4
        if push_dir == opp { 1 } else { base_dmg }
    } else {
        base_dmg
    }

maybe_enrage_boss : Model, Enemy -> Model
maybe_enrage_boss = |m, boss|
    if m.boss_phase == 1 and boss.hp * 2 <= boss.max_hp {
        add_cue(set_banner({ ..m, boss_phase: 2 }, "WARDEN ENRAGED!", 6), "boss_roar")
    } else {
        m
    }

enemy_points : I64 -> I64
enemy_points = |kind|
    if kind == 0 { 25 }
    else if kind == 1 { 40 }
    else if kind == 2 { 75 }
    else if kind == 3 { 60 }
    else { 500 }

do_shield : Model -> Model
do_shield = |m|
    add_cue({ ..m, shield_t: 4 }, "block")

do_boomerang : Model -> Model
do_boomerang = |m|
    if m.boom.on == 1 { set_banner(m, "Boomerang still out!", 3) }
    else {
        {
            ..m,
            boom: {
                on: 1,
                x: m.px,
                y: m.py,
                dx: dir_dx(m.dir),
                dy: dir_dy(m.dir),
                ret: 0,
                steps: 0,
            },
        }
    }

do_bomb : Model -> Model
do_bomb = |m|
    if m.bomb.on == 1 or m.bombs <= 0 {
        if m.bombs <= 0 { set_banner(m, "No bombs left!", 3) }
        else { set_banner(m, "Bomb already lit!", 3) }
    } else {
        bx = clamp_i64(m.px + dir_dx(m.dir), 1, room_w - 2)
        by = clamp_i64(m.py + dir_dy(m.dir), 1, room_h - 2)
        if is_solid_for_player(tile_at(m, bx, by)) and tile_at(m, bx, by) != 37 and tile_at(m, bx, by) != 116 {
            set_banner({ ..m, bombs: m.bombs - 1, bomb: { on: 1, room: m.room, x: m.px, y: m.py, fuse: 3 } }, "DANGER: bomb lit - run!", 3)
        } else {
            set_banner({ ..m, bombs: m.bombs - 1, bomb: { on: 1, room: m.room, x: bx, y: by, fuse: 3 } }, "DANGER: bomb lit - run!", 3)
        }
    }

# --- real-time tick simulation ----------------------------------------------

step_tick : Model -> Model
step_tick = |m| {
    m1 = {
        ..m,
        ticks: m.ticks + 1,
        iframe: if m.iframe > 0 { m.iframe - 1 } else { 0 },
        shield_t: if m.shield_t > 0 { m.shield_t - 1 } else { 0 },
        slash_t: if m.slash_t > 0 { m.slash_t - 1 } else { 0 },
        blast_t: if m.blast_t > 0 { m.blast_t - 1 } else { 0 },
        banner_t: if m.banner_t > 0 { m.banner_t - 1 } else { 0 },
    }
    m2 = step_boomerang(m1)
    m3 = step_bomb(m2)
    m4 = step_enemies(m3)
    m5 = step_projectiles(m4)
    if m5.phase == "playing" { collect_pickups(m5) } else { m5 }
}

step_boomerang : Model -> Model
step_boomerang = |m|
    if m.boom.on == 0 {
        m
    } else {
        b = m.boom
        nx = if b.ret == 0 { b.x + b.dx } else { b.x + sign_i64(m.px - b.x) }
        ny = if b.ret == 0 { b.y + b.dy } else { b.y + sign_i64(m.py - b.y) }
        nsteps = b.steps + 1
        hit_wall = is_solid_for_proj(tile_at(m, nx, ny))
        if b.ret == 1 and nx == m.px and ny == m.py {
            { ..m, boom: { ..b, on: 0 } }
        } else if b.ret == 0 and (hit_wall or nsteps >= 5) {
            { ..m, boom: { ..b, ret: 1, steps: nsteps } }
        } else {
            m1 = { ..m, boom: { ..b, x: nx, y: ny, steps: nsteps } }
            # Stun any enemy hit by boomerang (including boss!)
            stunned = List.map(m1.enemies, |e| {
                if e.x == nx and e.y == ny {
                    { ..e, stun: if e.kind == 4 { 4 } else { 6 } }
                } else {
                    e
                }
            })
            had_stun = List.any(m1.enemies, |e| e.x == nx and e.y == ny)
            m2 = if had_stun { add_cue({ ..m1, enemies: stunned }, "hit") } else { m1 }
            # Fetch dynamic pickups straight to player!
            fetch_pickups_at(m2, nx, ny)
        }
    }

fetch_pickups_at : Model, I64, I64 -> Model
fetch_pickups_at = |m, x, y| {
    res = List.fold(m.dyn_pickups, { model: m, rem: [] }, |acc, p| {
        if p.room == acc.model.room and p.x == x and p.y == y and p.kind != 6 {
            { model: apply_pickup(acc.model, p), rem: acc.rem }
        } else {
            { model: acc.model, rem: List.append(acc.rem, p) }
        }
    })
    { ..res.model, dyn_pickups: res.rem }
}

step_bomb : Model -> Model
step_bomb = |m|
    if m.bomb.on == 0 {
        m
    } else if m.bomb.fuse > 1 {
        { ..m, bomb: { ..m.bomb, fuse: m.bomb.fuse - 1 } }
    } else {
        detonate_bomb(m)
    }

detonate_bomb : Model -> Model
detonate_bomb = |m| {
    bx = m.bomb.x
    by = m.bomb.y
    same_room = m.bomb.room == m.room
    m_clear = { ..m, bomb: { on: 0, room: -1, x: 0, y: 0, fuse: 0 } }
    if Bool.not(same_room) {
        m_clear
    } else {
        m0 = add_cue({ ..m_clear, blast_t: 2, blast_x: bx, blast_y: by }, "bomb")
        offsets = [
            { dx: -1, dy: -1 }, { dx: 0, dy: -1 }, { dx: 1, dy: -1 },
            { dx: -1, dy: 0 }, { dx: 0, dy: 0 }, { dx: 1, dy: 0 },
            { dx: -1, dy: 1 }, { dx: 0, dy: 1 }, { dx: 1, dy: 1 },
        ]
        res = List.fold(offsets, { model: m0, hit_ids: [] }, |acc, off| {
            tx = bx + off.dx
            ty = by + off.dy
            t = tile_at(acc.model, tx, ty)
            m_wall = if t == 37 { # cracked secret wall '%'
                m_sec = {
                    ..acc.model,
                    cracked_open: add_unique(acc.model.cracked_open, acc.model.room),
                    secrets: acc.model.secrets + 1,
                    score: acc.model.score + 100,
                }
                add_cue(update_best(set_banner(m_sec, "SECRET REVEALED!", 6)), "secret")
            } else if t == 116 { # bush
                cut_bush(acc.model, tx, ty)
            } else {
                acc.model
            }
            push_dir = if off.dx > 0 { 1 }
                else if off.dx < 0 { 3 }
                else if off.dy > 0 { 2 }
                else if off.dy < 0 { 0 }
                else { m_wall.dir }
            hit_enemies_at_ex(m_wall, tx, ty, 4, push_dir, Bool.True, acc.hit_ids)
        })
        if abs_i64(res.model.px - bx) <= 1 and abs_i64(res.model.py - by) <= 1 {
            away = if res.model.px > bx { 1 }
                else if res.model.px < bx { 3 }
                else if res.model.py > by { 2 }
                else { 0 }
            hurt = hurt_player(res.model, 1, away)
            if hurt.phase == "playing" and hurt.hp < res.model.hp {
                set_banner(hurt, "DANGER: caught in blast!", 4)
            } else {
                hurt
            }
        } else {
            res.model
        }
    }
}

step_enemies : Model -> Model
step_enemies = |m| {
    res = List.fold(m.enemies, { model: m, list: [] }, |acc, e| {
        if e.stun > 0 {
            { model: acc.model, list: List.append(acc.list, { ..e, stun: e.stun - 1 }) }
        } else {
            out = step_one_enemy(acc.model, e)
            { model: out.model, list: List.append(acc.list, out.enemy) }
        }
    })
    m1 = { ..res.model, enemies: res.list }
    # Check contact damage with player
    List.fold(m1.enemies, m1, |acc, e| {
        if e.x == acc.px and e.y == acc.py and e.stun == 0 {
            hurt_player(acc, 1, e.dir)
        } else {
            acc
        }
    })
}

step_one_enemy : Model, Enemy -> { model : Model, enemy : Enemy }
step_one_enemy = |m, e|
    if e.kind == 0 { step_slime(m, e) }
    else if e.kind == 1 { step_octo(m, e) }
    else if e.kind == 2 { step_knight(m, e) }
    else if e.kind == 3 { step_ghost(m, e) }
    else { step_warden(m, e) }

step_slime : Model, Enemy -> { model : Model, enemy : Enemy }
step_slime = |m, e| {
    dist = abs_i64(m.px - e.x) + abs_i64(m.py - e.y)
    if e.cd > 1 {
        { model: m, enemy: { ..e, cd: e.cd - 1 } }
    } else if dist <= 4 {
        # Lunge toward player
        d = dir_toward(e.x, e.y, m.px, m.py)
        { model: m, enemy: try_move_enemy(m, { ..e, dir: d, cd: 2 }, d, Bool.False) }
    } else {
        r1 = Rng.step(m.rng)
        d = (r1 % 4).to_i64_wrap()
        { model: { ..m, rng: r1 }, enemy: try_move_enemy(m, { ..e, dir: d, cd: 3 }, d, Bool.False) }
    }
}

step_octo : Model, Enemy -> { model : Model, enemy : Enemy }
step_octo = |m, e| {
    d = dir_toward(e.x, e.y, m.px, m.py)
    aligned = e.x == m.px or e.y == m.py
    if e.cd <= 1 and aligned {
        m1 = spawn_proj(m, e.x + dir_dx(d), e.y + dir_dy(d), dir_dx(d), dir_dy(d), 0)
        { model: add_cue(m1, "fire"), enemy: { ..e, dir: d, cd: 5 } }
    } else if e.cd <= 1 {
        # Try to sidestep to align with player
        r1 = Rng.step(m.rng)
        md = if e.x != m.px and abs_i64(e.x - m.px) > abs_i64(e.y - m.py) {
            if m.py > e.y { 2 } else { 0 }
        } else {
            (r1 % 4).to_i64_wrap()
        }
        { model: { ..m, rng: r1 }, enemy: try_move_enemy(m, { ..e, dir: d, cd: 2 }, md, Bool.False) }
    } else {
        { model: m, enemy: { ..e, dir: d, cd: e.cd - 1 } }
    }
}

step_knight : Model, Enemy -> { model : Model, enemy : Enemy }
step_knight = |m, e|
    if e.tele == 1 {
        # Dash up to 2 tiles in locked direction
        e1 = try_move_enemy(m, { ..e, tele: 0, cd: 3 }, e.dir, Bool.False)
        e2 = try_move_enemy(m, e1, e.dir, Bool.False)
        { model: m, enemy: e2 }
    } else if (e.x == m.px or e.y == m.py) and abs_i64(m.px - e.x) + abs_i64(m.py - e.y) <= 7 {
        d = dir_toward(e.x, e.y, m.px, m.py)
        # Telegraph charge for 1 tick!
        { model: m, enemy: { ..e, dir: d, tele: 1, cd: 1 } }
    } else if e.cd <= 1 {
        r1 = Rng.step(m.rng)
        d = (r1 % 4).to_i64_wrap()
        { model: { ..m, rng: r1 }, enemy: try_move_enemy(m, { ..e, dir: d, cd: 2 }, d, Bool.False) }
    } else {
        { model: m, enemy: { ..e, cd: e.cd - 1 } }
    }

step_ghost : Model, Enemy -> { model : Model, enemy : Enemy }
step_ghost = |m, e|
    if e.cd > 1 {
        { model: m, enemy: { ..e, cd: e.cd - 1 } }
    } else {
        # Phases directly across water/pits/bushes toward player
        d = dir_toward(e.x, e.y, m.px, m.py)
        { model: m, enemy: try_move_enemy(m, { ..e, dir: d, cd: 3 }, d, Bool.True) }
    }

step_warden : Model, Enemy -> { model : Model, enemy : Enemy }
step_warden = |m, e| {
    enraged = m.boss_phase >= 2
    move_cd = if enraged { 2 } else { 3 }
    d = dir_toward(e.x, e.y, m.px, m.py)
    if e.cd <= 1 {
        # Fire ember spread! Phase 1: 3-way aimed; Phase 2: 4-way cross!
        m1 = if enraged {
            ma = spawn_proj(m, e.x, e.y - 1, 0, -1, 1)
            mb = spawn_proj(ma, e.x + 1, e.y, 1, 0, 1)
            mc = spawn_proj(mb, e.x, e.y + 1, 0, 1, 1)
            spawn_proj(mc, e.x - 1, e.y, -1, 0, 1)
        } else {
            side_l = (d + 3) % 4
            side_r = (d + 1) % 4
            ma = spawn_proj(m, e.x + dir_dx(d), e.y + dir_dy(d), dir_dx(d), dir_dy(d), 1)
            mb = spawn_proj(ma, e.x + dir_dx(side_l), e.y + dir_dy(side_l), dir_dx(side_l), dir_dy(side_l), 1)
            spawn_proj(mb, e.x + dir_dx(side_r), e.y + dir_dy(side_r), dir_dx(side_r), dir_dy(side_r), 1)
        }
        # Orbit inside Sanctum bounds (4..15, 3..7)
        od = next_orbit_dir(e.x, e.y)
        e1 = try_move_enemy(m1, { ..e, dir: d, cd: move_cd, tele: if enraged { 1 } else { 0 } }, od, Bool.True)
        { model: add_cue(m1, "fire"), enemy: e1 }
    } else {
        { model: m, enemy: { ..e, cd: e.cd - 1, dir: d } }
    }
}

next_orbit_dir : I64, I64 -> I64
next_orbit_dir = |x, y|
    if y <= 3 and x < 15 { 1 }
    else if x >= 15 and y < 7 { 2 }
    else if y >= 7 and x > 4 { 3 }
    else { 0 }

try_move_enemy : Model, Enemy, I64, Bool -> Enemy
try_move_enemy = |m, e, d, phasing| {
    nx = e.x + dir_dx(d)
    ny = e.y + dir_dy(d)
    t = tile_at(m, nx, ny)
    blocked = if phasing { is_solid_for_ghost(t) } else { is_solid_for_ground_enemy(t) }
    if blocked { e } else { { ..e, x: nx, y: ny, dir: d } }
}

dir_toward : I64, I64, I64, I64 -> I64
dir_toward = |fx, fy, tx, ty| {
    dx = tx - fx
    dy = ty - fy
    if abs_i64(dx) >= abs_i64(dy) {
        if dx >= 0 { 1 } else { 3 }
    } else {
        if dy >= 0 { 2 } else { 0 }
    }
}

sign_i64 : I64 -> I64
sign_i64 = |v| if v > 0 { 1 } else if v < 0 { -1 } else { 0 }

# --- projectiles & shield block ----------------------------------------------

spawn_proj : Model, I64, I64, I64, I64, I64 -> Model
spawn_proj = |m, x, y, dx, dy, kind|
    if List.len(m.projs) >= max_projs or is_solid_for_proj(tile_at(m, x, y)) {
        m
    } else {
        { ..m, projs: List.append(m.projs, { x: x, y: y, dx: dx, dy: dy, life: 12, kind: kind }) }
    }

step_projectiles : Model -> Model
step_projectiles = |m| {
    res = List.fold(m.projs, { model: m, list: [] }, |acc, p| {
        nx = p.x + p.dx
        ny = p.y + p.dy
        nl = p.life - 1
        if nl <= 0 or is_solid_for_proj(tile_at(acc.model, nx, ny)) {
            acc
        } else if nx == acc.model.px and ny == acc.model.py {
            m_hit = hit_player_with_proj(acc.model, p)
            { model: m_hit, list: acc.list }
        } else {
            { model: acc.model, list: List.append(acc.list, { ..p, x: nx, y: ny, life: nl }) }
        }
    })
    { ..res.model, projs: res.list }
}

is_blocking_proj : Model, Proj -> Bool
is_blocking_proj = |m, p|
    if m.shield_t <= 0 {
        Bool.False
    } else {
        # Player facing opposite to projectile travel direction blocks it!
        m.dir == 0 and p.dy == 1
            or m.dir == 2 and p.dy == -1
            or m.dir == 1 and p.dx == -1
            or m.dir == 3 and p.dx == 1
    }

hit_player_with_proj : Model, Proj -> Model
hit_player_with_proj = |m, p|
    if is_blocking_proj(m, p) {
        add_cue(set_banner(m, "BLOCKED!", 2), "block")
    } else {
        pdir = if p.dx == 1 { 1 } else if p.dx == -1 { 3 } else if p.dy == 1 { 2 } else { 0 }
        hurt_player(m, 1, pdir)
    }

hurt_player : Model, I64, I64 -> Model
hurt_player = |m, dmg, from_dir|
    if m.iframe > 0 or m.phase != "playing" {
        m
    } else {
        nhp = clamp_i64(m.hp - dmg, 0, m.max_hp)
        if nhp <= 0 {
            add_cue(update_best({ ..m, hp: 0, phase: "lost", banner: "GAME OVER - R to Retry", banner_t: 99 }), "game_over")
        } else {
            kx = m.px + dir_dx(from_dir)
            ky = m.py + dir_dy(from_dir)
            ok_kb = Bool.not(is_solid_for_player(tile_at(m, kx, ky)))
            px2 = if ok_kb { kx } else { m.px }
            py2 = if ok_kb { ky } else { m.py }
            add_cue({ ..m, hp: nhp, iframe: 4, px: px2, py: py2 }, "hurt")
        }
    }

# --- rendering (Screen 38x18) ------------------------------------------------

view : Model -> Str
view = |m| Screen.render_json(frame(m))

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

st : U8, U8, Bool -> { fg : U8, bg : U8, bold : Bool }
st = |fg, bg, bold| { fg: fg, bg: bg, bold: bold }

frame : Model -> Screen
frame = |m| {
    s0 = Screen.new(screen_w, screen_h)
    # Top HUD
    hearts = heart_bar(m.hp, m.max_hp)
    hud1 = "HP:${hearts} K:${i64_str(m.keys)} B:${i64_str(m.bombs)} \$${i64_str(m.rupees)} SC:${i64_str(m.score)}"
    hud2 = "${room_name(m.room)} (Q${i64_str(m.quest)})  Sec:${i64_str(m.secrets)}"
    s1 = Screen.put_text(s0, 0, 0, hud1, st(231, 0, Bool.True))
    s2 = Screen.put_text(s1, 0, 1, hud2, st(221, 0, Bool.False))

    # Bordered 20x11 room playfield at (0, 2) -> box occupies x=0..21, y=2..14
    s3 = draw_border(s2, 0, 2, 22, 13)
    s4 = draw_tiles(s3, m, 1, 3)
    s5 = draw_pickups(s4, m, 1, 3)
    s6 = draw_bomb_and_boom(s5, m, 1, 3)
    s7 = draw_enemies(s6, m, 1, 3)
    s8 = draw_projs(s7, m, 1, 3)
    s9 = draw_player(s8, m, 1, 3)

    # Right sidebar (minimap + status + legend) at x=23..37
    s10 = draw_sidebar(s9, m, 23, 3)

    # Bottom banner (or goal/danger hint) & declared button row for the
    # default-controls deck: every [Label] canonicalises to a word command.
    btxt = if m.banner_t > 0 { m.banner } else { objective_hint(m) }
    s11 = Screen.put_text(s10, 0, 15, btxt, st(226, 0, Bool.True))
    s12 = Screen.put_text(s11, 0, 16, "[Up][Down][Left][Right][Slash][Bomb]", st(249, 0, Bool.False))
    s13 = Screen.put_text(s12, 0, 17, "[Shield][Boom][Pause][Help][Restart]", st(245, 0, Bool.False))

    if m.help_open == 1 {
        draw_help_overlay(s13)
    } else if m.phase == "paused" {
        box = Screen.fill(s13, 4, 6, 30, 5, " ", st(231, 236, Bool.False))
        b1 = draw_border(box, 4, 6, 30, 5)
        Screen.put_text(b1, 10, 8, "PAUSED - P TO RESUME", st(226, 236, Bool.True))
    } else if m.phase == "won" {
        box = Screen.fill(s13, 2, 5, 34, 6, " ", st(231, 22, Bool.False))
        b1 = draw_border(box, 2, 5, 34, 6)
        b2 = Screen.put_text(b1, 8, 7, "VICTORY! CROWN CLAIMED!", st(226, 22, Bool.True))
        Screen.put_text(b2, 5, 9, "SCORE ${i64_str(m.score)}  ENTER/R: Q${i64_str(m.quest + 1)}", st(231, 22, Bool.False))
    } else if m.phase == "lost" {
        box = Screen.fill(s13, 3, 6, 32, 5, " ", st(231, 52, Bool.False))
        b1 = draw_border(box, 3, 6, 32, 5)
        Screen.put_text(b1, 6, 8, "GAME OVER - R/ENTER TO RETRY", st(226, 52, Bool.True))
    } else {
        s13
    }
}

heart_bar : I64, I64 -> Str
heart_bar = |hp, max_hp| {
    total = max_hp / 2
    full = hp / 2
    half = hp % 2
    List.fold(Screen.range(0, i64_to_u64(total)), "", |acc, i| {
        idx = i.to_i64_wrap()
        if idx < full { Str.concat(acc, "♥") }
        else if idx == full and half == 1 { Str.concat(acc, "+") }
        else { Str.concat(acc, ".") }
    })
}

draw_border : Screen, U64, U64, U64, U64 -> Screen
draw_border = |s, x, y, w, h| {
    c = st(179, 0, Bool.False)
    s1 = Screen.rule(s, x, y, w, "-", c)
    s2 = Screen.rule(s1, x, y + h - 1, w, "-", c)
    s3 = List.fold(Screen.range(y + 1, y + h - 1), s2, |acc, row| {
        a = Screen.put_text(acc, x, row, "|", c)
        Screen.put_text(a, x + w - 1, row, "|", c)
    })
    s4 = Screen.put_text(s3, x, y, "+", c)
    s5 = Screen.put_text(s4, x + w - 1, y, "+", c)
    s6 = Screen.put_text(s5, x, y + h - 1, "+", c)
    Screen.put_text(s6, x + w - 1, y + h - 1, "+", c)
}

draw_tiles : Screen, Model, U64, U64 -> Screen
draw_tiles = |s, m, ox, oy|
    List.fold(Screen.range(0, i64_to_u64(room_h)), s, |sy_acc, uy| {
        y = uy.to_i64_wrap()
        List.fold(Screen.range(0, i64_to_u64(room_w)), sy_acc, |sx_acc, ux| {
            x = ux.to_i64_wrap()
            t = tile_at(m, x, y)
            pair = tile_glyph_style(t, m.room)
            Screen.put_text(sx_acc, ox + ux, oy + uy, pair.ch, pair.style)
        })
    })

tile_glyph_style : U8, I64 -> { ch : Str, style : { fg : U8, bg : U8, bold : Bool } }
tile_glyph_style = |t, room|
    if t == 87 { # 'W' wall
        if room < 4 { { ch: "#", style: st(108, 0, Bool.False) } }
        else { { ch: "#", style: st(244, 0, Bool.False) } }
    } else if t == 126 { # '~' water / lava
        if room < 4 { { ch: "~", style: st(39, 0, Bool.False) } }
        else { { ch: "~", style: st(202, 0, Bool.True) } }
    } else if t == 61 { { ch: "=", style: st(180, 0, Bool.False) } } # bridge
    else if t == 116 { { ch: "t", style: st(34, 0, Bool.False) } } # bush
    else if t == 37 { { ch: "%", style: st(214, 0, Bool.True) } } # cracked wall
    else if t == 71 { { ch: "G", style: st(196, 0, Bool.True) } } # barred gate
    else if t == 76 { { ch: "L", style: st(220, 0, Bool.True) } } # locked door
    else if t == 95 { { ch: "_", style: st(51, 0, Bool.True) } } # switch
    else if t == 83 { { ch: "*", style: st(226, 0, Bool.True) } } # shrine
    else if t == 68 { { ch: "D", style: st(208, 0, Bool.True) } } # dungeon portal
    else { { ch: ".", style: st(236, 0, Bool.False) } }

draw_pickups : Screen, Model, U64, U64 -> Screen
draw_pickups = |s, m, ox, oy| {
    s1 = List.fold(static_pickups, s, |acc, p| {
        if p.room == m.room and Bool.not(list_has(m.collected, p.id)) {
            draw_one_pickup(acc, p, ox, oy)
        } else {
            acc
        }
    })
    List.fold(m.dyn_pickups, s1, |acc, p| {
        if p.room == m.room { draw_one_pickup(acc, p, ox, oy) } else { acc }
    })
}

draw_one_pickup : Screen, Pickup, U64, U64 -> Screen
draw_one_pickup = |s, p, ox, oy| {
    pair = if p.kind == 0 { { ch: "\$", style: st(46, 0, Bool.True) } }
        else if p.kind == 1 { { ch: "h", style: st(204, 0, Bool.True) } }
        else if p.kind == 2 { { ch: "k", style: st(226, 0, Bool.True) } }
        else if p.kind == 3 { { ch: "b", style: st(249, 0, Bool.True) } }
        else if p.kind == 4 { { ch: "H", style: st(196, 0, Bool.True) } }
        else if p.kind == 5 { { ch: "U", style: st(214, 0, Bool.True) } }
        else { { ch: "C", style: st(226, 0, Bool.True) } }
    Screen.put_text(s, ox + i64_to_u64(p.x), oy + i64_to_u64(p.y), pair.ch, pair.style)
}

draw_bomb_and_boom : Screen, Model, U64, U64 -> Screen
draw_bomb_and_boom = |s, m, ox, oy| {
    s1 = if m.bomb.on == 1 and m.bomb.room == m.room {
        Screen.put_text(s, ox + i64_to_u64(m.bomb.x), oy + i64_to_u64(m.bomb.y), i64_str(m.bomb.fuse), st(208, 0, Bool.True))
    } else { s }
    s2 = if m.blast_t > 0 {
        Screen.put_text(s1, ox + i64_to_u64(clamp_i64(m.blast_x - 1, 0, room_w - 3)), oy + i64_to_u64(m.blast_y), "***", st(226, 196, Bool.True))
    } else { s1 }
    if m.boom.on == 1 {
        Screen.put_text(s2, ox + i64_to_u64(m.boom.x), oy + i64_to_u64(m.boom.y), ")", st(220, 0, Bool.True))
    } else { s2 }
}

draw_enemies : Screen, Model, U64, U64 -> Screen
draw_enemies = |s, m, ox, oy|
    List.fold(m.enemies, s, |acc, e| {
        ch = if e.stun > 0 { "z" }
            else if e.kind == 0 { "s" }
            else if e.kind == 1 { "o" }
            else if e.kind == 2 { if e.tele == 1 { "!" } else { "K" } }
            else if e.kind == 3 { "g" }
            else { "W" }
        fg = if e.stun > 0 { 51 }
            else if e.kind == 0 { 46 }
            else if e.kind == 1 { 203 }
            else if e.kind == 2 { if e.tele == 1 { 226 } else { 248 } }
            else if e.kind == 3 { 153 }
            else if m.boss_phase >= 2 { 196 } else { 208 }
        Screen.put_text(acc, ox + i64_to_u64(e.x), oy + i64_to_u64(e.y), ch, st(fg, 0, Bool.True))
    })

draw_projs : Screen, Model, U64, U64 -> Screen
draw_projs = |s, m, ox, oy|
    List.fold(m.projs, s, |acc, p| {
        ch = if p.kind == 1 { "+" } else { "." }
        fg = if p.kind == 1 { 208 } else { 255 }
        Screen.put_text(acc, ox + i64_to_u64(p.x), oy + i64_to_u64(p.y), ch, st(fg, 0, Bool.True))
    })

draw_player : Screen, Model, U64, U64 -> Screen
draw_player = |s, m, ox, oy| {
    s1 = if m.slash_t > 0 {
        sch = if m.dir == 0 or m.dir == 2 { "|" } else { "-" }
        Screen.put_text(s, ox + i64_to_u64(m.slash_x), oy + i64_to_u64(m.slash_y), sch, st(231, 0, Bool.True))
    } else { s }
    p_fg = if m.iframe > 0 { 226 } else if m.shield_t > 0 { 51 } else { 118 }
    p_ch = if m.shield_t > 0 { "O" } else { "@" }
    Screen.put_text(s1, ox + i64_to_u64(m.px), oy + i64_to_u64(m.py), p_ch, st(p_fg, 0, Bool.True))
}

draw_sidebar : Screen, Model, U64, U64 -> Screen
draw_sidebar = |s, m, x, y| {
    s1 = Screen.put_text(s, x, y, "OVERWORLD", st(114, 0, Bool.True))
    s2 = Screen.put_text(s1, x, y + 1, minimap_row(m.room, 2, 3), st(250, 0, Bool.False))
    s3 = Screen.put_text(s2, x, y + 2, minimap_row(m.room, 0, 1), st(250, 0, Bool.False))
    s4 = Screen.put_text(s3, x, y + 4, "EMBER KEEP", st(208, 0, Bool.True))
    s5 = Screen.put_text(s4, x, y + 5, minimap_row(m.room, 6, 7), st(250, 0, Bool.False))
    s6 = Screen.put_text(s5, x, y + 6, minimap_row(m.room, 4, 5), st(250, 0, Bool.False))
    s7 = Screen.put_text(s6, x, y + 8, "DMG:${i64_str(m.sword_dmg)} DIR:${dir_glyph(m.dir)}", st(221, 0, Bool.False))
    s8 = if m.room == 7 and m.boss_defeated == 0 {
        Screen.put_text(s7, x, y + 9, "BOSS:${i64_str(m.boss_hp)}/${i64_str(m.boss_max_hp)}", st(196, 0, Bool.True))
    } else {
        Screen.put_text(s7, x, y + 9, "SHD:${if m.shield_t > 0 { "ON " } else { "off" }}", st(51, 0, Bool.False))
    }
    s9 = Screen.put_text(s8, x, y + 10, "KEYS:${i64_str(m.keys)} B:${i64_str(m.bombs)}", st(226, 0, Bool.False))
    Screen.put_text(s9, x, y + 11, "BEST:${i64_str(m.best_score)}", st(221, 0, Bool.False))
}

minimap_row : I64, I64, I64 -> Str
minimap_row = |cur, a, b| {
    ca = if cur == a { "[@]" } else { "[ ]" }
    cb = if cur == b { "[@]" } else { "[ ]" }
    "${ca}-${cb}"
}

dir_glyph : I64 -> Str
dir_glyph = |d| if d == 0 { "N" } else if d == 1 { "E" } else if d == 2 { "S" } else { "W" }

draw_help_overlay : Screen -> Screen
draw_help_overlay = |s| {
    box = Screen.fill(s, 1, 2, 36, 14, " ", st(231, 235, Bool.False))
    b = draw_border(box, 1, 2, 36, 14)
    l1 = Screen.put_text(b, 10, 3, "EMBER QUEST - HELP", st(226, 235, Bool.True))
    l2 = Screen.put_text(l1, 3, 5, "Move:      WASD / Arrow keys", st(231, 235, Bool.False))
    l3 = Screen.put_text(l2, 3, 6, "Sword:     Space / J / Enter", st(231, 235, Bool.False))
    l4 = Screen.put_text(l3, 3, 7, "Shield:    F / X (block front!)", st(51, 235, Bool.False))
    l5 = Screen.put_text(l4, 3, 8, "Boomerang: B / K (stun/fetch)", st(220, 235, Bool.False))
    l6 = Screen.put_text(l5, 3, 9, "Bomb:      E / C (break % wall)", st(208, 235, Bool.False))
    l7 = Screen.put_text(l6, 3, 11, "s=Slime o=Octo K=Knight g=Ghost", st(46, 235, Bool.False))
    l8 = Screen.put_text(l7, 3, 12, "W=Boss C=Crown %=Cracked G=Gate", st(226, 235, Bool.False))
    l9 = Screen.put_text(l8, 3, 13, "Goal: keys -> Warden -> Crown C", st(226, 235, Bool.True))
    Screen.put_text(l9, 3, 14, "Press H/? or ESC to close", st(249, 235, Bool.False))
}

# --- goal / danger hint ------------------------------------------------------

# True when the player should be warned right now: lit bomb in this room,
# a Knight telegraphing its charge, low HP, or the enraged Warden.
in_danger : Model -> Bool
in_danger = |m|
    m.phase == "playing"
        and ((m.bomb.on == 1 and m.bomb.room == m.room)
            or m.hp <= 2
            or List.any(m.enemies, |e| e.tele == 1 and e.stun == 0)
            or (m.room == 7 and m.boss_defeated == 0 and m.boss_phase >= 2))

# One-line goal/hint for the banner row (and records), danger first.
objective_hint : Model -> Str
objective_hint = |m|
    if m.phase == "won" { "Goal done! [Restart]=Quest+1" }
    else if m.phase == "lost" { "Fallen. [Restart] to retry" }
    else if m.phase == "paused" { "Paused. [Pause] to resume" }
    else if m.crown_on == 1 { "Goal: claim the Crown (C)!" }
    else if m.bomb.on == 1 and m.bomb.room == m.room { "DANGER: bomb fuse ${i64_str(m.bomb.fuse)} - run!" }
    else if List.any(m.enemies, |e| e.tele == 1 and e.stun == 0) { "DANGER: Knight charging - move!" }
    else if m.room == 7 and m.boss_defeated == 0 and m.boss_phase >= 2 { "DANGER: enraged! Stun, then slash" }
    else if m.hp <= 2 { "DANGER: low HP! Shrine/hearts heal" }
    else if m.room == 0 { "Goal: east/north; shrine (*) heals" }
    else if m.room == 1 { "Hint: bomb the cracked wall %" }
    else if m.room == 2 {
        if list_has(m.switches, 2) { "Goal: take Key, head east/north" }
        else { "Hint: step on switch _ for key" }
    }
    else if m.room == 3 { "Goal: north through portal D" }
    else if m.room == 4 {
        if Bool.not(list_has(m.switches, 4)) { "Hint: switch _ opens east gate" }
        else if m.keys == 0 { "Hint: Key #2 east in Guarded Vault" }
        else { "Goal: unlock north door L" }
    }
    else if m.room == 5 { "Goal: grab Key #2, return west" }
    else if m.room == 6 {
        if m.keys == 0 { "Hint: Key #3 south; Crest north" }
        else { "Goal: unlock east door to Warden" }
    }
    else { "Goal: defeat the Ember Warden (W)" }

# --- records, wants, snapshot, restore ---------------------------------------

active_mml : Model -> Str
active_mml = |m|
    if m.phase == "won" { mml_victory }
    else if m.room == 7 and m.boss_defeated == 0 { mml_boss }
    else if m.room >= 4 { mml_dungeon }
    else { mml_overworld }

active_track_name : Model -> Str
active_track_name = |m|
    if m.phase == "won" { "victory" }
    else if m.room == 7 and m.boss_defeated == 0 { "boss" }
    else if m.room >= 4 { "dungeon" }
    else { "overworld" }

active_music_theme : Model -> Str
active_music_theme = |m|
    if m.phase == "won" { "harbor" }
    else if m.room == 7 and m.boss_defeated == 0 { "boss" }
    else if m.room >= 4 { "cavern" }
    else { "retro8bit" }

result_outcome : Model -> Str
result_outcome = |m|
    if m.phase == "won" { "victory" }
    else if m.phase == "lost" { "game_over" }
    else { "in_progress" }

join_strs : List(Str) -> Str
join_strs = |xs|
    List.fold_with_index(xs, "", |acc, s, i| if i == 0 { s } else { "${acc},${s}" })

join_i64s : List(I64) -> Str
join_i64s = |xs| join_strs(List.map(xs, i64_str))

scene_json_str : Model -> Str
scene_json_str = |m| {
    shd = if m.shield_t > 0 { "true" } else { "false" }
    sl = if m.slash_t > 0 { "true" } else { "false" }
    es = join_strs(List.map(m.enemies, |e| "[${i64_str(e.kind)},${i64_str(e.x)},${i64_str(e.y)},${i64_str(e.hp)}]"))
    ps = join_strs(List.map(m.projs, |p| "[${i64_str(p.kind)},${i64_str(p.x)},${i64_str(p.y)}]"))
    "{\"room\":${i64_str(m.room)},\"name\":\"${room_name(m.room)}\",\"zone\":\"${room_zone(m.room)}\",\"w\":${i64_str(room_w)},\"h\":${i64_str(room_h)},\"player\":[${i64_str(m.px)},${i64_str(m.py)},${i64_str(m.dir)}],\"shield\":${shd},\"slash\":${sl},\"enemies\":[${es}],\"projs\":[${ps}]}"
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
    is_boss = m.room == 7 and m.boss_defeated == 0
    boss_str = if is_boss { "true" } else { "false" }
    intensity = if is_boss and m.boss_phase >= 2 { "1.0" }
        else if is_boss { "0.85" }
        else if m.room >= 4 { "0.55" }
        else { "0.35" }
    mml = active_mml(m)
    theme = active_music_theme(m)
    cues = join_strs(List.map(m.audio_cues, |c| "\"${c}\""))
    sc = scene_json_str(m)
    rname = room_name(m.room)
    outcome = result_outcome(m)
    danger_str = if in_danger(m) { "true" } else { "false" }
    "{\"phase\":\"${m.phase}\",\"quest\":${i64_str(m.quest)},\"room\":${i64_str(m.room)},\"room_name\":\"${rname}\",\"hp\":${i64_str(m.hp)},\"max_hp\":${i64_str(m.max_hp)},\"rupees\":${i64_str(m.rupees)},\"keys\":${i64_str(m.keys)},\"bombs\":${i64_str(m.bombs)},\"score\":${i64_str(m.score)},\"best_score\":${i64_str(m.best_score)},\"secrets\":${i64_str(m.secrets)},\"ticks\":${i64_str(m.ticks)},\"boss_hp\":${i64_str(m.boss_hp)},\"boss_phase\":${i64_str(m.boss_phase)},\"hint\":\"${objective_hint(m)}\",\"danger\":${danger_str},\"mml\":\"${mml}\",\"music\":{\"theme\":\"${theme}\",\"boss\":${boss_str},\"intensity\":${intensity},\"track\":\"${active_track_name(m)}\",\"mml\":\"${mml}\"},\"audio_cues\":[${cues}],\"scene\":${sc},\"app_result\":{\"app_id\":\"ember-quest\",\"result_kind\":\"score\",\"players\":[\"player\"],\"score\":${i64_str(m.score)},\"outcome\":\"${outcome}\",\"summary\":\"Ember Quest Q${i64_str(m.quest)} ${rname} score ${i64_str(m.score)} (${m.phase})\"}}"
}

## Stop time.tick subscription while paused, won, lost, or viewing help!
wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m|
    if m.phase == "playing" and m.help_open == 0 {
        "{\"v\":1,\"subscribe\":[\"time.tick:300\"],\"requests\":[]}"
    } else {
        "{}"
    }

snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m| {
    es = join_strs(List.map(m.enemies, |e| "[${i64_str(e.id)},${i64_str(e.kind)},${i64_str(e.x)},${i64_str(e.y)},${i64_str(e.hp)},${i64_str(e.max_hp)},${i64_str(e.dir)},${i64_str(e.cd)},${i64_str(e.stun)},${i64_str(e.tele)}]"))
    ps = join_strs(List.map(m.projs, |p| "[${i64_str(p.x)},${i64_str(p.y)},${i64_str(p.dx)},${i64_str(p.dy)},${i64_str(p.life)},${i64_str(p.kind)}]"))
    "{\"v\":1,\"phase\":\"${m.phase}\",\"quest\":${i64_str(m.quest)},\"room\":${i64_str(m.room)},\"px\":${i64_str(m.px)},\"py\":${i64_str(m.py)},\"dir\":${i64_str(m.dir)},\"hp\":${i64_str(m.hp)},\"max_hp\":${i64_str(m.max_hp)},\"rupees\":${i64_str(m.rupees)},\"keys\":${i64_str(m.keys)},\"bombs\":${i64_str(m.bombs)},\"sword_dmg\":${i64_str(m.sword_dmg)},\"score\":${i64_str(m.score)},\"best_score\":${i64_str(m.best_score)},\"secrets\":${i64_str(m.secrets)},\"ticks\":${i64_str(m.ticks)},\"rng\":${m.rng.to_str()},\"iframe\":${i64_str(m.iframe)},\"shield_t\":${i64_str(m.shield_t)},\"switches\":[${join_i64s(m.switches)}],\"unlocked_doors\":[${join_i64s(m.unlocked_doors)}],\"cracked_open\":[${join_i64s(m.cracked_open)}],\"collected\":[${join_i64s(m.collected)}],\"bushes_cut\":[${join_i64s(m.bushes_cut)}],\"boss_hp\":${i64_str(m.boss_hp)},\"boss_max_hp\":${i64_str(m.boss_max_hp)},\"boss_phase\":${i64_str(m.boss_phase)},\"boss_defeated\":${i64_str(m.boss_defeated)},\"crown_on\":${i64_str(m.crown_on)},\"help_open\":${i64_str(m.help_open)},\"enemies\":[${es}],\"projs\":[${ps}]}"
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text|
    match RocJson.decode_bounded(text, 16384) {
        Err(_) => init(0)
        Ok(doc) => {
            ver = json_i64(doc, "v", 0)
            if ver != 1 {
                init(0)
            } else {
                fresh = init(0)
                ph = json_str(doc, "phase")
                raw_phase = if ph == "paused" or ph == "won" or ph == "lost" { ph } else { "playing" }
                quest = clamp_i64(json_i64(doc, "quest", 1), 1, 99)
                room = clamp_i64(json_i64(doc, "room", 0), 0, 7)
                max_hp = clamp_i64(json_i64(doc, "max_hp", 6), 4, 12)
                hp = clamp_i64(json_i64(doc, "hp", max_hp), 0, max_hp)
                phase = if raw_phase == "playing" and hp == 0 { "lost" } else { raw_phase }
                bmax = clamp_i64(json_i64(doc, "boss_max_hp", 12), 4, 60)
                bdef = if json_i64(doc, "boss_defeated", 0) == 1 { 1 } else { 0 }
                raw_px = clamp_i64(json_i64(doc, "px", fresh.px), 1, room_w - 2)
                raw_py = clamp_i64(json_i64(doc, "py", fresh.py), 1, room_h - 2)
                crown_on = if json_i64(doc, "crown_on", 0) == 1 { 1 } else { 0 }
                base = {
                    ..fresh,
                    phase: phase,
                    quest: quest,
                    room: room,
                    px: raw_px,
                    py: raw_py,
                    dir: clamp_i64(json_i64(doc, "dir", 0), 0, 3),
                    hp: hp,
                    max_hp: max_hp,
                    rupees: clamp_i64(json_i64(doc, "rupees", 0), 0, 9999),
                    keys: clamp_i64(json_i64(doc, "keys", 0), 0, 9),
                    bombs: clamp_i64(json_i64(doc, "bombs", 4), 0, 20),
                    sword_dmg: clamp_i64(json_i64(doc, "sword_dmg", 1), 1, 6),
                    score: clamp_i64(json_i64(doc, "score", 0), 0, 999999),
                    best_score: clamp_i64(json_i64(doc, "best_score", 0), 0, 999999),
                    secrets: clamp_i64(json_i64(doc, "secrets", 0), 0, 99),
                    ticks: clamp_i64(json_i64(doc, "ticks", 0), 0, 999999),
                    rng: json_u64(doc, "rng", fresh.rng),
                    iframe: clamp_i64(json_i64(doc, "iframe", 0), 0, 10),
                    shield_t: clamp_i64(json_i64(doc, "shield_t", 0), 0, 10),
                    switches: json_i64_list(doc, "switches", 16),
                    unlocked_doors: json_i64_list(doc, "unlocked_doors", 16),
                    cracked_open: json_i64_list(doc, "cracked_open", 16),
                    collected: json_i64_list(doc, "collected", 32),
                    bushes_cut: json_i64_list(doc, "bushes_cut", 64),
                    boss_hp: clamp_i64(json_i64(doc, "boss_hp", bmax), 0, bmax),
                    boss_max_hp: bmax,
                    boss_phase: clamp_i64(json_i64(doc, "boss_phase", 1), 1, 2),
                    boss_defeated: bdef,
                    crown_on: crown_on,
                    help_open: if json_i64(doc, "help_open", 0) == 1 { 1 } else { 0 },
                    enemies: json_enemies(doc, room, quest, bdef),
                    projs: json_projs(doc),
                    dyn_pickups: if crown_on == 1 {
                        [{ id: 9999, kind: 6, x: 11, y: 5, room: 7, value: 1 }]
                    } else { [] },
                }
                if is_solid_for_player(tile_at(base, raw_px, raw_py)) {
                    { ..base, px: 9, py: 6 }
                } else {
                    base
                }
            }
        }
    }

# --- JSON helpers ------------------------------------------------------------

json_str : RocJson, Str -> Str
json_str = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => s
        Err(_) => ""
    }
    Err(_) => ""
}

parse_u64_bounded : List(U8), U64, U64 -> Try(U64, {})
parse_u64_bounded = |bytes, max_div10, max_mod10|
    if List.is_empty(bytes) {
        Err({})
    } else {
        parsed = List.fold(bytes, { ok: Bool.True, acc: 0.U64 }, |st_acc, b| {
            if st_acc.ok and b >= 48 and b <= 57 {
                d = (b - 48).to_u64()
                if st_acc.acc > max_div10 or (st_acc.acc == max_div10 and d > max_mod10) {
                    { ok: Bool.False, acc: 0 }
                } else {
                    { ok: Bool.True, acc: st_acc.acc * 10 + d }
                }
            } else {
                { ok: Bool.False, acc: 0 }
            }
        })
        if parsed.ok { Ok(parsed.acc) } else { Err({}) }
    }

parse_u64_val : RocJson -> Try(U64, {})
parse_u64_val = |v| match RocJson.as_number(v) {
    Err(_) => Err({})
    Ok(text) => parse_u64_bounded(Str.to_utf8(text), 1844674407370955161, 5)
}

parse_i64_val : RocJson -> Try(I64, {})
parse_i64_val = |v| match RocJson.as_number(v) {
    Err(_) => Err({})
    Ok(text) => {
        bytes = Str.to_utf8(text)
        neg = (List.first(bytes) ?? 0) == 45
        digits = if neg { List.drop_first(bytes, 1) } else { bytes }
        if neg {
            match parse_u64_bounded(digits, 922337203685477580, 8) {
                Err(_) => Err({})
                Ok(n) => if n == 9223372036854775808 {
                    Ok(n.to_i64_wrap())
                } else {
                    Ok(0 - n.to_i64_wrap())
                }
            }
        } else {
            match parse_u64_bounded(digits, 922337203685477580, 7) {
                Err(_) => Err({})
                Ok(n) => Ok(n.to_i64_wrap())
            }
        }
    }
}

json_i64 : RocJson, Str, I64 -> I64
json_i64 = |doc, key, fallback| match RocJson.get(doc, key) {
    Ok(v) => match parse_i64_val(v) {
        Ok(n) => n
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_u64 : RocJson, Str, U64 -> U64
json_u64 = |doc, key, fallback| match RocJson.get(doc, key) {
    Ok(v) => match parse_u64_val(v) {
        Ok(n) => n
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_i64_list : RocJson, Str, U64 -> List(I64)
json_i64_list = |doc, key, cap| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => List.take_first(
            List.keep_oks(items, |it| parse_i64_val(it)),
            cap,
        )
        Err(_) => []
    }
    Err(_) => []
}

arr_i64 : List(RocJson), U64, I64 -> I64
arr_i64 = |xs, idx, fallback| match List.get(xs, idx) {
    Ok(v) => match parse_i64_val(v) {
        Ok(n) => n
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_enemies : RocJson, I64, I64, I64 -> List(Enemy)
json_enemies = |doc, room, quest, bdef| match RocJson.get(doc, "enemies") {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => List.take_first(
            List.keep_oks(items, |it| match RocJson.as_array(it) {
                Ok(a) => if List.len(a) >= 10 {
                    mx = clamp_i64(arr_i64(a, 5, 2), 1, 60)
                    Ok({
                        id: arr_i64(a, 0, 0),
                        kind: clamp_i64(arr_i64(a, 1, 0), 0, 4),
                        x: clamp_i64(arr_i64(a, 2, 10), 1, room_w - 2),
                        y: clamp_i64(arr_i64(a, 3, 5), 1, room_h - 2),
                        hp: clamp_i64(arr_i64(a, 4, mx), 1, mx),
                        max_hp: mx,
                        dir: clamp_i64(arr_i64(a, 6, 0), 0, 3),
                        cd: clamp_i64(arr_i64(a, 7, 1), 0, 20),
                        stun: clamp_i64(arr_i64(a, 8, 0), 0, 20),
                        tele: clamp_i64(arr_i64(a, 9, 0), 0, 2),
                    })
                } else { Err({}) }
                Err(_) => Err({})
            }),
            max_enemies,
        )
        Err(_) => spawn_room_enemies(room, quest, bdef)
    }
    Err(_) => spawn_room_enemies(room, quest, bdef)
}

json_projs : RocJson -> List(Proj)
json_projs = |doc| match RocJson.get(doc, "projs") {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => List.take_first(
            List.keep_oks(items, |it| match RocJson.as_array(it) {
                Ok(a) => if List.len(a) >= 6 {
                    Ok({
                        x: clamp_i64(arr_i64(a, 0, 10), 0, room_w - 1),
                        y: clamp_i64(arr_i64(a, 1, 5), 0, room_h - 1),
                        dx: clamp_i64(arr_i64(a, 2, 0), -1, 1),
                        dy: clamp_i64(arr_i64(a, 3, 0), -1, 1),
                        life: clamp_i64(arr_i64(a, 4, 1), 1, 20),
                        kind: clamp_i64(arr_i64(a, 5, 0), 0, 1),
                    })
                } else { Err({}) }
                Err(_) => Err({})
            }),
            max_projs,
        )
        Err(_) => []
    }
    Err(_) => []
}

# --- Named-Oracle Expect Tests (doc/agents/testing-doctrine.md) --------------

# Oracle 1: All 8 room maps have exact dimensions 20x11
expect List.all(Screen.range(0, 8), |ur| {
    rows = room_rows(ur.to_i64_wrap())
    List.len(rows) == 11 and List.all(rows, |row| List.len(Str.to_utf8(row)) == 20)
})

# Oracle 2: Grove palette has 33 entries with index 0 transparent
expect List.len(grove_palette) == 33 and (List.first(grove_palette) ?? "x") == ""

# Oracle 3: Every embedded sprite is exactly 8x8 = 64 valid Grove pixel bytes (0..32) and >=14 sprites
expect List.len(sprite_table) >= 14 and List.all(sprite_table, |sp| {
    bytes = Str.to_utf8(sp.data)
    sp.w == 8 and sp.h == 8 and List.len(bytes) == 64 and List.all(bytes, |b| b >= 48 and b <= 80)
})

# Oracle 4: All 4 MML tracks are distinct, non-empty, <512B, and free of "&&"
expect {
    tracks = [mml_overworld, mml_dungeon, mml_boss, mml_victory]
    List.all(tracks, |t| {
        n = List.len(Str.to_utf8(t))
        n > 10 and n < 512 and Bool.not(Str.contains(t, "&&"))
    }) and mml_overworld != mml_dungeon and mml_dungeon != mml_boss and mml_boss != mml_victory
}

# Oracle 5: Initial state starts at Village Shrine (room 0) with 6/6 HP and 4 bombs
expect {
    m = init(42)
    m.room == 0 and m.hp == 6 and m.max_hp == 6 and m.bombs == 4 and m.keys == 0 and m.phase == "playing"
}

# Oracle 6: Deterministic RNG initialization matches across identical seeds
expect (init(12345)).rng == (init(12345)).rng and (init(12345)).rng != (init(99)).rng

# Oracle 7: Room transition East from Village Shrine enters Whispering Forest at x=1
expect {
    m0 = { ..init(1), px: 18, py: 5 }
    m1 = update(m0, 0, "d")
    m1.room == 1 and m1.px == 1 and m1.py == 5
}

# Oracle 8: Room transition North from Ember Crag enters Dungeon Entry Hall and emits door cue
expect {
    m0 = { ..init(1), room: 3, px: 9, py: 1 }
    m1 = update(m0, 0, "w")
    m1.room == 4 and m1.py == 9 and List.any(m1.audio_cues, |c| c == "door")
}

# Oracle 9: Walls block player movement cleanly without leaving room bounds
expect {
    m0 = { ..init(1), px: 1, py: 5 }
    m1 = update(m0, 0, "a")
    m1.room == 0 and m1.px == 1 and m1.py == 5
}

# Oracle 10: Sword slash emits slash cue, cuts adjacent bush, and awards score
expect {
    m0 = { ..init(1), room: 0, px: 3, py: 3, dir: 0 } # bush at (3,2)
    m1 = update(m0, 0, " ")
    m1.slash_t == 2 and tile_at(m1, 3, 2) == 46 and m1.score >= 5 and List.any(m1.audio_cues, |c| c == "slash")
}

# Oracle 11: Sword slash damages enemy with knockback and hit cue
expect {
    e = { id: 10, kind: 0, x: 10, y: 5, hp: 3, max_hp: 3, dir: 3, cd: 2, stun: 0, tele: 0 }
    m0 = { ..init(1), room: 1, px: 9, py: 5, dir: 1, enemies: [e] }
    m1 = update(m0, 0, "j")
    match List.first(m1.enemies) {
        Ok(en) => en.hp == 2 and en.x == 11 and List.any(m1.audio_cues, |c| c == "hit")
        Err(_) => Bool.False
    }
}

# Oracle 12: Player invulnerability frames prevent double damage on consecutive hits
expect {
    m0 = { ..init(1), hp: 6, iframe: 0 }
    m1 = hurt_player(m0, 1, 2)
    m2 = hurt_player(m1, 1, 2)
    m1.hp == 5 and m1.iframe == 4 and m2.hp == 5
}

# Oracle 13: Shield blocks frontal projectile with zero damage and block cue
expect {
    p = { x: 10, y: 5, dx: -1, dy: 0, life: 5, kind: 0 }
    m0 = { ..init(1), px: 9, py: 5, dir: 1, shield_t: 3, hp: 6, projs: [p] }
    m1 = step_projectiles(m0)
    m1.hp == 6 and List.any(m1.audio_cues, |c| c == "block") and List.is_empty(m1.projs)
}

# Oracle 14: Shield does NOT block projectile from behind (side/rear hit deals damage)
expect {
    p = { x: 10, y: 5, dx: -1, dy: 0, life: 5, kind: 0 }
    m0 = { ..init(1), px: 9, py: 5, dir: 3, shield_t: 3, hp: 6, projs: [p] }
    m1 = step_projectiles(m0)
    m1.hp == 5 and List.any(m1.audio_cues, |c| c == "hurt")
}

# Oracle 15: Pressure switch permanently opens Barred Gate and increments secrets
expect {
    m0 = { ..init(1), room: 2, px: 11, py: 8 } # switch at (12,8), gate at (5,2)
    before = tile_at(m0, 5, 2)
    m1 = update(m0, 0, "d")
    before == 71 and tile_at(m1, 5, 2) == 46 and m1.secrets == 1 and List.any(m1.audio_cues, |c| c == "secret")
}

# Oracle 16: Locked door blocks without key, unlocks consuming 1 key when held
expect {
    m_nokey = { ..init(1), room: 4, px: 9, py: 2, keys: 0 } # locked door at (9,1)
    m_blocked = update(m_nokey, 0, "w")
    m_key = { ..m_nokey, keys: 1 }
    m_open = update(m_key, 0, "w")
    m_blocked.py == 2 and m_open.py == 1 and m_open.keys == 0 and tile_at(m_open, 10, 1) == 46 and List.any(m_open.audio_cues, |c| c == "door")
}

# Oracle 17: Bomb blasts cracked secret wall '%' in Whispering Forest
expect {
    m0 = { ..init(1), room: 1, px: 16, py: 3, dir: 0, bombs: 2 } # '%' at (16,2)
    m1 = update(m0, 0, "e")
    m2 = step_tick(step_tick(step_tick(m1)))
    m1.bombs == 1 and tile_at(m2, 16, 2) == 46 and m2.secrets == 1
}

# Oracle 18: Heart Container increases max_hp from 6 to 8 and heals fully
expect {
    m0 = { ..init(1), room: 1, px: 16, py: 2, hp: 3, max_hp: 6, cracked_open: [1] } # HC at (16,1)
    m1 = update(m0, 0, "w")
    m1.max_hp == 8 and m1.hp == 8 and m1.secrets == 1
}

# Oracle 19: Boomerang stuns enemies and fetches dynamic pickups
expect {
    e = { id: 10, kind: 0, x: 11, y: 5, hp: 2, max_hp: 2, dir: 3, cd: 2, stun: 0, tele: 0 }
    d = { id: 500, kind: 0, x: 11, y: 5, room: 1, value: 15 }
    m0 = { ..init(1), room: 1, px: 9, py: 5, dir: 1, enemies: [e], dyn_pickups: [d] }
    m1 = update(m0, 0, "b")
    m2 = step_tick(step_tick(m1))
    match List.first(m2.enemies) {
        Ok(en) => en.stun > 0 and m2.rupees == 15
        Err(_) => Bool.False
    }
}

# Oracle 20: Healing Shrine restores full HP in Village Shrine
expect {
    m0 = { ..init(1), room: 0, px: 9, py: 5, hp: 2, max_hp: 6 } # shrine at (9,4)
    m1 = update(m0, 0, "w")
    m1.hp == 6 and List.any(m1.audio_cues, |c| c == "pickup")
}

# Oracle 21: Charging Knight telegraphs when aligned then dashes toward player
expect {
    k = { id: 30, kind: 2, x: 10, y: 4, hp: 4, max_hp: 4, dir: 2, cd: 2, stun: 0, tele: 0 }
    m0 = { ..init(1), room: 3, px: 10, py: 8, enemies: [k] }
    out1 = step_knight(m0, k)
    out2 = step_knight(out1.model, out1.enemy)
    out1.enemy.tele == 1 and out2.enemy.tele == 0 and out2.enemy.y == 6
}

# Oracle 22: Ghost phases directly across water tiles toward player
expect {
    g = { id: 21, kind: 3, x: 5, y: 7, hp: 3, max_hp: 3, dir: 1, cd: 1, stun: 0, tele: 0 }
    m0 = { ..init(1), room: 2, px: 10, py: 7, enemies: [g] } # water at x=6..7, y=7
    out = step_ghost(m0, g)
    out.enemy.x == 6 and out.enemy.y == 7
}

# Oracle 23: Octo Spitter fires pebble projectile when aligned with player
expect {
    o = { id: 12, kind: 1, x: 15, y: 5, hp: 2, max_hp: 2, dir: 3, cd: 1, stun: 0, tele: 0 }
    m0 = { ..init(1), room: 1, px: 9, py: 5, enemies: [o] }
    out = step_octo(m0, o)
    List.len(out.model.projs) == 1 and List.any(out.model.audio_cues, |c| c == "fire")
}

# Oracle 24: Ember Warden Boss transitions to Phase 2 at <= 50% HP with roar cue
expect {
    w = { id: 70, kind: 4, x: 13, y: 5, hp: 7, max_hp: 12, dir: 3, cd: 2, stun: 0, tele: 0 }
    m0 = { ..init(1), room: 7, px: 12, py: 5, dir: 1, boss_hp: 7, boss_max_hp: 12, boss_phase: 1, enemies: [w] }
    m1 = update(m0, 0, " ") # deals 1 dmg -> 6/12 = 50%
    m1.boss_hp == 6 and m1.boss_phase == 2 and List.any(m1.audio_cues, |c| c == "boss_roar")
}

# Oracle 25: Defeating Ember Warden spawns Crown of Embers; picking it up wins and raises best_score
expect {
    w = { id: 70, kind: 4, x: 13, y: 5, hp: 1, max_hp: 12, dir: 3, cd: 2, stun: 0, tele: 0 }
    m0 = { ..init(1), room: 7, px: 12, py: 5, dir: 1, boss_hp: 1, boss_max_hp: 12, boss_phase: 2, enemies: [w] }
    m1 = update(m0, 0, " ")
    m2 = { ..m1, px: 10, py: 5 } # crown spawns at (11,5)
    m3 = update(m2, 0, "d")
    m1.boss_defeated == 1 and m1.crown_on == 1 and m3.phase == "won" and m3.best_score >= 1000 and List.any(m3.audio_cues, |c| c == "victory")
}

# Oracle 26: New Game+ after victory increments quest and preserves best_score
expect {
    w = { ..init(1), phase: "won", score: 1250, best_score: 1250, max_hp: 8 }
    ng = update(w, 0, "\r")
    ng.phase == "playing" and ng.quest == 2 and ng.room == 0 and ng.best_score == 1250 and ng.sword_dmg == 2 and ng.max_hp == 8
}

# Oracle 27: Pause stops time.tick subscription and halts simulation
expect {
    m0 = init(1)
    m1 = update(m0, 0, "p")
    m2 = update(m1, 0, "{\"cap\":\"time.tick\"}")
    m1.phase == "paused" and m2.ticks == 0 and (wants(m1) == "{}")
}

# Oracle 28: Help overlay opens with ?/h, stops tick wants, and renders help title
expect {
    m0 = init(1)
    m1 = update(m0, 0, "h")
    m2 = update(m1, 0, "?")
    m1.help_open == 1 and (wants(m1) == "{}") and Str.contains(view(m1), "EMBER QUEST - HELP") and m2.help_open == 0
}

# Oracle 29: Restart preserves best_score while resetting room, score, and HP
expect {
    m0 = { ..init(1), room: 5, score: 300, best_score: 850, hp: 2, keys: 2 }
    m1 = update(m0, 0, "r")
    m1.room == 0 and m1.score == 0 and m1.best_score == 850 and m1.hp == 6 and m1.keys == 0
}

# Oracle 30: Audio cues clear on the next update (no duplicate cue spam)
expect {
    m0 = init(1)
    m1 = update(m0, 0, " ")
    m2 = update(m1, 0, "{\"cap\":\"time.tick\"}")
    List.any(m1.audio_cues, |c| c == "slash") and List.is_empty(m2.audio_cues)
}

# Oracle 31: Snapshot/restore roundtrips state accurately and clamps tampered bounds
expect {
    m0 = { ..init(7), room: 4, px: 7, py: 5, hp: 5, max_hp: 8, rupees: 42, keys: 2, bombs: 6, score: 210, best_score: 500, switches: [2, 4] }
    m1 = restore(snapshot(m0))
    bad = restore("{\"v\":1,\"room\":99,\"px\":999,\"py\":-5,\"hp\":99,\"max_hp\":99,\"bombs\":999}")
    corrupt = restore("{not valid json")
    m1.room == 4 and m1.px == 7 and m1.py == 5 and m1.hp == 5 and m1.max_hp == 8 and m1.rupees == 42 and m1.keys == 2 and m1.best_score == 500 and list_has(m1.switches, 4)
        and bad.room == 7 and bad.px == 9 and bad.py == 6 and bad.max_hp == 12 and bad.hp == 12 and bad.bombs == 20
        and corrupt.room == 0 and corrupt.phase == "playing"
}

# Oracle 32: records JSON includes M2 music/mml/audio_cues/scene and app_result
expect {
    rec = records({ ..init(1), room: 7 })
    Str.contains(rec, "\"theme\":\"boss\"")
        and Str.contains(rec, "\"boss\":true")
        and Str.contains(rec, "\"mml\":")
        and Str.contains(rec, "\"audio_cues\":")
        and Str.contains(rec, "\"scene\":")
        and Str.contains(rec, "\"app_id\":\"ember-quest\"")
}

# Oracle 33: Losing all HP triggers game_over phase and cue
expect {
    m0 = { ..init(1), hp: 1, iframe: 0 }
    m1 = hurt_player(m0, 1, 2)
    m1.hp == 0 and m1.phase == "lost" and List.any(m1.audio_cues, |c| c == "game_over")
}

# Oracle 34: Direct "help", "reset", and "restart" command strings work cleanly
expect {
    m0 = { ..init(1), room: 3, score: 150, best_score: 400 }
    mh = update(m0, 0, "help")
    mr = update(mh, 0, "reset")
    ms = update(m0, 0, "restart")
    mh.help_open == 1 and mr.room == 0 and mr.score == 0 and mr.best_score == 400 and ms.room == 0 and ms.best_score == 400
}

# Oracle 35: Adaptive MML switches across overworld, dungeon, boss, and victory
expect {
    ow = active_track_name({ ..init(1), room: 0 })
    dg = active_track_name({ ..init(1), room: 4 })
    bs = active_track_name({ ..init(1), room: 7, boss_defeated: 0 })
    vc = active_track_name({ ..init(1), phase: "won" })
    ow == "overworld" and dg == "dungeon" and bs == "boss" and vc == "victory"
}

# Oracle 36: Overflow-safe restore() handles U64/I64 boundary & 30-digit integers cleanly
expect {
    r_u64max = restore("{\"v\":1,\"rng\":18446744073709551615,\"score\":18446744073709551615,\"room\":18446744073709551615,\"switches\":[18446744073709551615]}")
    r_u64over = restore("{\"v\":1,\"rng\":18446744073709551616,\"room\":18446744073709551616}")
    r_i64max_p1 = restore("{\"v\":1,\"score\":9223372036854775808}")
    r_i64min = restore("{\"v\":1,\"score\":-9223372036854775808,\"switches\":[-9223372036854775808],\"enemies\":[[-9223372036854775808,0,5,5,2,2,0,1,0,0]]}")
    r_i64min_m1 = restore("{\"v\":1,\"score\":-9223372036854775809}")
    r_huge = restore("{\"v\":1,\"rng\":999999999999999999999999999999,\"score\":999999999999999999999999999999,\"hp\":-999999999999999999999999999999}")
    r_ver_over = restore("{\"v\":18446744073709551615}")
    enemy_id_ok = match List.first(r_i64min.enemies) {
        Ok(e) => e.id == -9223372036854775808
        Err(_) => Bool.False
    }
    r_u64max.rng == 18446744073709551615 and r_u64max.score == 0 and r_u64max.room == 0 and List.is_empty(r_u64max.switches)
        and r_u64over.rng == (init(0)).rng and r_u64over.room == 0
        and r_i64max_p1.score == 0
        and r_i64min.score == 0 and list_has(r_i64min.switches, -9223372036854775808) and enemy_id_ok
        and r_i64min_m1.score == 0
        and r_huge.rng == (init(0)).rng and r_huge.score == 0 and r_huge.hp == 6
        and r_ver_over.room == 0 and r_ver_over.phase == "playing"
}

# Oracle 37: Single bomb deals at most 4 dmg per enemy (no multi-hit) and knocks radially away from bomb
expect {
    boss_e = { id: 70, kind: 4, x: 11, y: 5, hp: 12, max_hp: 12, dir: 3, cd: 20, stun: 5, tele: 0 }
    me0 = { ..init(1), room: 7, px: 11, py: 5, dir: 1, iframe: 10, bombs: 4, boss_hp: 12, boss_max_hp: 12, enemies: [boss_e] }
    me1 = update(me0, 0, "e")
    me2 = step_tick(step_tick(step_tick(me1)))
    boss_east_ok = match List.first(me2.enemies) {
        Ok(b) => b.hp == 8 and b.x == 10 and b.y == 5
        Err(_) => Bool.False
    }
    boss_s = { id: 70, kind: 4, x: 12, y: 5, hp: 12, max_hp: 12, dir: 3, cd: 20, stun: 5, tele: 0 }
    ms0 = { ..init(1), room: 7, px: 12, py: 4, dir: 2, iframe: 10, bombs: 4, boss_hp: 12, boss_max_hp: 12, enemies: [boss_s] }
    ms1 = update(ms0, 0, "e")
    ms2 = step_tick(step_tick(step_tick(ms1)))
    boss_south_ok = match List.first(ms2.enemies) {
        Ok(b) => b.hp == 8 and b.x == 12 and b.y == 6
        Err(_) => Bool.False
    }
    knight_q2 = { id: 50, kind: 2, x: 10, y: 5, hp: 5, max_hp: 5, dir: 3, cd: 20, stun: 5, tele: 0 }
    mk0 = { ..init(1), room: 5, px: 10, py: 5, dir: 1, iframe: 10, bombs: 4, enemies: [knight_q2] }
    mk1 = update(mk0, 0, "e")
    mk2 = step_tick(step_tick(step_tick(mk1)))
    knight_ok = match List.first(mk2.enemies) {
        Ok(k) => k.hp == 1 and k.x == 9 and k.y == 5
        Err(_) => Bool.False
    }
    boss_east_ok and me2.boss_hp == 8 and me2.boss_phase == 1 and me2.boss_defeated == 0
        and boss_south_ok and ms2.boss_hp == 8 and ms2.boss_phase == 1 and ms2.boss_defeated == 0
        and knight_ok
}

# Oracle 38: records.music.theme always emits a valid community/audio.mjs MUSIC_THEMES value
expect {
    valid = ["harbor", "arcade", "cavern", "parlor", "synthwave", "tactics", "boss", "retro8bit"]
    t_ow = active_music_theme({ ..init(1), room: 0 })
    t_dg = active_music_theme({ ..init(1), room: 4 })
    t_bs = active_music_theme({ ..init(1), room: 7, boss_defeated: 0 })
    t_vc = active_music_theme({ ..init(1), phase: "won" })
    List.any(valid, |v| v == t_ow)
        and List.any(valid, |v| v == t_dg)
        and List.any(valid, |v| v == t_bs)
        and List.any(valid, |v| v == t_vc)
}

# Oracle 39: Pause/help symmetry and r/Enter ignored while help overlay is open
expect {
    m0 = { ..init(1), room: 4, score: 500, best_score: 500 }
    mp = update(m0, 0, "p")
    mph = update(mp, 0, "h")
    mphp = update(mph, 0, "p")
    mh = update(m0, 0, "h")
    mhr = update(mh, 0, "r")
    mw = { ..init(1), phase: "won", help_open: 1, quest: 1, score: 1000, best_score: 1000 }
    mwr = update(mw, 0, "r")
    mwe = update(mw, 0, "\r")
    mphp.phase == "playing" and mphp.help_open == 0 and Str.contains(wants(mphp), "time.tick:300")
        and mhr.room == 4 and mhr.score == 500 and mhr.help_open == 1
        and mwr.phase == "won" and mwr.quest == 1
        and mwe.phase == "won" and mwe.quest == 1
}

# Oracle 40: restore() normalizes hp==0 playing to lost and resets solid-tile spawns to (9,6)
expect {
    z = restore("{\"v\":1,\"phase\":\"playing\",\"hp\":0,\"max_hp\":6}")
    water = restore("{\"v\":1,\"room\":2,\"px\":6,\"py\":6}")
    gate_open = restore("{\"v\":1,\"room\":2,\"px\":5,\"py\":2,\"switches\":[2]}")
    z.phase == "lost" and z.hp == 0 and (wants(z) == "{}")
        and water.room == 2 and water.px == 9 and water.py == 6
        and gate_open.room == 2 and gate_open.px == 5 and gate_open.py == 2
}

# Oracle 41: Cross-room bomb detonation clears bomb without cue or blast bleed into new room
expect {
    m0 = { ..init(1), room: 0, px: 17, py: 5, dir: 1, bombs: 4 }
    m1 = update(m0, 0, "e")
    m2 = update(update(m1, 0, "d"), 0, "d")
    m3 = step_tick(step_tick(step_tick(m2)))
    m2.room == 1 and m3.room == 1 and m3.bomb.on == 0 and m3.blast_t == 0
        and Bool.not(List.any(m3.audio_cues, |c| c == "bomb"))
        and Bool.not(Str.contains(view(m3), "***"))
}

# Oracle 42: Word/capital/[button] commands canonicalise to single keys (no
# letter-by-letter parsing: "slash" must not move down/left or open help,
# "HELP" must not drop a bomb or pause); restart/next after a win is Quest+1
expect {
    m0 = init(1)
    ms = update(m0, 0, "SLASH")
    mb = update(m0, 0, "[Bomb]")
    mp = update(m0, 0, "Pause")
    mh = update(m0, 0, "HELP")
    me = update(m0, 0, "East")
    mw = { ..init(1), phase: "won", quest: 1, score: 900, best_score: 900 }
    mn = update(mw, 0, "next")
    mr = update(mw, 0, "restart")
    ms.slash_t == 2 and ms.px == 9 and ms.py == 6 and ms.help_open == 0
        and mb.bombs == 3 and mb.boom.on == 0
        and mp.phase == "paused" and mp.bombs == 4
        and mh.help_open == 1 and mh.phase == "playing" and mh.bombs == 4
        and me.px == 10 and me.py == 6
        and mn.phase == "playing" and mn.quest == 2 and mn.score == 900
        and mr.phase == "playing" and mr.quest == 2 and mr.score == 900
}

# Oracle 43: Crown survives leaving and re-entering the Sanctum (no win
# softlock), and a legacy snapshot with crown_on=1 restores the Crown pickup
expect {
    crown = { id: 9999, kind: 6, x: 11, y: 5, room: 7, value: 1 }
    m0 = { ..init(1), room: 7, px: 1, py: 5, boss_defeated: 1, crown_on: 1, unlocked_doors: [6], dyn_pickups: [crown], enemies: [] }
    m1 = update(m0, 0, "left")
    m2 = update(m1, 0, "right")
    m3 = update({ ..m2, px: 10, py: 5 }, 0, "right")
    legacy = restore("{\"v\":1,\"room\":7,\"px\":9,\"py\":6,\"boss_defeated\":1,\"crown_on\":1,\"enemies\":[]}")
    m1.room == 6 and m2.room == 7
        and List.any(m2.dyn_pickups, |p| p.kind == 6)
        and m3.phase == "won"
        and List.any(legacy.dyn_pickups, |p| p.kind == 6)
}

# Oracle 44: Bomb blast is DANGER to the player too -- staying in the 3x3
# costs 1 HP with a warning banner; retreating during the fuse is safe
expect {
    m0 = { ..init(1), px: 9, py: 6, dir: 1, bombs: 2, enemies: [] }
    lit = update(m0, 0, "bomb")
    stayed = step_tick(step_tick(step_tick(lit)))
    fled = step_tick(step_tick(step_tick(update(update(lit, 0, "left"), 0, "left"))))
    lit.bomb.on == 1 and Str.contains(lit.banner, "DANGER")
        and stayed.hp == 5 and Str.contains(stayed.banner, "DANGER")
        and fled.hp == 6
}

# Oracle 45: Declared [button] row, goal hint, and DANGER warning render in
# view text; records carries hint + danger for text surfaces
expect {
    v = view({ ..init(1), banner_t: 0 })
    v_low = view({ ..init(1), banner_t: 0, hp: 2 })
    rec = records({ ..init(1), hp: 2 })
    Str.contains(v, "[Up][Down][Left][Right][Slash][Bomb]")
        and Str.contains(v, "[Shield][Boom][Pause][Help][Restart]")
        and Str.contains(v, "Goal: east/north")
        and Str.contains(v_low, "DANGER: low HP")
        and Str.contains(rec, "\"hint\":")
        and Str.contains(rec, "\"danger\":true")
}

# Oracle 46: Win played to completion with word commands only -- slash the
# 1-HP Warden, walk east onto the Crown, then "next" starts Quest+1
expect {
    w = { id: 70, kind: 4, x: 13, y: 5, hp: 1, max_hp: 12, dir: 3, cd: 2, stun: 0, tele: 0 }
    m0 = { ..init(1), room: 7, px: 12, py: 5, dir: 1, boss_hp: 1, boss_max_hp: 12, boss_phase: 2, enemies: [w] }
    m1 = update(m0, 0, "slash")
    m2 = update({ ..m1, px: 10, py: 5 }, 0, "right")
    m3 = update(m2, 0, "next")
    m1.boss_defeated == 1 and m1.crown_on == 1
        and m2.phase == "won" and m2.best_score >= 1000
        and m3.phase == "playing" and m3.quest == 2 and m3.room == 0 and m3.score == m2.score
}

# Oracle 47: Lose played to completion -- contact damage at 1 HP ends the
# run, then the "restart" word retries Quest 1 keeping best_score
expect {
    s = { id: 10, kind: 0, x: 9, y: 6, hp: 2, max_hp: 2, dir: 3, cd: 5, stun: 0, tele: 0 }
    m0 = { ..init(1), hp: 1, iframe: 0, score: 300, best_score: 850, enemies: [s] }
    m1 = update(m0, 0, "tick")
    m2 = update(m1, 0, "restart")
    m1.hp == 0 and m1.phase == "lost" and List.any(m1.audio_cues, |c| c == "game_over")
        and m2.phase == "playing" and m2.quest == 1 and m2.room == 0
        and m2.hp == 6 and m2.score == 0 and m2.best_score == 850
}

# OptionalCap runtime refusal degrades cleanly: refused cap is dropped from wants and app keeps working.
expect {
    base = init(1)
    refused = update(base, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    after_help = update(refused, 1, "help")
    granted = update(refused, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":true}")
    OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and !Str.contains(wants(refused), "time.tick")
        and view(refused) != ""
        and view(after_help) != ""
        and !OptionalCap.is_refused(granted.refused_caps, "time.tick")
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
