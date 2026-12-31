import daily.Daily
import replay.Overlay
import json.JsonText
import lib.RocText
import primitives.OptionalCap

## Daily Lexicon — daily seeded five-letter word & trivia sprint.
## Wraps id-daily-lexicon (duplicate-aware G/Y/. grading, daily state, replay
## verification) and id-replay-overlay (simultaneous multi-attempt ghost
## timeline, failure markers, playback controls, and canonical JSON export).

PuzzleMode : [DailyMode, SprintMode]

RoundStatus : [Playing, Won, Lost]

WordEntry : {
    word : Str,
    category : Str,
    difficulty : Str,
    clue : Str,
    fact : Str,
}

GradedRow : {
    guess : Str,
    marks : List(Daily.Mark),
    marks_str : Str,
    exact_count : U64,
    present_count : U64,
}

Model : {
    seed : U64,
    day : U64,
    mode : PuzzleMode,
    sprint_index : U64,
    round : U64,
    answer : Str,
    daily_state : Daily.State,
    rows : List(GradedRow),
    status : RoundStatus,
    hard_mode : Bool,
    clue_revealed : Bool,
    clues_used : U64,
    games_played : U64,
    games_won : U64,
    games_lost : U64,
    current_streak : U64,
    max_streak : U64,
    dist : List(U64),
    round_score : U64,
    total_score : U64,
    undos_used : U64,
    loss_streak : U64,
    recent_scores : List(U64),
    quarter_wins : U64,
    quarter_losses : U64,
    quarters_cleared : U64,
    quarters_failed : U64,
    banked_answers : List(Str),
    archived : Bool,
    timeline : Overlay.Timeline,
    replay_ctrl : Overlay.Control,
    replay_filter : Overlay.Filter,
    command_log : List(Str),
    notice : Str,
    inspect : Str,
}

Game := {}.{
    State : Model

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

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = { init: stdio_init, update: stdio_update, view: stdio_view }
}

# ---------------------------------------------------------------------------
# Constants
# ---------------------------------------------------------------------------

max_seed : U64
max_seed = 1000000

max_guesses : U64
max_guesses = 6

max_command_log : U64
max_command_log = 240

max_overlay_attempts : U64
max_overlay_attempts = 32

max_line_width : U64
max_line_width = 78

wins_to_clear : U64
wins_to_clear = 5

losses_to_fail_quarter : U64
losses_to_fail_quarter = 3

max_undos_per_round : U64
max_undos_per_round = 1

undo_penalty : U64
undo_penalty = 50

# ---------------------------------------------------------------------------
# Curated Word Pool (96 entries: 0..31 match Daily.solution(0..31) exactly)
# ---------------------------------------------------------------------------

word_bank : List(WordEntry)
word_bank = [
    # 0..31: Exact Daily.roc bank with trivia clues and short facts
    { word: "amber", category: "Nature", difficulty: "easy", clue: "Fossilized tree resin prized for warm golden jewelry.", fact: "Amber can preserve insects and pollen for tens of millions of years." },
    { word: "apart", category: "Usage", difficulty: "easy", clue: "Separated in space or time; also means into pieces.", fact: "Notice the repeated A: a classic test of duplicate-letter scoring." },
    { word: "basil", category: "Culinary", difficulty: "easy", clue: "Fragrant green herb at the heart of Genovese pesto.", fact: "Sweet basil belongs to the mint family, Lamiaceae." },
    { word: "birch", category: "Nature", difficulty: "easy", clue: "Deciduous tree famous for pale, peeling papery bark.", fact: "Birch bark is waterproof and was historically used for canoes." },
    { word: "brisk", category: "Weather", difficulty: "easy", clue: "Energetically quick, or describing crisp cool air.", fact: "Originally tied to quick motion in 16th-century English." },
    { word: "charm", category: "Culture", difficulty: "easy", clue: "A small trinket on a bracelet, or a quark flavor.", fact: "The charm quark was predicted in 1970 and discovered in 1974." },
    { word: "coral", category: "Marine", difficulty: "easy", clue: "Reef-building marine colony sharing a name with pink-red.", fact: "Stony corals secrete calcium carbonate skeletons over centuries." },
    { word: "crane", category: "Avian", difficulty: "easy", clue: "Tall wading bird and a towering construction machine.", fact: "Popularized as a strong opening word in five-letter word games." },
    { word: "daisy", category: "Botany", difficulty: "easy", clue: "White-rayed meadow flower with a bright yellow disk.", fact: "Its name comes from Old English daeges eage, meaning day's eye." },
    { word: "drape", category: "Craft", difficulty: "easy", clue: "To hang cloth loosely in folds, as by a window.", fact: "Tailors also speak of a fabric's drape to describe how it falls." },
    { word: "ember", category: "Element", difficulty: "easy", clue: "A glowing coal lingering after a campfire dies down.", fact: "Watch the twin E's; embers stay hot long after flames vanish." },
    { word: "fable", category: "Literary", difficulty: "easy", clue: "Short moral tale often starring clever talking animals.", fact: "Aesop's fables have been retold for over 2,500 years." },
    { word: "fiber", category: "Science", difficulty: "easy", clue: "Threadlike strand in textiles, diets, or glass optics.", fact: "Optical fibers guide light pulses via total internal reflection." },
    { word: "flint", category: "Geology", difficulty: "easy", clue: "Hard silica rock struck with steel to throw sparks.", fact: "Prehistoric toolmakers knapped flint to form razor-sharp blades." },
    { word: "gleam", category: "Light", difficulty: "easy", clue: "A soft, brief flash of reflected brightness or shine.", fact: "Shares a Germanic root with glimmer and glow." },
    { word: "grain", category: "Agrarian", difficulty: "easy", clue: "Harvested cereal seed, or the directional pattern in wood.", fact: "A troy grain was historically based on one barleycorn's weight." },
    { word: "hatch", category: "Design", difficulty: "easy", clue: "Deck opening on a ship, or emerging from an egg.", fact: "Cross-hatching uses intersecting lines to shade ink drawings." },
    { word: "ivory", category: "History", difficulty: "easy", clue: "Cream-white shade named for traditional piano keys.", fact: "Modern concert keys use durable polymers instead of tusk." },
    { word: "lemon", category: "Culinary", difficulty: "easy", clue: "Bright yellow citrus rich in tart citric acid.", fact: "Eighteenth-century sailors used citrus juice to prevent scurvy." },
    { word: "lilac", category: "Botany", difficulty: "easy", clue: "Scented spring shrub with clusters of pale violet blooms.", fact: "Contains two L's; its name traces back to Persian nilak." },
    { word: "maple", category: "Nature", difficulty: "easy", clue: "Autumn tree celebrated for winged seeds and sweet sap.", fact: "It takes about 40 gallons of sap to boil down 1 gallon of syrup." },
    { word: "oasis", category: "Geography", difficulty: "easy", clue: "Fertile green spring sheltering life inside a desert.", fact: "Features twin S's and traces to an ancient Egyptian word." },
    { word: "ocean", category: "Marine", difficulty: "easy", clue: "Vast continuous salt-water basin covering Earth's crust.", fact: "Earth's oceans hold roughly 97 percent of all planetary water." },
    { word: "pearl", category: "Marine", difficulty: "easy", clue: "Iridescent gem formed from concentric layers of nacre.", fact: "Unlike mined gems, pearls are produced by living mollusks." },
    { word: "piano", category: "Music", difficulty: "easy", clue: "Hammer-struck keyboard instrument with 88 standard keys.", fact: "Short for pianoforte, Italian for soft-loud." },
    { word: "plume", category: "Avian", difficulty: "easy", clue: "An ornamental feather, or a rising column of smoke.", fact: "Volcanic ash plumes can climb higher than cruising airliners." },
    { word: "quilt", category: "Craft", difficulty: "easy", clue: "Layered, stitched bedcover often sewn in geometric blocks.", fact: "Quilting binds top cloth, warm batting, and backing together." },
    { word: "river", category: "Geography", difficulty: "easy", clue: "Flowing freshwater channel winding toward lake or sea.", fact: "Twin R letters prompt players to watch left-to-right grading." },
    { word: "slate", category: "Geology", difficulty: "easy", clue: "Fine-grained metamorphic rock split for roofs and boards.", fact: "Also a classic favorite word-game starter alongside crane." },
    { word: "stone", category: "Geology", difficulty: "easy", clue: "Solid mineral mass, or a British unit of 14 pounds.", fact: "Ancient builders shaped stone arches without needing mortar." },
    { word: "tulip", category: "Botany", difficulty: "easy", clue: "Cup-shaped spring bulb once driving a Dutch craze.", fact: "Tulip mania peaked in the Dutch Republic around 1637." },
    { word: "woven", category: "Craft", difficulty: "easy", clue: "Interlaced from warp and weft threads on a loom.", fact: "Looms were early programmable machines via Jacquard punch cards." },
    # 32..95: Extended curated pool (64 words with trivia & duplicate-letter drills)
    { word: "abbey", category: "History", difficulty: "med", clue: "Monastic complex of buildings headed by an abbot.", fact: "Westminster Abbey has hosted English coronations since 1066." },
    { word: "acorn", category: "Nature", difficulty: "easy", clue: "Nut with a textured cupule produced by oak trees.", fact: "A single mature oak can drop thousands of acorns in a mast year." },
    { word: "agate", category: "Geology", difficulty: "med", clue: "Banded chalcedony quartz found inside volcanic cavities.", fact: "Every agate slice reveals a unique concentric mineral history." },
    { word: "alley", category: "Urban", difficulty: "med", clue: "Narrow rear lane, or the polished track for bowling.", fact: "Skittle alleys evolved into ten-pin lanes in the 19th century." },
    { word: "alloy", category: "Science", difficulty: "med", clue: "Metallic blend such as bronze or stainless steel.", fact: "Bronze mixes copper with tin to gain strength and lower melting." },
    { word: "anvil", category: "Craft", difficulty: "easy", clue: "Heavy iron block where blacksmiths hammer hot steel.", fact: "The ear's middle bone, incus, is Latin for anvil." },
    { word: "apple", category: "Culinary", difficulty: "easy", clue: "Crisp orchard fruit whose seeds contain a mild toxin.", fact: "Over 7,500 apple cultivars are grown worldwide." },
    { word: "array", category: "Computing", difficulty: "med", clue: "Contiguous indexed sequence of elements in memory.", fact: "O(1) random access makes arrays a cornerstone data structure." },
    { word: "arrow", category: "History", difficulty: "easy", clue: "Fletched projectile launched from a bow or road sign.", fact: "Balanced feathers spin an arrow in flight for stability." },
    { word: "aspen", category: "Nature", difficulty: "easy", clue: "Highland tree whose leaves tremble in light breezes.", fact: "One clonal quaking aspen colony can share a single root system." },
    { word: "atlas", category: "Geography", difficulty: "easy", clue: "Bound collection of maps, named for a mythic Titan.", fact: "Gerardus Mercator popularized the title in 1595." },
    { word: "attic", category: "Home", difficulty: "med", clue: "Topmost room tucked directly beneath a pitched roof.", fact: "Originally referenced classical architecture of Attica, Greece." },
    { word: "azure", category: "Color", difficulty: "med", clue: "Clear sky-blue hue associated with lapis lazuli.", fact: "Travels through Old French and Arabic from Persian lazhward." },
    { word: "badge", category: "Culture", difficulty: "easy", clue: "Emblem worn to signal rank, club, or achievement.", fact: "Scouting merit badges inspired modern software achievements." },
    { word: "berry", category: "Botany", difficulty: "med", clue: "Small fleshy fruit; botanically includes bananas.", fact: "Strawberries are not true berries, whereas grapes and kiwis are." },
    { word: "bison", category: "Wildlife", difficulty: "easy", clue: "Shaggy largest land mammal in North America.", fact: "Bison can sprint past 30 miles per hour despite huge bulk." },
    { word: "bloom", category: "Botany", difficulty: "med", clue: "An opened flower, or a powdery wax on ripe plums.", fact: "Algal blooms can turn coastal waters vivid green or crimson." },
    { word: "briar", category: "Botany", difficulty: "med", clue: "Prickly woody shrub often forming dense thickets.", fact: "Briar root from Mediterranean heath is carved into pipes." },
    { word: "brook", category: "Geography", difficulty: "med", clue: "A small clear stream rippling over pebbles.", fact: "In Old English, broc meant a marshy stream or watercourse." },
    { word: "broom", category: "Home", difficulty: "med", clue: "Long-handled brush, or a yellow-flowering shrub.", fact: "Named after the brushy broom plant traditionally bound into heads." },
    { word: "cacao", category: "Culinary", difficulty: "hard", clue: "Tropical tree pod fermented to make chocolate.", fact: "Double C and double A make this a notorious duplicate puzzle." },
    { word: "canoe", category: "Travel", difficulty: "easy", clue: "Narrow open boat propelled with single-blade paddles.", fact: "The word entered Europe from Caribbean Taíno canoa." },
    { word: "cedar", category: "Nature", difficulty: "easy", clue: "Aromatic evergreen whose oils naturally deter moths.", fact: "Ancient Phoenicians prized Lebanon cedar for sturdy ships." },
    { word: "chalk", category: "Geology", difficulty: "easy", clue: "Soft white limestone formed by microscopic plankton.", fact: "The White Cliffs of Dover grew from Cretaceous coccoliths." },
    { word: "chess", category: "Games", difficulty: "med", clue: "64-square strategy game decided by checkmate.", fact: "The first four half-moves alone have over 318 billion positions." },
    { word: "chill", category: "Weather", difficulty: "med", clue: "Moderate bracing cold, or to cool before serving.", fact: "Wind chill describes faster heat loss, not a lower thermometer." },
    { word: "civic", category: "Wordplay", difficulty: "hard", clue: "Palindrome relating to a city or its citizens.", fact: "Reads identically forward and backward with twin C's and I's." },
    { word: "cliff", category: "Geography", difficulty: "med", clue: "Steep vertical rock face shaped by sea or ice.", fact: "Double F ends a compact consonant cluster common in English." },
    { word: "cocoa", category: "Culinary", difficulty: "hard", clue: "Powdered roasted seed base of hot chocolate drinks.", fact: "Swaps vowel order relative to cacao while keeping twin C and O." },
    { word: "comet", category: "Space", difficulty: "easy", clue: "Icy wanderer growing a glowing tail near the Sun.", fact: "Solar wind always pushes a comet's ion tail away from the Sun." },
    { word: "crown", category: "History", difficulty: "easy", clue: "Ceremonial circlet, or the visible top of a tooth.", fact: "A tree's crown is the full spread of its upper branches." },
    { word: "crypt", category: "History", difficulty: "med", clue: "Stone vault beneath a church, or a hidden chamber.", fact: "Rooted in Greek kryptos, meaning hidden, just like crypto." },
    { word: "delta", category: "Geography", difficulty: "easy", clue: "Fan-shaped river mouth named for a Greek letter.", fact: "Herodotus named the Nile delta for its triangular shape." },
    { word: "drift", category: "Weather", difficulty: "easy", clue: "Piled snowbank, or slow movement with a current.", fact: "Continental drift was later unified under plate tectonics." },
    { word: "eager", category: "Usage", difficulty: "med", clue: "Keen and impatiently enthusiastic to begin.", fact: "In computing, eager evaluation computes values immediately." },
    { word: "eerie", category: "Wordplay", difficulty: "hard", clue: "Strangely unsettling; four of five letters are vowels.", fact: "Triple E makes it one of the sharpest duplicate-letter tests." },
    { word: "epoch", category: "Computing", difficulty: "med", clue: "Reference instant from which timestamps are counted.", fact: "Unix time counts seconds since January 1, 1970 UTC." },
    { word: "ferry", category: "Travel", difficulty: "med", clue: "Flat-ended vessel carrying commuters across water.", fact: "Shares its root with the verb to fare, meaning to travel." },
    { word: "fjord", category: "Geography", difficulty: "hard", clue: "Deep narrow sea inlet carved by ancient glaciers.", fact: "Norway's Sognefjord plunges over 1,300 meters deep." },
    { word: "flora", category: "Botany", difficulty: "easy", clue: "Collective plant life of a region or geological era.", fact: "Paired with fauna to catalog an ecosystem's living kingdoms." },
    { word: "fluff", category: "Wordplay", difficulty: "hard", clue: "Soft downy tufts; packs three F's into five letters.", fact: "Great stress test for multiset duplicate-letter feedback." },
    { word: "forge", category: "Craft", difficulty: "easy", clue: "Hot hearth where metal is heated and shaped.", fact: "Also means creating a counterfeit signature or document." },
    { word: "frost", category: "Weather", difficulty: "easy", clue: "Delicate ice crystals deposited on chilled surfaces.", fact: "Forms directly from water vapor without turning liquid first." },
    { word: "geese", category: "Avian", difficulty: "med", clue: "Plural of a migratory honking waterfowl.", fact: "They fly in V-formations to surf each leader's updraft." },
    { word: "glass", category: "Science", difficulty: "med", clue: "Amorphous solid melted mainly from silica sand.", fact: "Its atoms lack the rigid lattice found in crystalline quartz." },
    { word: "glyph", category: "Computing", difficulty: "hard", clue: "Carved symbol or rendered shape of a character.", fact: "One of the longest common English words without A, E, I, O, U." },
    { word: "goose", category: "Avian", difficulty: "med", clue: "Singular waterfowl with a loud honking call.", fact: "Its plural, geese, is a classic Germanic vowel-mutation pair." },
    { word: "grove", category: "Nature", difficulty: "easy", clue: "Small cultivated stand of trees without thick brush.", fact: "Citrus groves thrive in sunny, frost-free coastal valleys." },
    { word: "hazel", category: "Botany", difficulty: "easy", clue: "Shrub yielding round nuts, or a greenish-brown eye.", fact: "Hazelnuts are a key ingredient in gianduja and praline." },
    { word: "heron", category: "Avian", difficulty: "easy", clue: "Long-legged wading bird that flies with neck tucked.", fact: "Unlike cranes, herons fold their necks into an S in flight." },
    { word: "igloo", category: "Culture", difficulty: "med", clue: "Domed shelter cut from compacted windblown snow.", fact: "Trapped air inside snow bricks acts as strong insulation." },
    { word: "kayak", category: "Wordplay", difficulty: "hard", clue: "Double-bladed paddled craft spelled the same reversed.", fact: "Twin K's and twin A's create a famous symmetric palindrome." },
    { word: "koala", category: "Wildlife", difficulty: "easy", clue: "Arboreal Australian marsupial feeding on eucalyptus.", fact: "Koalas sleep up to 18-20 hours daily to conserve energy." },
    { word: "level", category: "Wordplay", difficulty: "med", clue: "Carpenter's bubble tool, and a neat palindrome.", fact: "Both L and E appear twice symmetrically around V." },
    { word: "linen", category: "Craft", difficulty: "med", clue: "Cool breathable textile woven from flax fibers.", fact: "Ancient Egyptian linen wrappings survived thousands of years." },
    { word: "llama", category: "Wildlife", difficulty: "hard", clue: "Andean camelid pack animal starting with double L.", fact: "Hums softly to communicate and is closely tied to alpacas." },
    { word: "lotus", category: "Botany", difficulty: "easy", clue: "Aquatic bloom whose waxy leaves repel muddy water.", fact: "The self-cleaning lotus effect inspired water-repellent glass." },
    { word: "lunar", category: "Space", difficulty: "easy", clue: "Pertaining to Earth's natural cratered satellite.", fact: "A lunar month (new moon to new moon) averages 29.53 days." },
    { word: "mimic", category: "Wordplay", difficulty: "hard", clue: "To imitate closely, packing two M's and two I's.", fact: "Some octopuses mimic flatfish and lionfish to evade predators." },
    { word: "moose", category: "Wildlife", difficulty: "med", clue: "Largest member of the deer family, with palmate antlers.", fact: "Its name comes from Algonquian for twig-eater." },
    { word: "otter", category: "Wildlife", difficulty: "med", clue: "Playful aquatic mammal famed for cracking shells.", fact: "Sea otters have the densest fur coat of any mammal." },
    { word: "radar", category: "Wordplay", difficulty: "med", clue: "Echo-ranging acronym spelled the same both ways.", fact: "Radio Detection And Ranging helped transform aviation safety." },
    { word: "rotor", category: "Wordplay", difficulty: "med", clue: "Spinning hub of blades; palindrome with twin R and O.", fact: "Helicopters tilt their main rotor disk to steer in flight." },
    { word: "waltz", category: "Music", difficulty: "easy", clue: "Graceful ballroom dance counted in 3/4 time.", fact: "Uses Z and W, making it handy for testing rare consonants." },
]

fallback_entry : WordEntry
fallback_entry = {
    word: "amber",
    category: "Nature",
    difficulty: "easy",
    clue: "Fossilized tree resin prized for warm golden jewelry.",
    fact: "Amber can preserve insects and pollen for tens of millions of years.",
}

lookup_entry_by_word : Str -> WordEntry
lookup_entry_by_word = |word| {
    List.fold_until(word_bank, fallback_entry, |_acc, e| {
        if e.word == word { Break(e) } else { Continue(fallback_entry) }
    })
}

entry_at : U64 -> WordEntry
entry_at = |idx| {
    safe = idx % List.len(word_bank)
    List.get(word_bank, safe) ?? fallback_entry
}

# ---------------------------------------------------------------------------
# Initialization
# ---------------------------------------------------------------------------

init : U64 -> Model
init = |seed| {
    clean_seed = seed % max_seed
    day = clean_seed % 32
    answer = Daily.solution(day)
    {
        seed: clean_seed,
        day,
        mode: DailyMode,
        sprint_index: day,
        round: 1,
        answer,
        daily_state: Daily.start(day),
        rows: [],
        status: Playing,
        hard_mode: Bool.False,
        clue_revealed: Bool.False,
        clues_used: 0,
        games_played: 0,
        games_won: 0,
        games_lost: 0,
        current_streak: 0,
        max_streak: 0,
        dist: [0, 0, 0, 0, 0, 0],
        round_score: 0,
        total_score: 0,
        undos_used: 0,
        loss_streak: 0,
        recent_scores: [],
        quarter_wins: 0,
        quarter_losses: 0,
        quarters_cleared: 0,
        quarters_failed: 0,
        banked_answers: [],
        archived: Bool.False,
        timeline: Overlay.empty_with_cap(max_overlay_attempts),
        replay_ctrl: Overlay.control_init,
        replay_filter: All,
        command_log: [],
        notice: "Daily #${day.to_str()} ready! GOAL: 5 wins before 3 losses clears the quarter. Guess a 5-letter word.",
        inspect: "",
    }
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# ---------------------------------------------------------------------------
# String & Helper Utilities
# ---------------------------------------------------------------------------

ascii_upper : Str -> Str
ascii_upper = |s| {
    bytes = List.map(Str.to_utf8(s), |b| if b >= 97 and b <= 122 { b - 32 } else { b })
    match Str.from_utf8(bytes) {
        Ok(out) => out
        Err(_) => s
    }
}

sanitize_cmd : Str -> Str
sanitize_cmd = |raw| {
    bytes = List.keep_if(Str.to_utf8(RocText.lowercase(Str.trim(raw))), |b| b != 58 and b != 59 and b != 10 and b != 13)
    match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }
}

record_cmd : Model, Str -> Model
record_cmd = |m, raw_cmd| {
    clean = sanitize_cmd(raw_cmd)
    if clean == "" or List.len(m.command_log) >= max_command_log {
        m
    } else {
        { ..m, command_log: List.append(m.command_log, clean) }
    }
}

parse_i64_token : Str -> Try(I64, [Invalid])
parse_i64_token = |raw| {
    if raw == "" {
        Err(Invalid)
    } else if Str.starts_with(raw, "-") {
        rest = match Str.from_utf8(List.drop_first(Str.to_utf8(raw), 1)) {
            Ok(s) => s
            Err(_) => ""
        }
        match RocText.canonical_u64(rest) {
            Ok(mag) => if mag > 1000000 { Err(Invalid) } else { Ok(0.I64 - U64.to_i64_wrap(mag)) }
            Err(_) => Err(Invalid)
        }
    } else {
        match RocText.canonical_u64(raw) {
            Ok(mag) => if mag > 1000000 { Err(Invalid) } else { Ok(U64.to_i64_wrap(mag)) }
            Err(_) => Err(Invalid)
        }
    }
}

is_five_lower_ascii : Str -> Bool
is_five_lower_ascii = |word| {
    bytes = Str.to_utf8(word)
    List.len(bytes) == 5 and List.all(bytes, |b| b >= 97 and b <= 122)
}

is_mark_exact : Daily.Mark -> Bool
is_mark_exact = |mark| match mark {
    Daily.Mark.Exact => Bool.True
    _ => Bool.False
}

is_mark_present : Daily.Mark -> Bool
is_mark_present = |mark| match mark {
    Daily.Mark.Present => Bool.True
    _ => Bool.False
}

is_mark_absent : Daily.Mark -> Bool
is_mark_absent = |mark| match mark {
    Daily.Mark.Absent => Bool.True
    _ => Bool.False
}

daily_status_eq : Daily.Status, Daily.Status -> Bool
daily_status_eq = |a, b| match (a, b) {
    (Daily.Status.Playing, Daily.Status.Playing) => Bool.True
    (Daily.Status.Won, Daily.Status.Won) => Bool.True
    (Daily.Status.Lost, Daily.Status.Lost) => Bool.True
    _ => Bool.False
}

mark_char : Daily.Mark -> Str
mark_char = |mark| match mark {
    Daily.Mark.Exact => "G"
    Daily.Mark.Present => "Y"
    Daily.Mark.Absent => "."
}

marks_to_str : List(Daily.Mark) -> Str
marks_to_str = |marks| Str.join_with(List.map(marks, mark_char), "")

count_exact : List(Daily.Mark) -> U64
count_exact = |marks|
    List.fold(marks, 0.U64, |n, mk| if is_mark_exact(mk) { n + 1 } else { n })

count_present : List(Daily.Mark) -> U64
count_present = |marks|
    List.fold(marks, 0.U64, |n, mk| if is_mark_present(mk) { n + 1 } else { n })

mode_slug : PuzzleMode -> Str
mode_slug = |pm| match pm {
    DailyMode => "daily"
    SprintMode => "sprint"
}

status_slug : RoundStatus -> Str
status_slug = |st| match st {
    Playing => "playing"
    Won => "won"
    Lost => "lost"
}

filter_slug : Overlay.Filter -> Str
filter_slug = |f| match f {
    All => "all"
    LastN(n) => "last ${n.to_str()}"
    WinnersOnly => "wins"
    FailuresOnly => "fails"
    ByPlayer(p) => "player:${p}"
}

current_entry : Model -> WordEntry
current_entry = |m| lookup_entry_by_word(m.answer)

count_letter : List(U8), U8 -> U64
count_letter = |bytes, target|
    List.fold(bytes, 0.U64, |n, b| if b == target { n + 1 } else { n })

count_matched_in_row : GradedRow, U8 -> U64
count_matched_in_row = |row, target| {
    bytes = Str.to_utf8(row.guess)
    List.fold(
        List.map_with_index(bytes, |b, i| { b, mk: List.get(row.marks, i) ?? Daily.Mark.Absent }),
        0.U64,
        |n, item| if item.b == target and !is_mark_absent(item.mk) { n + 1 } else { n },
    )
}

check_hard_mode : List(GradedRow), Str -> Try({}, Str)
check_hard_mode = |rows, guess| {
    g_bytes = Str.to_utf8(guess)
    List.fold_until(rows, Ok({}), |_acc, row| {
        r_bytes = Str.to_utf8(row.guess)
        # 1. Every Exact (G) position must stay fixed.
        exact_err = List.fold_until(
            List.map_with_index(row.marks, |mk, i| { mk, i }),
            Ok({}),
            |_eacc, item| {
                if is_mark_exact(item.mk) {
                    req = List.get(r_bytes, item.i) ?? 0
                    got = List.get(g_bytes, item.i) ?? 0
                    if got != req {
                        ch = Str.from_utf8([req - 32]) ?? "?"
                        pos = (item.i + 1).to_str()
                        Break(Err("Hard mode: pos ${pos} must be '${ch}'."))
                    } else {
                        Continue(Ok({}))
                    }
                } else {
                    Continue(Ok({}))
                }
            },
        )
        match exact_err {
            Err(msg) => Break(Err(msg))
            Ok({}) => {
                # 2. Every letter with Exact+Present marks >= k in this row must appear >= k times.
                present_err = List.fold_until(r_bytes, Ok({}), |_pacc, ch| {
                    needed = count_matched_in_row(row, ch)
                    have = count_letter(g_bytes, ch)
                    if needed > 0 and have < needed {
                        label = Str.from_utf8([ch - 32]) ?? "?"
                        Break(Err("Hard mode: must use '${label}' at least ${needed.to_str()}x."))
                    } else {
                        Continue(Ok({}))
                    }
                })
                match present_err {
                    Err(msg) => Break(Err(msg))
                    Ok({}) => Continue(Ok({}))
                }
            }
        }
    })
}

# ---------------------------------------------------------------------------
# Replay Overlay Integration (id-replay-overlay)
# ---------------------------------------------------------------------------

row_progress_x : GradedRow -> I64
row_progress_x = |row| {
    pts = row.exact_count * 20 + row.present_count * 10
    capped = if pts > 100 { 100 } else { pts }
    U64.to_i64_wrap(capped)
}

build_overlay_attempt : Model, Bool -> Overlay.Attempt
build_overlay_attempt = |m, abandoned| {
    start_frame : Overlay.Frame
    start_frame = { tick: 0, x: 0.I64, y: 0.I64, state: "start" }
    guess_frames = List.map_with_index(m.rows, |row, idx| {
        tick: idx + 1,
        x: row_progress_x(row),
        y: U64.to_i64_wrap(row.exact_count),
        state: "${row.guess}:${row.marks_str}",
    })
    frames = List.concat([start_frame], guess_frames)
    n = List.len(m.rows)
    last_row = List.last(m.rows)
    last_x = match last_row {
        Ok(r) => row_progress_x(r)
        Err(_) => 0.I64
    }
    last_y = match last_row {
        Ok(r) => U64.to_i64_wrap(r.exact_count)
        Err(_) => 0.I64
    }
    outcome : Overlay.Outcome
    outcome = if abandoned {
        Failed({ tick: n, x: last_x, y: last_y, cause: "abandoned" })
    } else {
        match m.status {
            Won => Cleared
            Lost => Failed({ tick: n, x: last_x, y: last_y, cause: "out_of_guesses" })
            Playing => Failed({ tick: n, x: last_x, y: last_y, cause: "incomplete" })
        }
    }
    prefix = match m.mode {
        DailyMode => "D${m.day.to_str()}"
        SprintMode => "S${m.sprint_index.to_str()}"
    }
    tag = if abandoned {
        "X${n.to_str()}"
    } else {
        match m.status {
            Won => "W${n.to_str()}"
            Lost => "L${n.to_str()}"
            Playing => "P${n.to_str()}"
        }
    }
    {
        attempt_id: "r${m.round.to_str()}",
        player_id: "p1",
        label: "${prefix} ${tag}",
        seed: m.seed,
        frames,
        outcome,
    }
}

archive_current_if_needed : Model, Bool -> Model
archive_current_if_needed = |m, abandoned| {
    if m.archived or (List.len(m.rows) == 0 and m.status == Playing and !m.clue_revealed and m.undos_used == 0) {
        m
    } else {
        attempt = build_overlay_attempt(m, abandoned)
        next_tl = Overlay.add_attempt(m.timeline, attempt)
        dur = Overlay.duration_ticks(next_tl)
        next_ctrl = Overlay.seek_clamped(m.replay_ctrl, dur, dur)
        { ..m, archived: Bool.True, timeline: next_tl, replay_ctrl: next_ctrl }
    }
}

inc_dist_bucket : List(U64), U64 -> List(U64)
inc_dist_bucket = |dist, guess_count| {
    idx = if guess_count == 0 { 0 } else { guess_count - 1 }
    List.map_with_index(dist, |v, i| if i == idx { v + 1 } else { v })
}

# Level rises every 2 wins; it raises the win bonus and (for sprint/next)
# narrows the word pool to med, then hard, words. Derived, never stored.
level_of : Model -> U64
level_of = |m| 1 + m.games_won / 2

level_bonus : Model -> U64
level_bonus = |m| {
    steps = level_of(m) - 1
    (if steps > 4 { 4 } else { steps }) * 25
}

# Loss-ease: consecutive scored losses drop the sprint pool one tier each
# (max two tiers) and, at 2+, grant a mercy second undo. Wins reset it.
pool_level : Model -> U64
pool_level = |m| {
    ease = if m.loss_streak > 2 { 2 } else { m.loss_streak }
    base = level_of(m)
    if base > ease { base - ease } else { 1 }
}

undos_allowed : Model -> U64
undos_allowed = |m| if m.loss_streak >= 2 { max_undos_per_round + 1 } else { max_undos_per_round }

# A round is started once the player has seen anything they could shop
# with: a graded guess, the clue, or an undo. Switching then is a forfeit.
started_round : Model -> Bool
started_round = |m| List.len(m.rows) > 0 or m.clue_revealed or m.undos_used > 0

calc_round_win_score : U64, Bool, Bool, U64, U64, U64 -> U64
calc_round_win_score = |guesses, hard_mode, clue_revealed, streak, lvl_bonus, undos| {
    base = if guesses <= max_guesses { (7 - guesses) * 100 } else { 100 }
    hard_bonus = if hard_mode { 150 } else { 0 }
    clue_bonus = if clue_revealed { 0 } else { 100 }
    streak_steps = if streak > 1 {
        s = streak - 1
        if s > 5 { 5 } else { s }
    } else {
        0
    }
    gross = base + hard_bonus + clue_bonus + streak_steps * 25 + lvl_bonus
    penalty = undos * undo_penalty
    if gross > penalty { gross - penalty } else { 0 }
}

# Anti-farm: an answer that already banked points (win, loss, giveup, or
# forfeit revealed it) replays as practice: 0 pts, streak/quarter/dist
# unchanged. Explicit day/sprint selectors cannot farm a known word.
is_practice : Model -> Bool
is_practice = |m| List.any(m.banked_answers, |w| w == m.answer)

bank_answer : Model -> List(Str)
bank_answer = |m|
    if is_practice(m) { m.banked_answers } else { List.append(m.banked_answers, m.answer) }

# Grade from recent form: average of the last 5 scored rounds. A session
# average would lock S away after one early loss; recent form recovers.
grade_avg : Model -> U64
grade_avg = |m| {
    if List.len(m.recent_scores) == 0 {
        0
    } else {
        List.fold(m.recent_scores, 0.U64, |acc, v| acc + v) / List.len(m.recent_scores)
    }
}

grade_of : Model -> Str
grade_of = |m| {
    if List.len(m.recent_scores) == 0 {
        "-"
    } else {
        avg = grade_avg(m)
        if avg >= 650 { "S" } else if avg >= 500 { "A" } else if avg >= 350 { "B" } else if avg >= 200 { "C" } else if avg >= 100 { "D" } else { "F" }
    }
}

grade_next : Model -> Str
grade_next = |m| {
    if List.len(m.recent_scores) == 0 {
        "finish a round to grade"
    } else {
        avg = grade_avg(m)
        if avg >= 650 { "top grade" } else if avg >= 500 { "S at avg 650" } else if avg >= 350 { "A at avg 500" } else if avg >= 200 { "B at avg 350" } else if avg >= 100 { "C at avg 200" } else { "D at avg 100" }
    }
}

# Bank one scored (non-practice) round: recent-form window, loss streak,
# and the quarter race (5 wins clears, 3 losses fails, then a fresh
# quarter). Returns the quarter outcome tag for the notice line.
bank_scored : Model, U64, Bool -> { model : Model, quarter : Str }
bank_scored = |m, pts, won| {
    appended = List.append(m.recent_scores, pts)
    recent = if List.len(appended) > 5 { List.drop_first(appended, List.len(appended) - 5) } else { appended }
    qw = if won { m.quarter_wins + 1 } else { m.quarter_wins }
    ql = if won { m.quarter_losses } else { m.quarter_losses + 1 }
    cleared = qw >= wins_to_clear
    failed = ql >= losses_to_fail_quarter
    {
        model: {
            ..m,
            recent_scores: recent,
            loss_streak: if won { 0 } else { m.loss_streak + 1 },
            quarter_wins: if cleared or failed { 0 } else { qw },
            quarter_losses: if cleared or failed { 0 } else { ql },
            quarters_cleared: if cleared { m.quarters_cleared + 1 } else { m.quarters_cleared },
            quarters_failed: if failed { m.quarters_failed + 1 } else { m.quarters_failed },
        },
        quarter: if cleared { "cleared" } else if failed { "lost" } else { "" },
    }
}

quarter_tag : Str -> Str
quarter_tag = |q| match q {
    "cleared" => " QUARTER CLEARED! Fresh quarter: harder sprint words, bigger level bonus."
    "lost" => " QUARTER LOST (3 losses). Fresh quarter; loss-ease is active."
    _ => ""
}

# Live score: points banked if the NEXT guess wins (0 once finished,
# where round_score already holds the banked/consolation points).
potential_score : Model -> U64
potential_score = |m| {
    if is_practice(m) and m.status == Playing {
        0
    } else if m.status != Playing {
        m.round_score
    } else {
        calc_round_win_score(List.len(m.rows) + 1, m.hard_mode, m.clue_revealed, m.current_streak + 1, level_bonus(m), m.undos_used)
    }
}

# Consolation for a natural out-of-guesses loss only (quitting pays 0,
# so giveup/forfeit cannot farm it): best row progress, capped 50.
consolation_score : List(GradedRow) -> U64
consolation_score = |rows| {
    best = List.fold(rows, 0.U64, |acc, r| {
        pts = r.exact_count * 10 + r.present_count * 5
        if pts > acc { pts } else { acc }
    })
    if best > 50 { 50 } else { best }
}

daily_replay_ok : Model -> Bool
daily_replay_ok = |m| match m.mode {
    DailyMode => {
        words = List.map(m.rows, |r| r.guess)
        match Daily.replay(m.day, words) {
            Ok(rebuilt) =>
                rebuilt.day == m.daily_state.day and
                    List.len(rebuilt.attempts) == List.len(m.daily_state.attempts) and
                    daily_status_eq(rebuilt.status, m.daily_state.status)
            Err(_) => Bool.False
        }
    }
    SprintMode => Bool.True
}

# ---------------------------------------------------------------------------
# Command Execution
# ---------------------------------------------------------------------------

# Plain aliases (and [Button] labels) canonicalise to tape tokens before
# dispatch/recording, so snapshot tapes only ever hold canonical commands.
# Legacy tapes holding an alias spelling still restore: restore compares
# against the canonicalised tape (see restore).
canonicalise : Str -> Str
canonicalise = |raw| {
    # sanitize_cmd strips tape delimiters (: ;) so live dispatch and the
    # recorded tape can never diverge (e.g. "amber;" cannot restore as a win).
    collapsed = Str.join_with(List.keep_if(Str.split_on(sanitize_cmd(raw), " "), |w| w != ""), " ")
    bytes = Str.to_utf8(collapsed)
    unbracketed = if List.len(bytes) > 2 and List.first(bytes) == Ok(91.U8) and List.last(bytes) == Ok(93.U8) {
        Str.from_utf8(List.drop_last(List.drop_first(bytes, 1), 1)) ?? collapsed
    } else {
        collapsed
    }
    match unbracketed {
        "hint" => "clue"
        "give up" => "giveup"
        "quit" => "giveup"
        "forfeit" => "giveup"
        "surrender" => "giveup"
        "back" => "undo"
        "takeback" => "undo"
        "skip" => "next"
        "continue" => "next"
        "play" => "next"
        "restart" => "reset"
        "score" => "stats"
        "scores" => "stats"
        "rules" => "legend"
        "menu" => "help"
        "hardmode" => "hard"
        _ => unbracketed
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    cmd = canonicalise(raw)
    if cmd == "tick" {
        m
    } else if cmd == "" {
        { ..m, notice: "ERROR: empty command. Type a 5-letter word or 'help'. No state changed." }
    } else if cmd == "reset" {
        fresh = init(m.seed)
        { ..fresh, notice: "Session reset (seed ${m.seed.to_str()}, day ${fresh.day.to_str()})." }
    } else if Str.starts_with(cmd, "seed ") {
        parts = List.keep_if(Str.split_on(cmd, " "), |p| p != "")
        arg = List.get(parts, 1) ?? ""
        if List.len(parts) != 2 {
            { ..m, notice: "ERROR: Usage: seed <nonnegative integer>. No state changed." }
        } else {
            match RocText.canonical_u64(arg) {
                Ok(n) => {
                    fresh = init(n)
                    { ..fresh, notice: "Loaded seed ${fresh.seed.to_str()} (daily #${fresh.day.to_str()})." }
                }
                Err(_) => { ..m, notice: "ERROR: Usage: seed <nonnegative integer> (no leading zeros). No state changed." }
            }
        }
    } else if List.len(m.command_log) >= max_command_log {
        { ..m, notice: "ERROR: Tape full (${max_command_log.to_str()} commands): snapshot frozen, no state changed. Type 'reset' or 'seed <n>' to start fresh." }
    } else {
        next = dispatch(m, cmd)
        # Junk/invalid input: ERROR feedback, zero state change. The
        # notice is the only difference; nothing is recorded on the tape,
        # so snapshot/records/score/inspect are byte-identical.
        if Str.starts_with(next.notice, "ERROR:") {
            { ..m, notice: next.notice }
        } else {
            record_cmd(next, cmd)
        }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, line| {
    cmd = RocText.lowercase(Str.trim(line))
    if cmd == "records" {
        { ..m, inspect: if m.inspect == "records" { "" } else { "records" } }
    } else {
        update(m, 1, line)
    }
}

dispatch : Model, Str -> Model
dispatch = |m, cmd| {
    parts = List.keep_if(Str.split_on(cmd, " "), |p| p != "")
    verb = List.first(parts) ?? ""
    arg1 = List.get(parts, 1) ?? ""
    arg2 = List.get(parts, 2) ?? ""
    argc = List.len(parts)
    fixed_one = List.any(["help", "?", "legend", "stats", "dist", "records", "clue", "hint", "undo", "giveup", "next"], |v| v == verb)
    if fixed_one and argc != 1 {
        { ..m, inspect: "", notice: "ERROR: Usage: ${verb} (no arguments). No turn used, no state changed." }
    } else if verb == "guess" and argc != 2 {
        { ..m, inspect: "", notice: "ERROR: Usage: guess <5-letter word>. No turn used, no state changed." }
    } else if verb == "hard" and argc > 2 {
        { ..m, inspect: "", notice: "ERROR: Usage: hard [on|off]. No turn used, no state changed." }
    } else {
    match verb {
        "help" => { ..m, inspect: if m.inspect == "help" { "" } else { "help" }, notice: if m.inspect == "help" { "Help closed." } else { "Help shown. Type 'help' to close." } }
        "?" => { ..m, inspect: if m.inspect == "help" { "" } else { "help" }, notice: if m.inspect == "help" { "Help closed." } else { "Help shown. Type 'help' to close." } }
        "legend" => { ..m, inspect: if m.inspect == "legend" { "" } else { "legend" }, notice: if m.inspect == "legend" { "Legend closed." } else { "Legend shown. Type 'legend' to close." } }
        "stats" => { ..m, inspect: if m.inspect == "stats" { "" } else { "stats" }, notice: if m.inspect == "stats" { "Stats closed." } else { "Stats shown. Type 'stats' to close." } }
        "dist" => { ..m, inspect: if m.inspect == "stats" { "" } else { "stats" }, notice: if m.inspect == "stats" { "Stats closed." } else { "Stats shown. Type 'stats' to close." } }
        "records" => { ..m, inspect: if m.inspect == "records" { "" } else { "records" }, notice: if m.inspect == "records" { "Records closed." } else { "Records JSON shown. Type 'records' to close." } }
        "clue" => cmd_clue({ ..m, inspect: "" })
        "hint" => cmd_clue({ ..m, inspect: "" })
        "hard" => cmd_hard({ ..m, inspect: "" }, arg1)
        "day" => cmd_day({ ..m, inspect: "" }, arg1, List.len(parts))
        "sprint" => cmd_sprint({ ..m, inspect: "" }, arg1, List.len(parts))
        "next" => cmd_sprint({ ..m, inspect: "" }, "", 1)
        "replay" => cmd_replay(m, arg1, arg2, List.len(parts))
        "overlay" => cmd_replay(m, arg1, arg2, List.len(parts))
        "ghosts" => cmd_replay(m, arg1, arg2, List.len(parts))
        "guess" => cmd_guess({ ..m, inspect: "" }, arg1)
        "undo" => cmd_undo({ ..m, inspect: "" })
        "giveup" => cmd_giveup({ ..m, inspect: "" })
        "seed" => { ..m, notice: "ERROR: Usage: seed <nonnegative integer>. No state changed." }
        _ => {
            if List.len(parts) == 1 {
                cmd_guess({ ..m, inspect: "" }, verb)
            } else {
                { ..m, inspect: "", notice: "ERROR: Unknown command. Type 'help' for commands. No state changed." }
            }
        }
    }
    }
}

cmd_clue : Model -> Model
cmd_clue = |m| {
    entry = current_entry(m)
    if m.status != Playing {
        { ..m, notice: "ERROR: Round finished! Type 'next' for a new word (clue not charged)." }
    } else if m.clue_revealed {
        { ..m, notice: "Clue [${entry.category}/${entry.difficulty}]: ${entry.clue}" }
    } else {
        {
            ..m,
            clue_revealed: Bool.True,
            clues_used: m.clues_used + 1,
            notice: "Clue [${entry.category}/${entry.difficulty}]: ${entry.clue}",
        }
    }
}

cmd_hard : Model, Str -> Model
cmd_hard = |m, arg| {
    target = match arg {
        "" => Ok(!m.hard_mode)
        "on" => Ok(Bool.True)
        "off" => Ok(Bool.False)
        _ => Err(Invalid)
    }
    match target {
        Err(_) => { ..m, notice: "ERROR: Usage: hard [on|off]. No state changed." }
        Ok(on) => {
            if on and !m.hard_mode and List.len(m.rows) > 0 {
                { ..m, notice: "ERROR: Hard mode must be ON before your first guess (no late +150). No turn used." }
            } else {
            state_txt = if on { "ON" } else { "OFF" }
            bonus_txt = if is_practice(m) { " (practice word: 0 pts either way)." } else if on { " (+150 win bonus; must reuse G/Y clues)." } else { " (standard rules)." }
            { ..m, hard_mode: on, notice: "Hard mode is now ${state_txt}${bonus_txt}" }
            }
        }
    }
}

start_new_round : Model, PuzzleMode, U64, U64, Str, Str -> Model
start_new_round = |m, next_mode, next_day, next_sprint_idx, next_answer, notice| {
    # Abandoning a started round (guess, clue seen, or undo spent) is a
    # forfeit, not a free skip or clue-shop; switching untouched is free.
    # Quitting pays 0: consolation is only for a natural 6-miss loss.
    practice = is_practice(m)
    is_forfeit = m.status == Playing and started_round(m)
    forfeit_bank = if is_forfeit and !practice {
        bank_scored(m, 0, Bool.False)
    } else {
        { model: m, quarter: "" }
    }
    forfeited = if is_forfeit {
        {
            ..forfeit_bank.model,
            status: Lost,
            banked_answers: bank_answer(m),
            games_played: if practice { m.games_played } else { m.games_played + 1 },
            games_lost: if practice { m.games_lost } else { m.games_lost + 1 },
            current_streak: if practice { m.current_streak } else { 0 },
            round_score: 0,
        }
    } else {
        m
    }
    base = archive_current_if_needed(forfeited, m.status == Playing)
    practice_tag = if List.any(base.banked_answers, |w| w == next_answer) {
        " PRACTICE word (already banked): 0 pts, streak/quarter unchanged."
    } else {
        ""
    }
    full_notice = if is_forfeit {
        "Forfeited '${ascii_upper(m.answer)}' (+0, quitting pays no consolation${if practice { ", practice" } else { ", streak lost" }}).${quarter_tag(forfeit_bank.quarter)} ${notice}${practice_tag}"
    } else {
        "${notice}${practice_tag}"
    }
    {
        ..base,
        mode: next_mode,
        day: next_day,
        sprint_index: next_sprint_idx,
        round: base.round + 1,
        answer: next_answer,
        daily_state: Daily.start(next_day),
        rows: [],
        status: Playing,
        clue_revealed: Bool.False,
        round_score: 0,
        undos_used: 0,
        archived: Bool.False,
        notice: full_notice,
    }
}

cmd_giveup : Model -> Model
cmd_giveup = |m| {
    if m.status != Playing {
        { ..m, notice: "ERROR: Round already finished! Type 'next' for a new word." }
    } else {
        entry = current_entry(m)
        practice = is_practice(m)
        bank = if practice { { model: m, quarter: "" } } else { bank_scored(m, 0, Bool.False) }
        finished = {
            ..bank.model,
            status: Lost,
            banked_answers: bank_answer(m),
            games_played: if practice { m.games_played } else { m.games_played + 1 },
            games_lost: if practice { m.games_lost } else { m.games_lost + 1 },
            current_streak: if practice { m.current_streak } else { 0 },
            round_score: 0,
            notice: "GAVE UP. Word was '${ascii_upper(m.answer)}' (+0, quitting pays no consolation${if practice { ", practice" } else { "" }}).${quarter_tag(bank.quarter)} Fact: ${entry.fact} Type 'next'.",
        }
        archive_current_if_needed(finished, Bool.True)
    }
}

cmd_undo : Model -> Model
cmd_undo = |m| {
    if m.status != Playing {
        { ..m, notice: "ERROR: Undo unavailable: round finished. Type 'next'." }
    } else if List.len(m.rows) == 0 {
        { ..m, notice: "ERROR: Undo unavailable: no guess to take back." }
    } else if m.undos_used >= undos_allowed(m) {
        { ..m, notice: "ERROR: Undo already used this round (${undos_allowed(m).to_str()} per round, -${undo_penalty.to_str()} pts each)." }
    } else {
        kept = List.take_first(m.rows, List.len(m.rows) - 1)
        next_daily = match m.mode {
            DailyMode =>
                match Daily.replay(m.day, List.map(kept, |r| r.guess)) {
                    Ok(rebuilt) => rebuilt
                    Err(_) => m.daily_state
                }
            SprintMode => m.daily_state
        }
        {
            ..m,
            rows: kept,
            daily_state: next_daily,
            undos_used: m.undos_used + 1,
            notice: "Undid last guess (-${undo_penalty.to_str()} pts each if you win). ${(max_guesses - List.len(kept)).to_str()} guesses left, ${(undos_allowed(m) - m.undos_used - 1).to_str()} undos left.",
        }
    }
}

cmd_day : Model, Str, U64 -> Model
cmd_day = |m, arg, argc| {
    if argc != 2 {
        { ..m, notice: "ERROR: Usage: day <nonnegative integer>. No state changed." }
    } else {
        match RocText.canonical_u64(arg) {
            Err(_) => { ..m, notice: "ERROR: Usage: day <nonnegative integer> (e.g. 'day 7'). No state changed." }
            Ok(day) => {
                ans = Daily.solution(day)
                start_new_round(
                    m,
                    DailyMode,
                    day,
                    day % 32,
                    ans,
                    "Switched to Daily #${day.to_str()}. Guess a 5-letter word or type 'clue'.",
                )
            }
        }
    }
}

cmd_sprint : Model, Str, U64 -> Model
cmd_sprint = |m, arg, argc| {
    n = List.len(word_bank)
    picked_res = if argc <= 1 or arg == "" {
        # Escalation: pool level 2 draws med/hard only, 3+ hard only.
        # Loss-ease drops the pool level; auto-pick skips banked words
        # so [Next] never deals an identical practice replay if a fresh
        # word remains in the pool.
        lvl = pool_level(m)
        candidates = List.map(
            List.keep_if(List.map_with_index(word_bank, |e, i| { e, i }), |item| {
                if lvl >= 3 {
                    item.e.difficulty == "hard"
                } else if lvl == 2 {
                    item.e.difficulty != "easy"
                } else {
                    Bool.True
                }
            }),
            |item| item.i,
        )
        pick = (m.seed + m.round * 37 + m.games_played * 13) % List.len(candidates)
        rotated = List.concat(List.drop_first(candidates, pick), List.take_first(candidates, pick))
        fresh = List.fold_until(rotated, List.get(rotated, 0) ?? 0, |acc, idx| {
            if List.any(m.banked_answers, |w| w == entry_at(idx).word) {
                Continue(acc)
            } else {
                Break(idx)
            }
        })
        Ok(fresh)
    } else if argc == 2 {
        match RocText.canonical_u64(arg) {
            Ok(v) => Ok(v % n)
            Err(_) => Err(Invalid)
        }
    } else {
        Err(Invalid)
    }
    match picked_res {
        Err(_) => { ..m, notice: "ERROR: Usage: sprint [index]. No state changed." }
        Ok(idx) => {
            entry = entry_at(idx)
            start_new_round(
                m,
                SprintMode,
                idx % 32,
                idx,
                entry.word,
                "Sprint #${idx.to_str()}. Guess a 5-letter word or type 'clue'!",
            )
        }
    }
}

cmd_guess : Model, Str -> Model
cmd_guess = |m, raw_word| {
    word = RocText.lowercase(Str.trim(raw_word))
    if m.status != Playing {
        { ..m, notice: "ERROR: Round finished! Type 'next', 'day <n>', 'sprint', or 'replay'." }
    } else if !is_five_lower_ascii(word) {
        { ..m, notice: "ERROR: Invalid guess: enter exactly 5 letters (a-z). No turn used." }
    } else if List.any(m.rows, |r| r.guess == word) {
        { ..m, notice: "ERROR: Already guessed '${ascii_upper(word)}'. No turn used; try a new word." }
    } else {
        hard_res = if m.hard_mode { check_hard_mode(m.rows, word) } else { Ok({}) }
        match hard_res {
            Err(reason) => { ..m, notice: "ERROR: ${reason} No turn used." }
            Ok({}) => apply_valid_guess(m, word)
        }
    }
}

apply_valid_guess : Model, Str -> Model
apply_valid_guess = |m, word| {
    grade_res = match m.mode {
        DailyMode =>
            match Daily.guess(m.daily_state, word) {
                Ok(turn) => Ok({ next_daily: turn.state, marks: turn.marks })
                Err(reason) => Err(reason)
            }
        SprintMode =>
            match Daily.grade(m.answer, word) {
                Ok(marks) => Ok({ next_daily: m.daily_state, marks })
                Err(reason) => Err(reason)
            }
    }
    match grade_res {
        Err(Daily.Failure.Finished) => { ..m, notice: "ERROR: Round finished! Type 'next', 'day <n>', or 'replay'." }
        Err(Daily.Failure.BadGuess) => { ..m, notice: "ERROR: Invalid guess: 5 letters a-z only. No turn used." }
        Err(Daily.Failure.BadAnswer) => { ..m, notice: "ERROR: Internal error: invalid target word." }
        Ok(res) => {
            row : GradedRow
            row = {
                guess: word,
                marks: res.marks,
                marks_str: marks_to_str(res.marks),
                exact_count: count_exact(res.marks),
                present_count: count_present(res.marks),
            }
            next_rows = List.append(m.rows, row)
            n = List.len(next_rows)
            next_status : RoundStatus
            next_status = if word == m.answer {
                Won
            } else if n >= max_guesses {
                Lost
            } else {
                Playing
            }
            entry = current_entry(m)
            base = {
                ..m,
                daily_state: res.next_daily,
                rows: next_rows,
                status: next_status,
            }
            match next_status {
                Playing => {
                    left = max_guesses - n
                    warn = if left == 1 {
                        " WARNING: last guess!"
                    } else if left == 2 {
                        " Careful: 2 left."
                    } else {
                        ""
                    }
                    {
                        ..base,
                        notice: "${ascii_upper(word)} => ${row.marks_str} (${row.exact_count.to_str()}G ${row.present_count.to_str()}Y, ${row_progress_x(row).to_str()}% there). ${left.to_str()} left, win-next +${potential_score(base).to_str()} pts.${warn}",
                    }
                }
                Won => {
                    practice = is_practice(m)
                    streak = m.current_streak + 1
                    best = if streak > m.max_streak { streak } else { m.max_streak }
                    pts = if practice { 0 } else { calc_round_win_score(n, m.hard_mode, m.clue_revealed, streak, level_bonus(m), m.undos_used) }
                    bank = if practice { { model: base, quarter: "" } } else { bank_scored(base, pts, Bool.True) }
                    finished = {
                        ..bank.model,
                        banked_answers: bank_answer(m),
                        games_played: if practice { m.games_played } else { m.games_played + 1 },
                        games_won: if practice { m.games_won } else { m.games_won + 1 },
                        current_streak: if practice { m.current_streak } else { streak },
                        max_streak: if practice { m.max_streak } else { best },
                        dist: if practice { m.dist } else { inc_dist_bucket(m.dist, n) },
                        round_score: pts,
                        total_score: m.total_score + pts,
                        notice: if practice { "PRACTICE SOLVED '${ascii_upper(m.answer)}' in ${n.to_str()}/6 (+0 pts, already banked; streak/quarter unchanged). Type 'next'. Fact: ${entry.fact}" } else { "SOLVED '${ascii_upper(m.answer)}' in ${n.to_str()}/6 (+${pts.to_str()} pts, streak ${streak.to_str()}, grade ${grade_of(bank.model)})!${quarter_tag(bank.quarter)} Type 'next'. Fact: ${entry.fact}" },
                    }
                    archive_current_if_needed(finished, Bool.False)
                }
                Lost => {
                    practice = is_practice(m)
                    pts = if practice { 0 } else { consolation_score(next_rows) }
                    bank = if practice { { model: base, quarter: "" } } else { bank_scored(base, pts, Bool.False) }
                    finished = {
                        ..bank.model,
                        banked_answers: bank_answer(m),
                        games_played: if practice { m.games_played } else { m.games_played + 1 },
                        games_lost: if practice { m.games_lost } else { m.games_lost + 1 },
                        current_streak: if practice { m.current_streak } else { 0 },
                        round_score: pts,
                        total_score: m.total_score + pts,
                        notice: "OUT OF GUESSES! Word was '${ascii_upper(m.answer)}' (+${pts.to_str()} consolation${if practice { ", practice" } else { "" }}).${quarter_tag(bank.quarter)} Fact: ${entry.fact} Type 'next'.",
                    }
                    archive_current_if_needed(finished, Bool.False)
                }
            }
        }
    }
}

cmd_replay : Model, Str, Str, U64 -> Model
cmd_replay = |m, arg1, arg2, argc| {
    filtered = Overlay.filter_attempts(m.timeline, m.replay_filter)
    dur = Overlay.duration_ticks(filtered)
    if argc <= 1 or arg1 == "" {
        { ..m, inspect: if m.inspect == "replay" { "" } else { "replay" }, notice: if m.inspect == "replay" { "Replay closed." } else { "Replay overlay shown. Type 'replay' to close." } }
    } else if List.any(["step", "seek", "speed", "loop", "filter"], |v| v == arg1) and argc != 3 {
        { ..m, inspect: "replay", notice: "ERROR: Usage: replay ${arg1} <value> (exactly one value)." }
    } else if List.any(["play", "pause", "toggle", "next", "prev"], |v| v == arg1) and argc != 2 {
        { ..m, inspect: "replay", notice: "ERROR: Usage: replay ${arg1} (no arguments)." }
    } else {
        match arg1 {
            "play" => {
                ctrl = Overlay.play(m.replay_ctrl)
                { ..m, inspect: "replay", replay_ctrl: Overlay.advance(ctrl, dur, 100), notice: "Replay playing (tick ${Overlay.playhead_tick(Overlay.advance(ctrl, dur, 100)).to_str()}/${dur.to_str()})." }
            }
            "pause" => {
                { ..m, inspect: "replay", replay_ctrl: Overlay.pause(m.replay_ctrl), notice: "Replay paused." }
            }
            "toggle" => {
                ctrl = Overlay.toggle_play(m.replay_ctrl)
                st = if ctrl.playing { "playing" } else { "paused" }
                { ..m, inspect: "replay", replay_ctrl: ctrl, notice: "Replay ${st}." }
            }
            "next" => {
                ctrl = Overlay.seek_clamped(m.replay_ctrl, dur, Overlay.playhead_tick(m.replay_ctrl) + 1)
                { ..m, inspect: "replay", replay_ctrl: ctrl, notice: "Playhead at tick ${Overlay.playhead_tick(ctrl).to_str()}/${dur.to_str()}." }
            }
            "prev" => {
                t = Overlay.playhead_tick(m.replay_ctrl)
                prev_t = if t == 0 { 0 } else { t - 1 }
                ctrl = Overlay.seek_clamped(m.replay_ctrl, dur, prev_t)
                { ..m, inspect: "replay", replay_ctrl: ctrl, notice: "Playhead at tick ${Overlay.playhead_tick(ctrl).to_str()}/${dur.to_str()}." }
            }
            "step" => {
                match parse_i64_token(arg2) {
                    Ok(delta) => {
                        stepped = Overlay.step_ticks(m.replay_ctrl, delta)
                        clamped = Overlay.seek_clamped(stepped, dur, Overlay.playhead_tick(stepped))
                        { ..m, inspect: "replay", replay_ctrl: clamped, notice: "Stepped playhead to tick ${Overlay.playhead_tick(clamped).to_str()}/${dur.to_str()}." }
                    }
                    Err(_) => { ..m, inspect: "replay", notice: "ERROR: Usage: replay step <integer>" }
                }
            }
            "seek" => {
                match RocText.canonical_u64(arg2) {
                    Ok(tick) => {
                        ctrl = Overlay.seek_clamped(m.replay_ctrl, dur, tick)
                        { ..m, inspect: "replay", replay_ctrl: ctrl, notice: "Seeked to tick ${Overlay.playhead_tick(ctrl).to_str()}/${dur.to_str()}." }
                    }
                    Err(_) => { ..m, inspect: "replay", notice: "ERROR: Usage: replay seek <tick>" }
                }
            }
            "speed" => {
                match RocText.canonical_u64(arg2) {
                    Ok(spd) => {
                        if spd < 25 or spd > 1600 {
                            { ..m, inspect: "replay", notice: "ERROR: Usage: replay speed <25..1600>" }
                        } else {
                            ctrl = Overlay.set_speed_x100(m.replay_ctrl, spd)
                            { ..m, inspect: "replay", replay_ctrl: ctrl, notice: "Replay speed set to ${ctrl.speed_x100.to_str()}% (x100)." }
                        }
                    }
                    Err(_) => { ..m, inspect: "replay", notice: "ERROR: Usage: replay speed <25..1600>" }
                }
            }
            "loop" => {
                if arg2 == "on" {
                    { ..m, inspect: "replay", replay_ctrl: Overlay.set_loop(m.replay_ctrl, Bool.True), notice: "Replay loop ON." }
                } else if arg2 == "off" {
                    { ..m, inspect: "replay", replay_ctrl: Overlay.set_loop(m.replay_ctrl, Bool.False), notice: "Replay loop OFF." }
                } else {
                    { ..m, inspect: "replay", notice: "ERROR: Usage: replay loop on|off" }
                }
            }
            "filter" => {
                match arg2 {
                    "all" => { ..m, inspect: "replay", replay_filter: All, notice: "Replay filter: all attempts." }
                    "wins" => { ..m, inspect: "replay", replay_filter: WinnersOnly, notice: "Replay filter: wins only." }
                    "fails" => { ..m, inspect: "replay", replay_filter: FailuresOnly, notice: "Replay filter: failures only." }
                    _ =>
                        if Str.starts_with(arg2, "last") {
                            num_s = match Str.from_utf8(List.drop_first(Str.to_utf8(arg2), 4)) {
                                Ok(s) => s
                                Err(_) => ""
                            }
                            match RocText.canonical_u64(num_s) {
                                Ok(n) => if n == 0 or n > max_overlay_attempts { { ..m, inspect: "replay", notice: "ERROR: Usage: replay filter last<1..32>" } } else { { ..m, inspect: "replay", replay_filter: LastN(n), notice: "Replay filter: last ${n.to_str()} attempts." } }
                                Err(_) => { ..m, inspect: "replay", notice: "ERROR: Usage: replay filter all|wins|fails|last<n>" }
                            }
                        } else {
                            { ..m, inspect: "replay", notice: "ERROR: Usage: replay filter all|wins|fails|last<n>" }
                        }
                }
            }
            _ => { ..m, inspect: "replay", notice: "ERROR: Replay cmds: play|pause|next|prev|seek <t>|step <d>|speed <n>|loop on|off|filter <f>" }
        }
    }
}

# ---------------------------------------------------------------------------
# Letter Status Aggregation & Escape-Free <=78-Col Views
# ---------------------------------------------------------------------------

LetterRank : [Unknown, Absent, Present, Exact]

rank_value : LetterRank -> U64
rank_value = |r| match r {
    Unknown => 0
    Absent => 1
    Present => 2
    Exact => 3
}

best_rank_for : List(GradedRow), U8 -> LetterRank
best_rank_for = |rows, letter| {
    List.fold(rows, Unknown, |best, row| {
        g_bytes = Str.to_utf8(row.guess)
        List.fold(
            List.map_with_index(g_bytes, |b, i| { b, mk: List.get(row.marks, i) ?? Daily.Mark.Absent }),
            best,
            |cur, item| {
                if item.b != letter {
                    cur
                } else {
                    cand = match item.mk {
                        Daily.Mark.Exact => Exact
                        Daily.Mark.Present => Present
                        Daily.Mark.Absent => Absent
                    }
                    if rank_value(cand) > rank_value(cur) { cand } else { cur }
                }
            },
        )
    })
}

letters_with_rank : List(GradedRow), LetterRank -> Str
letters_with_rank = |rows, wanted| {
    alpha = Str.to_utf8("abcdefghijklmnopqrstuvwxyz")
    found = List.fold(alpha, [], |acc, ch| {
        if best_rank_for(rows, ch) == wanted {
            s = Str.from_utf8([ch - 32]) ?? ""
            List.append(acc, s)
        } else {
            acc
        }
    })
    if List.len(found) == 0 { "-" } else { Str.join_with(found, " ") }
}

wrap_text : Str, Str, U64 -> List(Str)
wrap_text = |prefix, text, width| {
    words = List.keep_if(Str.split_on(text, " "), |w| w != "")
    if List.len(words) == 0 {
        [prefix]
    } else {
        prefix_len = List.len(Str.to_utf8(prefix))
        pad = match Str.from_utf8(List.repeat(32.U8, prefix_len)) {
            Ok(s) => s
            Err(_) => "  "
        }
        state = List.fold(words, { lines: [], cur: prefix }, |acc, word| {
            cur_len = List.len(Str.to_utf8(acc.cur))
            w_len = List.len(Str.to_utf8(word))
            if cur_len == prefix_len and List.len(acc.lines) == 0 {
                { lines: acc.lines, cur: "${acc.cur}${word}" }
            } else if cur_len == prefix_len {
                { lines: acc.lines, cur: "${acc.cur}${word}" }
            } else if cur_len + 1 + w_len <= width {
                { lines: acc.lines, cur: "${acc.cur} ${word}" }
            } else {
                { lines: List.append(acc.lines, acc.cur), cur: "${pad}${word}" }
            }
        })
        List.append(state.lines, state.cur)
    }
}

clip_ascii : Str, U64 -> Str
clip_ascii = |s, limit| {
    bytes = Str.to_utf8(s)
    if List.len(bytes) <= limit {
        s
    } else if limit <= 3 {
        Str.from_utf8(List.take_first(bytes, limit)) ?? ""
    } else {
        head = Str.from_utf8(List.take_first(bytes, limit - 3)) ?? ""
        "${head}..."
    }
}

progress_bar : I64, U64 -> Str
progress_bar = |pct_x, slots| {
    clamped = if pct_x < 0 { 0.U64 } else if pct_x > 100 { 100.U64 } else { I64.to_u64_wrap(pct_x) }
    filled = (clamped * slots) / 100
    f_bytes = List.repeat(35.U8, filled) # '#'
    e_bytes = List.repeat(46.U8, slots - filled) # '.'
    inner = Str.from_utf8(List.concat(f_bytes, e_bytes)) ?? ""
    "[${inner}]"
}

# State-aware default-controls deck: every label is an exact command the
# parser accepts verbatim (case/bracket-insensitive), whether pressed as a
# button, typed in the text box, or sent from a Quake-style terminal.
# Dead controls for the current state are omitted, never shown misleadingly.
buttons_row : Model -> Str
buttons_row = |m| {
    if m.inspect == "replay" {
        "Buttons: [Replay Play] [Replay Pause] [Replay Next] [Replay Prev] [Replay]"
    } else if m.status != Playing {
        "Buttons: [Next] [Replay] [Stats] [Legend] [Help] [Reset]"
    } else {
        hint = if m.clue_revealed { "" } else { "[Hint] " }
        hard = if List.len(m.rows) > 0 { "" } else if m.hard_mode { "[Hard Off] " } else { "[Hard On] " }
        undo = if List.len(m.rows) > 0 and m.undos_used < undos_allowed(m) { "[Undo] " } else { "" }
        "Buttons: ${hint}${hard}${undo}[Give Up] [Next] [Stats] [Legend] [Help] [Reset]"
    }
}

danger_line : Model -> Str
danger_line = |m| {
    rows = List.len(m.rows)
    quarter_point = m.quarter_losses + 1 >= losses_to_fail_quarter
    if m.status == Playing and is_practice(m) {
        "DANGER: practice word (already banked) - 0 pts, streak/quarter safe."
    } else if m.status == Won {
        "DANGER: none - round banked, grade ${grade_of(m)}. [Next] deals a fresh word."
    } else if m.status == Lost {
        "DANGER: streak reset, grade ${grade_of(m)}. [Next] to start recovering it."
    } else if rows == 5 {
        "DANGER: LAST guess - a miss loses round + streak ${m.current_streak.to_str()}${if quarter_point { " + the quarter" } else { "" }}."
    } else if rows == 4 {
        "DANGER: 2 guesses left - miss both and streak ${m.current_streak.to_str()} is lost${if quarter_point { " with the quarter" } else { "" }}."
    } else if started_round(m) {
        "DANGER: [Give Up]/[Next]/day/sprint now forfeits round + streak ${m.current_streak.to_str()} (+0)."
    } else if m.loss_streak >= 2 {
        "DANGER: mercy active (${undos_allowed(m).to_str()} undos, easier pool); a loss is ${m.quarter_losses.to_str()}/3 to failing the quarter."
    } else {
        "DANGER: 6 misses lose streak ${m.current_streak.to_str()}; clue costs +100 bonus, undo -50."
    }
}

status_header : Model -> Str
status_header = |m| {
    mode_tag = match m.mode {
        DailyMode => "DAY ${m.day.to_str()}"
        SprintMode => "SPRINT ${m.sprint_index.to_str()}"
    }
    hard_tag = if m.hard_mode { "HARD" } else { "STD" }
    win_pct = if m.games_played == 0 { 0 } else { (m.games_won * 100) / m.games_played }
    l1 = "=== DAILY LEXICON ===  ${mode_tag} | ${hard_tag} | Seed ${m.seed.to_str()} | R${m.round.to_str()}"
    pot_tag = if m.status == Playing { "Win-next +${potential_score(m).to_str()}" } else { "Round +${m.round_score.to_str()}" }
    undos_left = if undos_allowed(m) > m.undos_used { undos_allowed(m) - m.undos_used } else { 0 }
    l2 = "SCORE: ${m.total_score.to_str()} | ${pot_tag} | Lv${level_of(m).to_str()} (+${level_bonus(m).to_str()}, pool ${pool_level(m).to_str()}) | Undo ${undos_left.to_str()}"
    l3 = "GRADE: ${grade_of(m)} (recent avg ${grade_avg(m).to_str()}, ${grade_next(m)}) | Streak ${m.current_streak.to_str()} (Max ${m.max_streak.to_str()}) | W ${m.games_won.to_str()}/${m.games_played.to_str()} (${win_pct.to_str()}%)"
    l4 = "GOAL: quarter ${m.quarter_wins.to_str()}/${wins_to_clear.to_str()} wins, ${m.quarter_losses.to_str()}/${losses_to_fail_quarter.to_str()} losses (cleared ${m.quarters_cleared.to_str()}, failed ${m.quarters_failed.to_str()})"
    "${clip_ascii(l1, max_line_width)}\n${clip_ascii(l2, max_line_width)}\n${clip_ascii(l3, max_line_width)}\n${clip_ascii(l4, max_line_width)}\n${clip_ascii(danger_line(m), max_line_width)}\n${buttons_row(m)}"
}

format_board_row : U64, List(GradedRow) -> Str
format_board_row = |idx, rows| {
    num = (idx + 1).to_str()
    match List.get(rows, idx) {
        Ok(r) => {
            up = ascii_upper(r.guess)
            "  ${num}.  ${up}   [${r.marks_str}]   (${r.exact_count.to_str()}G ${r.present_count.to_str()}Y)"
        }
        Err(_) => "  ${num}.  -----   [     ]"
    }
}

view_main : Model -> Str
view_main = |m| {
    entry = current_entry(m)
    board_lines = [
        format_board_row(0, m.rows),
        format_board_row(1, m.rows),
        format_board_row(2, m.rows),
        format_board_row(3, m.rows),
        format_board_row(4, m.rows),
        format_board_row(5, m.rows),
    ]
    clue_lines = if m.clue_revealed {
        wrap_text("Clue [${entry.category}/${entry.difficulty}]: ", entry.clue, max_line_width)
    } else {
        ["Clue: hidden (type 'clue' to reveal category + trivia, -100 no-clue bonus)"]
    }
    keys_lines = [
        clip_ascii("G: ${letters_with_rank(m.rows, Exact)}", max_line_width),
        clip_ascii("Y: ${letters_with_rank(m.rows, Present)}", max_line_width),
        clip_ascii(".: ${letters_with_rank(m.rows, Absent)}", max_line_width),
    ]
    notice_lines = wrap_text("> ", m.notice, max_line_width)
    hint = "Text box: type a 5-letter word, or any Buttons: label/command above."
    sections = List.concat(
        List.concat(
            [status_header(m), "--- GUESS BOARD (${List.len(m.rows).to_str()}/6, ${(6 - List.len(m.rows)).to_str()} left${if List.len(m.rows) == 5 and m.status == Playing { " - LAST GUESS" } else { "" }}) ---"],
            board_lines,
        ),
        List.concat(
            clue_lines,
            List.concat(
                List.concat(["--- LETTERS (G=exact Y=present .=absent) ---"], keys_lines),
                List.concat(notice_lines, [clip_ascii(hint, max_line_width)]),
            ),
        ),
    )
    Str.join_with(sections, "\n")
}

view_stats : Model -> Str
view_stats = |m| {
    win_pct = if m.games_played == 0 { 0 } else { (m.games_won * 100) / m.games_played }
    peak = List.fold(m.dist, 1.U64, |best, v| if v > best { v } else { best })
    bars = List.map_with_index(m.dist, |count, idx| {
        filled = (count * 24) / peak
        bar = Str.from_utf8(List.repeat(35.U8, filled)) ?? ""
        "  ${(idx + 1).to_str()}: ${count.to_str()} | ${bar}"
    })
    summary = "Played ${m.games_played.to_str()} | Won ${m.games_won.to_str()} | Lost ${m.games_lost.to_str()} | Win ${win_pct.to_str()}% | Clues ${m.clues_used.to_str()}"
    streak_l = "Current streak: ${m.current_streak.to_str()} | Best streak: ${m.max_streak.to_str()} | Score: ${m.total_score.to_str()}"
    goal_l = "Level ${level_of(m).to_str()} (pool ${pool_level(m).to_str()}) | Quarter ${m.quarter_wins.to_str()}/${wins_to_clear.to_str()}W ${m.quarter_losses.to_str()}/${losses_to_fail_quarter.to_str()}L (clr ${m.quarters_cleared.to_str()} fail ${m.quarters_failed.to_str()}) | Win-next +${potential_score(m).to_str()}"
    lines = List.concat(
        [
            status_header(m),
            "--- STREAK & DISTRIBUTION ---",
            clip_ascii(summary, max_line_width),
            clip_ascii(streak_l, max_line_width),
            clip_ascii(goal_l, max_line_width),
            "Guess Distribution:",
        ],
        bars,
    )
    Str.join_with(List.concat(lines, [clip_ascii("> ${m.notice}", max_line_width), "Type 'stats' to close."]), "\n")
}

view_replay : Model -> Str
view_replay = |m| {
    filtered = Overlay.filter_attempts(m.timeline, m.replay_filter)
    dur = Overlay.duration_ticks(filtered)
    tick = Overlay.playhead_tick(m.replay_ctrl)
    play_st = if m.replay_ctrl.playing { "PLAY" } else { "PAUSE" }
    loop_st = if m.replay_ctrl.loop { "LOOP" } else { "ONCE" }
    ctrl_line = "Overlay: ${play_st} ${loop_st} | Tick ${tick.to_str()}/${dur.to_str()} | Spd ${m.replay_ctrl.speed_x100.to_str()}% | Filter ${filter_slug(m.replay_filter)}"
    samples = Overlay.sample_at(filtered, tick)
    ghost_lines = if List.len(samples) == 0 {
        ["  (No completed runs yet. Finish a round or switch via day/sprint.)"]
    } else {
        List.map(samples, |g| {
            st = Overlay.status_label(g.status)
            bar = progress_bar(g.x, 12)
            row = "  ${g.attempt_id} ${clip_ascii(g.label, 16)} ${bar} ${g.x.to_str()}% ${st} ${g.state}"
            clip_ascii(row, max_line_width)
        })
    }
    markers = Overlay.failure_markers(filtered, tick)
    marker_lines = if List.len(markers) == 0 {
        ["Failures <= tick ${tick.to_str()}: none"]
    } else {
        head = ["Failures <= tick ${tick.to_str()}:"]
        items = List.map(markers, |mk| {
            clip_ascii("  ! ${mk.attempt_id} @t${mk.tick.to_str()} (${mk.x.to_str()}%, ${mk.y.to_str()}G) ${mk.cause}", max_line_width)
        })
        List.concat(head, items)
    }
    ctrl_hint = "Cmd: replay play|pause|next|prev|seek <t>|speed <n>|loop on|off|filter <f>"
    lines = List.concat(
        [status_header(m), "--- REPLAY OVERLAY (id-replay-overlay) ---", clip_ascii(ctrl_line, max_line_width)],
        List.concat(ghost_lines, List.concat(marker_lines, [clip_ascii(ctrl_hint, max_line_width), clip_ascii("> ${m.notice}", max_line_width)])),
    )
    Str.join_with(lines, "\n")
}

view_legend : Model -> Str
view_legend = |m| {
    Str.join_with([
        status_header(m),
        "--- FEEDBACK & SCORING LEGEND ---",
        "  G (Exact)   : right letter in the right column (+20% overlay progress).",
        "  Y (Present) : right letter, wrong column, respecting answer duplicates.",
        "  . (Absent)  : no unused occurrence of this letter remains in answer.",
        "Scoring on Win:",
        "  Base        : (7 - guesses) * 100  (600 for 1/6, 100 for 6/6)",
        "  Hard mode   : +150 bonus (must keep G positions and Y letter counts)",
        "  No clue     : +100 bonus",
        "  Streak      : +25 per streak step beyond 1 (max +125)",
        "  Level       : +25 per level past 1 (max +100); level up every 2 wins,",
        "                sprint/next pool narrows to med (L2) then hard (L3+).",
        "                Loss-ease: each straight loss drops the pool a tier;",
        "                2+ straight losses grant a mercy second undo.",
        "  Undo        : -50 pts each from the win. Quitting pays 0; only a",
        "                natural 6-miss loss pays consolation (10/G + 5/Y,",
        "                capped +50), so giveup/forfeit cannot farm points.",
        "  Goal        : quarter race - 5 wins clears it, 3 losses fails it,",
        "                then a fresh quarter starts. [Next] skips banked",
        "                words, so it never re-deals a practice replay.",
        "Duplicate Example: answer 'MOMMY', guess 'MAMMA' => G.GG.",
        "  (Each A is absent: no unused A remains in the answer.)",
        "  Grade: S/A/B/C/D/F by avg of your last 5 scored rounds",
        "         (650/500/350/200/100), so a bad start never locks S away.",
        "  Practice: a word that already banked points replays for 0 pts,",
        "            streak/quarter/dist unchanged (no day/sprint farming).",
        clip_ascii("> ${m.notice}", max_line_width),
        "Type 'legend' to close.",
    ], "\n")
}

view_help : Model -> Str
view_help = |m| {
    Str.join_with([
        status_header(m),
        "--- DAILY LEXICON COMMANDS ---",
        "  <word> / guess <word>   Submit a 5-letter lowercase/uppercase guess",
        "  clue / hint / [Hint]    Reveal trivia clue (forfeits +100 no-clue)",
        "  undo / back / [Undo]    Take back last guess (-50 win pts each)",
        "  giveup / give up / quit Forfeit round: reveal word, +0 pts (no farm)",
        "  next / skip / [Next]    Next sprint word (started/clued round = forfeit)",
        "  hard [on|off]           Toggle hard mode (+150 win bonus)",
        "  day <n>                 Play UTC daily puzzle #n",
        "  seed <n>                Re-initialize session deterministically",
        "  sprint [n] / next       Play next puzzle from 96-word curated pool",
        "  replay / overlay        Toggle multi-attempt ghost replay overlay",
        "  replay play|pause|next|prev|seek <t>|step <d>|speed <n>",
        "  replay loop on|off|filter all|wins|fails|last<n>",
        "  stats / dist            Toggle streak & guess distribution histogram",
        "  legend | help | ?       Toggle scoring legend or this help screen",
        "  records | reset/[Reset] Export JSON records or reset current seed",
        "  Buttons: row in header is state-aware; press it or type it verbatim",
        "           (same parser for buttons, text box, and terminal).",
        "  Practice words (already banked) score 0; grade is in the header.",
        clip_ascii("> ${m.notice}", max_line_width),
    ], "\n")
}

view : Model -> Str
view = |m| {
    if m.inspect == "records" {
        records(m)
    } else if m.inspect == "help" {
        view_help(m)
    } else if m.inspect == "legend" {
        view_legend(m)
    } else if m.inspect == "stats" {
        view_stats(m)
    } else if m.inspect == "replay" {
        view_replay(m)
    } else {
        view_main(m)
    }
}

stdio_view : Model -> Str
stdio_view = |m| if m.inspect == "records" { records(m) } else { view(m) }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| OptionalCap.fallback_on_refused(Unavailable, "{}")

# ---------------------------------------------------------------------------
# JSON Export (records)
# ---------------------------------------------------------------------------

records : Model -> Str
records = |m| {
    guess_count = List.len(m.rows)
    won_bool = m.status == Won
    verified = daily_replay_ok(m)
    guesses_json = Str.join_with(List.map(m.rows, |r| JsonText.quote(r.guess)), ",")
    dist_json = Str.join_with(List.map(m.dist, |v| v.to_str()), ",")
    overlay_json = Overlay.encode_json(m.timeline)
    answer_json = if m.status == Playing { "null" } else { JsonText.quote(m.answer) }
    outcome_str = status_slug(m.status)
    summary = "Daily Lexicon ${mode_slug(m.mode)} #${m.day.to_str()} ${outcome_str}, attempts ${guess_count.to_str()}/6, streak ${m.current_streak.to_str()}, score ${m.total_score.to_str()}"
    app_result = Str.join_with([
        "{\"app_id\":\"daily-lexicon\"",
        "\"result_kind\":\"completion\"",
        "\"players\":[\"p1\"]",
        "\"score\":${m.total_score.to_str()}",
        "\"outcome\":${JsonText.quote(outcome_str)}",
        "\"summary\":${JsonText.quote(summary)}}",
    ], ",")
    Str.join_with([
        "{\"app_id\":\"daily-lexicon\"",
        "\"seed\":${m.seed.to_str()}",
        "\"day\":${m.day.to_str()}",
        "\"mode\":${JsonText.quote(mode_slug(m.mode))}",
        "\"round\":${m.round.to_str()}",
        "\"hard_mode\":${if m.hard_mode { "true" } else { "false" }}",
        "\"clue_revealed\":${if m.clue_revealed { "true" } else { "false" }}",
        "\"attempts\":${guess_count.to_str()}",
        "\"won\":${if won_bool { "true" } else { "false" }}",
        "\"status\":${JsonText.quote(outcome_str)}",
        "\"answer\":${answer_json}",
        "\"streak\":${m.current_streak.to_str()}",
        "\"max_streak\":${m.max_streak.to_str()}",
        "\"games_played\":${m.games_played.to_str()}",
        "\"games_won\":${m.games_won.to_str()}",
        "\"games_lost\":${m.games_lost.to_str()}",
        "\"clues_used\":${m.clues_used.to_str()}",
        "\"round_score\":${m.round_score.to_str()}",
        "\"level\":${level_of(m).to_str()}",
        "\"pool_level\":${pool_level(m).to_str()}",
        "\"goal_progress\":${m.quarter_wins.to_str()}",
        "\"quarter_losses\":${m.quarter_losses.to_str()}",
        "\"quarters_cleared\":${m.quarters_cleared.to_str()}",
        "\"quarters_failed\":${m.quarters_failed.to_str()}",
        "\"loss_streak\":${m.loss_streak.to_str()}",
        "\"recent_scores\":[${Str.join_with(List.map(m.recent_scores, |v| v.to_str()), ",")}]",
        "\"grade_avg\":${grade_avg(m).to_str()}",
        "\"potential_score\":${potential_score(m).to_str()}",
        "\"practice\":${if is_practice(m) { "true" } else { "false" }}",
        "\"grade\":${JsonText.quote(grade_of(m))}",
        "\"undos_used\":${m.undos_used.to_str()}",
        "\"score\":${m.total_score.to_str()}",
        "\"daily_verified\":${if verified { "true" } else { "false" }}",
        "\"guesses\":[${guesses_json}]",
        "\"distribution\":[${dist_json}]",
        "\"overlay_attempts\":${List.len(m.timeline.attempts).to_str()}",
        "\"replay_overlay\":${overlay_json}",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore (DL1:<seed>:<count>:<tape>)
# ---------------------------------------------------------------------------

snapshot : Model -> Str
snapshot = |m| {
    count = List.len(m.command_log)
    tape = Str.join_with(m.command_log, ";")
    "DL1:${m.seed.to_str()}:${count.to_str()}:${tape}"
}

restore : Str -> Model
restore = |raw| {
    match Str.split_on(raw, ":") {
        ["DL1", seed_str, count_str, tape] => {
            match (RocText.canonical_u64(seed_str), RocText.canonical_u64(count_str)) {
                (Ok(seed), Ok(count)) => {
                    if seed >= max_seed or count > max_command_log {
                        init(0)
                    } else if count == 0 {
                        if tape == "" { init(seed) } else { init(0) }
                    } else {
                        cmds = Str.split_on(tape, ";")
                        if List.len(cmds) != count or List.any(cmds, |c| c == "") {
                            init(0)
                        } else {
                            # Each tape entry must either record its
                            # canonical form, or be a legacy junk/error
                            # entry that is now an ERROR zero-change
                            # no-op. reset/seed/tick were never recorded
                            # by any build, so a tape holding one is
                            # forged and rejected whole.
                            checked = List.fold(cmds, { model: init(seed), ok: Bool.True }, |acc, cmd| {
                                canon = canonicalise(cmd)
                                if canon == "" or canon == "tick" or canon == "reset" or canon == "seed" or Str.starts_with(canon, "seed ") {
                                    { model: acc.model, ok: Bool.False }
                                } else {
                                    next = update(acc.model, 1, cmd)
                                    recorded = List.len(next.command_log) == List.len(acc.model.command_log) + 1 and
                                        (List.last(next.command_log) ?? "") == canon
                                    error_noop = List.len(next.command_log) == List.len(acc.model.command_log) and
                                        Str.starts_with(next.notice, "ERROR:") and
                                        snapshot(next) == snapshot(acc.model)
                                    { model: next, ok: acc.ok and (recorded or error_noop) }
                                }
                            })
                            if checked.ok and checked.model.seed == seed { checked.model } else { init(0) }
                        }
                    }
                }
                _ => init(0)
            }
        }
        _ => init(0)
    }
}

play : Model, List(Str) -> Model
play = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

same_model : Model, Model -> Bool
same_model = |a, b| {
    snapshot(a) == snapshot(b) and
        records(a) == records(b) and
        view(a) == view(b) and
        a.seed == b.seed and
        a.day == b.day and
        a.mode == b.mode and
        a.answer == b.answer and
        a.status == b.status and
        a.hard_mode == b.hard_mode and
        a.clue_revealed == b.clue_revealed and
        a.current_streak == b.current_streak and
        a.max_streak == b.max_streak and
        a.total_score == b.total_score and
        a.undos_used == b.undos_used and
        a.notice == b.notice
}

all_lines_within : Str, U64 -> Bool
all_lines_within = |text, max_cols|
    List.all(Str.split_on(text, "\n"), |line| List.len(Str.to_utf8(line)) <= max_cols)

no_escape_bytes : Str -> Bool
no_escape_bytes = |text| !List.any(Str.to_utf8(text), |b| b == 27)

# ---------------------------------------------------------------------------
# Authored Expect Tests (49 tests + Lane RE/XZ)
# ---------------------------------------------------------------------------

# 1. Init defaults: seed 0 -> day 0 ("amber"), DailyMode, playing, 0 guesses.
expect {
    s = init(0)
    s.seed == 0 and s.day == 0 and s.mode == DailyMode and s.answer == "amber" and
        s.status == Playing and List.len(s.rows) == 0 and !s.hard_mode and !s.clue_revealed
}

# 2. Seed normalization wraps mod 1_000_000 and stays strictly deterministic.
expect {
    init(1000007).seed == 7 and
        init(1000007).answer == Daily.solution(7) and
        same_model(init(42), init(42)) and
        init(0).answer != init(1).answer
}

# 3. `seed <n>` command switches session seed and resets command tape cleanly.
expect {
    s = play(init(0), ["crane", "seed 10", "clue"])
    s.seed == 10 and s.day == 10 and s.answer == "ember" and
        List.len(s.rows) == 0 and s.clue_revealed and
        snapshot(s) == "DL1:10:1:clue"
}

# 4. Invalid `seed` arguments are rejected without corrupting current state.
expect {
    s0 = update(init(5), 1, "crane")
    s1 = update(s0, 1, "seed abc")
    s2 = update(s0, 1, "seed 01")
    s3 = update(s0, 1, "seed")
    s1.seed == 5 and List.len(s1.rows) == 1 and
        s2.seed == 5 and List.len(s2.rows) == 1 and
        s3.seed == 5 and List.len(s3.rows) == 1
}

# 5. Curated word_bank has 96 unique valid 5-letter lowercase ASCII entries.
expect {
    n = List.len(word_bank)
    all_valid = List.all(word_bank, |e| is_five_lower_ascii(e.word) and e.clue != "" and e.category != "")
    unique_count = List.len(List.fold(word_bank, [], |acc, e| if List.any(acc, |w| w == e.word) { acc } else { List.append(acc, e.word) }))
    n == 96 and all_valid and unique_count == 96
}

# 6. First 32 entries of word_bank match Daily.solution(0..31) verbatim.
expect {
    indices = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31]
    List.all(indices, |i| entry_at(i).word == Daily.solution(i))
}

# 7. Exact feedback on matching word produces GGGGG and wins round.
expect {
    s = update(init(0), 1, "amber")
    row = List.first(s.rows)
    s.status == Won and
        match row {
            Ok(r) => r.marks_str == "GGGGG" and r.exact_count == 5 and r.present_count == 0
            Err(_) => Bool.False
        }
}

# 8. Duplicate-letter feedback: answer "amber", guess "abbey" => exact B claims the only B.
expect {
    s = update(init(0), 1, "abbey")
    match List.first(s.rows) {
        Ok(r) => r.marks_str == "G.GG."
        Err(_) => Bool.False
    }
}

# 9. Duplicate-letter feedback: answer "apart" (day 1), guess "aaaaa" => only 2 A's awarded.
expect {
    s = update(init(1), 1, "aaaaa")
    match List.first(s.rows) {
        Ok(r) => r.marks_str == "G.G.."
        Err(_) => Bool.False
    }
}

# 10. Duplicate-letter feedback: answer "ember" (day 10), guess "eerie" => left-to-right residual.
expect {
    s = update(init(10), 1, "eerie")
    match List.first(s.rows) {
        Ok(r) => r.marks_str == "GYY.."
        Err(_) => Bool.False
    }
}

# 11. Duplicate-letter feedback: sprint word "cocoa" (60) vs guess "coach".
expect {
    s0 = update(init(0), 1, "sprint 60") # cocoa
    s1 = update(s0, 1, "coach")
    s0.answer == "cocoa" and
        match List.first(s1.rows) {
            Ok(r) => r.marks_str == "GGYY."
            Err(_) => Bool.False
        }
}

# 12. Duplicate-letter feedback: sprint word "cocoa" vs guess "cacao" and "fluff" (72) vs "faffs".
expect {
    s_cocoa = play(init(0), ["sprint 60", "cacao"])
    s_fluff = play(init(0), ["sprint 72", "faffs"])
    s_fluff.answer == "fluff" and
        match (List.first(s_cocoa.rows), List.first(s_fluff.rows)) {
            (Ok(r1), Ok(r2)) => r1.marks_str == "GYG.Y" and r2.marks_str == "G.YG."
            _ => Bool.False
        }
}

# 13. Uppercase guesses are normalized cleanly; `guess <word>` works for reserved verbs.
expect {
    s1 = update(init(0), 1, "AMBER")
    s2 = update(init(0), 1, "guess stats")
    s1.status == Won and List.len(s2.rows) == 1
}

# 14. Invalid guesses (short, long, digits, punctuation) are rejected without consuming a turn.
expect {
    s = play(init(0), ["cat", "abcdef", "12345", "ab!de", "guess 99"])
    List.len(s.rows) == 0 and s.status == Playing and Str.contains(s.notice, "No turn used")
}

# 15. Loss detection after 6 incorrect guesses reveals answer and sets streak to 0.
expect {
    s = play(init(0), ["slate", "crane", "flint", "quilt", "woven", "tulip"])
    s.status == Lost and List.len(s.rows) == 6 and
        s.games_played == 1 and s.games_lost == 1 and s.current_streak == 0 and
        Str.contains(s.notice, "AMBER")
}

# 16. Extra guesses after win or loss are ignored without altering row count or stats.
expect {
    won = play(init(0), ["amber", "crane", "slate"])
    lost = play(init(0), ["slate", "crane", "flint", "quilt", "woven", "tulip", "amber"])
    List.len(won.rows) == 1 and won.games_won == 1 and
        List.len(lost.rows) == 6 and lost.games_lost == 1
}

# 17. Streak tracking increments across consecutive wins, preserves max_streak after a loss.
expect {
    s1 = play(init(0), ["amber", "day 1", "apart", "day 2", "basil"])
    s2 = play(s1, ["day 3", "slate", "crane", "flint", "quilt", "woven", "tulip"])
    s1.games_won == 3 and s1.current_streak == 3 and s1.max_streak == 3 and
        s2.games_played == 4 and s2.games_lost == 1 and s2.current_streak == 0 and s2.max_streak == 3
}

# 18. Guess distribution buckets count wins in rows 1..6 accurately.
expect {
    s = play(init(0), [
        "amber", # win in 1
        "day 1", "crane", "apart", # win in 2
        "day 2", "crane", "slate", "basil", # win in 3
    ])
    s.dist == [1, 1, 1, 0, 0, 0]
}

# 19. Trivia clue reveals category, difficulty, clue text, and forfeits no-clue bonus.
expect {
    s_no_clue = update(init(0), 1, "amber")
    s_clue = play(init(0), ["clue", "amber"])
    s_double = play(init(0), ["clue", "clue"])
    s_clue.clue_revealed and s_clue.clues_used == 1 and s_double.clues_used == 1 and
        Str.contains(view(s_clue), "Fossilized tree resin") and
        s_no_clue.total_score == s_clue.total_score + 100
}

# 20. Hard mode enforces Exact (G) position lock without consuming a turn on violation.
expect {
    s0 = play(init(0), ["hard on", "apple"]) # A=G(0), E=Y
    bad = update(s0, 1, "crate") # missing A at pos 1
    good = update(s0, 1, "amber")
    bad.hard_mode and List.len(bad.rows) == 1 and Str.contains(bad.notice, "pos 1 must be 'A'") and
        good.status == Won
}

# 21. Hard mode enforces Present (Y) letter reuse and awards +150 bonus on win.
expect {
    s0 = play(init(0), ["hard on", "ramen"]) # A=Y, M=Y, E=Y, R=Y
    bad = update(s0, 1, "solid") # misses R/A/M/E
    std_win = update(init(0), 1, "amber")
    hard_win = play(init(0), ["hard", "amber"])
    List.len(bad.rows) == 1 and Str.contains(bad.notice, "Hard mode:") and
        hard_win.round_score == std_win.round_score + 150
}

# 22. Hard mode duplicate count check: day 1 "apart" requires 2 A's after "alarm".
expect {
    s0 = play(init(1), ["hard", "alarm"]) # A(0)=G, A(2)=G -> 2 A's required
    bad = update(s0, 1, "apply") # only 1 A
    List.len(bad.rows) == 1 and Str.contains(bad.notice, "No turn used")
}

# 23. `day <n>` switches daily puzzle using Daily.solution(n) and archives partial run.
expect {
    s = play(init(0), ["crane", "day 5"])
    s.mode == DailyMode and s.day == 5 and s.answer == Daily.solution(5) and
        List.len(s.rows) == 0 and List.len(s.timeline.attempts) == 1
}

# 24. `sprint` and `next` advance through curated 96-word pool deterministically.
expect {
    s1 = update(init(0), 1, "sprint 32") # abbey
    s2 = update(s1, 1, "next")
    s1.mode == SprintMode and s1.answer == "abbey" and
        s2.mode == SprintMode and s2.round == 3 and is_five_lower_ascii(s2.answer)
}

# 25. Daily.replay verification holds true across completed and active DailyMode rounds.
expect {
    s1 = play(init(0), ["crane", "slate"])
    s2 = update(s1, 1, "amber")
    daily_replay_ok(s1) and daily_replay_ok(s2) and
        Str.contains(records(s2), "\"daily_verified\":true")
}

# 26. Replay overlay records won and failed runs with id.replay-overlay/v1 schema.
expect {
    s = play(init(0), [
        "crane", "amber", # r1: cleared in 2
        "day 1", "slate", "crane", "flint", "quilt", "woven", "tulip", # r2: failed in 6
    ])
    ov_json = Overlay.encode_json(s.timeline)
    List.len(s.timeline.attempts) == 2 and
        Str.contains(ov_json, "\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(ov_json, "\"kind\":\"cleared\"") and
        Str.contains(ov_json, "\"kind\":\"failed\"") and
        Str.contains(ov_json, "out_of_guesses") and !Str.contains(ov_json, "apart")
}

# 27. Replay overlay filtering compares WinnersOnly vs FailuresOnly vs LastN.
expect {
    s = play(init(0), [
        "amber", # win
        "day 1", "slate", "crane", "flint", "quilt", "woven", "tulip", # fail
        "day 2", "basil", # win
    ])
    wins = Overlay.filter_attempts(s.timeline, WinnersOnly)
    fails = Overlay.filter_attempts(s.timeline, FailuresOnly)
    last1 = Overlay.filter_attempts(s.timeline, LastN(1))
    List.len(wins.attempts) == 2 and List.len(fails.attempts) == 1 and List.len(last1.attempts) == 1
}

# 28. Replay overlay playback commands (seek, step, speed, loop, filter) update view & state.
expect {
    s0 = play(init(0), ["crane", "amber", "replay", "replay seek 1", "replay speed 200", "replay loop on", "replay filter wins"])
    v = view(s0)
    Overlay.playhead_tick(s0.replay_ctrl) == 1 and
        s0.replay_ctrl.speed_x100 == 200 and
        s0.replay_ctrl.loop and
        s0.replay_filter == WinnersOnly and
        Str.contains(v, "REPLAY OVERLAY") and
        Str.contains(v, "LOOP") and
        Str.contains(v, "Spd 200%")
}

# 29. Replay overlay failure markers surface at exact failure tick.
expect {
    s = play(init(0), ["slate", "crane", "flint", "quilt", "woven", "tulip", "replay seek 3"])
    early = Overlay.failure_markers(s.timeline, 3)
    late = Overlay.failure_markers(s.timeline, 6)
    List.len(early) == 0 and List.len(late) == 1
}

# 30. `records` JSON includes app_result, completion, attempts, won, streak, replay_overlay.
expect {
    s = play(init(0), ["crane", "amber"])
    rec = records(s)
    Str.contains(rec, "\"app_id\":\"daily-lexicon\"") and
        Str.contains(rec, "\"app_result\"") and
        Str.contains(rec, "\"result_kind\":\"completion\"") and
        Str.contains(rec, "\"attempts\":2") and
        Str.contains(rec, "\"won\":true") and
        Str.contains(rec, "\"streak\":1") and
        Str.contains(rec, "\"replay_overlay\":{\"schema\":\"id.replay-overlay/v1\"")
}

# 31. `records` masks target word as null while Playing, reveals on Won/Lost.
expect {
    playing = update(init(0), 1, "crane")
    won = update(playing, 1, "amber")
    Str.contains(records(playing), "\"answer\":null") and
        Str.contains(records(won), "\"answer\":\"amber\"")
}

# 32. Canonical DL1: snapshot/restore round-trips initial and complex multi-round states.
expect {
    s0 = init(0)
    s1 = play(init(17), ["clue", "crane", "hard on", "day 0", "amber", "sprint 32", "abbey", "stats"])
    Str.starts_with(snapshot(s0), "DL1:0:0:") and
        Str.starts_with(snapshot(s1), "DL1:17:") and
        same_model(restore(snapshot(s0)), s0) and
        same_model(restore(snapshot(s1)), s1)
}

# 33. Malformed DL1 snapshots fall back cleanly to init(0).
expect {
    same_model(restore(""), init(0)) and
        same_model(restore("garbage"), init(0)) and
        same_model(restore("DL2:0:0:"), init(0)) and
        same_model(restore("DL1:01:0:"), init(0)) and
        same_model(restore("DL1:0:2:clue"), init(0)) and
        same_model(restore("DL1:0:0:extra"), init(0)) and
        same_model(restore("DL1:1000000:0:"), init(0)) and
        same_model(restore("DL1:0:1:"), init(0))
}

# 34. `stdio_program` toggles raw JSON records output on "records" and back to view.
expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "records")
    m2 = stdio_update(m1, "records")
    m3 = stdio_update(m1, "help")
    Str.contains(stdio_view(m1), "\"app_result\"") and
        Str.contains(stdio_view(m2), "DAILY LEXICON") and
        Str.contains(stdio_view(m3), "DAILY LEXICON COMMANDS")
}

# 35. Escape-free ASCII (no 0x1B) and <= 78 columns across ALL views and states.
expect {
    s0 = init(0)
    s_play = play(s0, ["clue", "crane", "abbey"])
    s_won = update(s_play, 1, "amber")
    s_lost = play(init(2), ["slate", "crane", "flint", "quilt", "woven", "tulip"])
    views = [
        view(s0),
        view(s_play),
        view(s_won),
        view(s_lost),
        view(update(s_lost, 1, "stats")),
        view(update(s_lost, 1, "replay")),
        view(update(s_lost, 1, "legend")),
        view(update(s_lost, 1, "help")),
    ]
    List.all(views, |v| no_escape_bytes(v) and all_lines_within(v, 78))
}

# 36. Layout matches view, wants is the empty document, and `reset` restores seed state.
expect {
    s = play(init(9), ["clue", "crane"])
    reset_s = update(s, 1, "reset")
    layout(s, 80, 24) == view(s) and
        wants(s) == "{}" and
        reset_s.seed == 9 and
        List.len(reset_s.rows) == 0 and
        !reset_s.clue_revealed
}

# 37. Aliases and [Button] labels canonicalise to tape tokens; legacy alias
# tapes still restore via the canonical-tape comparison.
expect {
    s = play(init(0), ["[Hint]", "[Undo]"])
    g = play(init(0), ["crane", "give up"])
    snapshot(s) == "DL1:0:1:clue" and s.clue_revealed and Str.starts_with(s.notice, "ERROR:") and
        g.status == Lost and g.games_lost == 1 and Str.contains(snapshot(g), "giveup") and
        Str.contains(g.notice, "AMBER") and
        restore("DL1:0:1:hint").clue_revealed and
        restore("DL1:0:2:crane;give up").status == Lost
}

# 38. Undo takes back one guess per round at -50 win pts and rebuilds Daily state.
expect {
    s = play(init(0), ["crane", "undo", "amber"])
    twice = play(init(0), ["crane", "undo", "slate", "undo"])
    after_win = update(s, 1, "undo")
    s.status == Won and List.len(s.rows) == 1 and s.undos_used == 1 and
        s.round_score == 650 and daily_replay_ok(play(init(0), ["crane", "undo"])) and
        List.len(twice.rows) == 1 and twice.undos_used == 1 and
        Str.contains(twice.notice, "already used") and
        List.len(after_win.rows) == 1 and after_win.games_won == 1
}

# 39. Abandoning a started round via next/day/sprint is a forfeit (+0), not a free skip.
expect {
    s = play(init(0), ["amber", "day 1", "crane", "next"])
    bare = update(init(0), 1, "giveup")
    s.games_played == 2 and s.games_lost == 1 and s.current_streak == 0 and
        s.total_score == 700 and Str.contains(s.notice, "Forfeited 'APART'") and
        bare.status == Lost and bare.games_lost == 1 and bare.round_score == 0
}

# 40. Exploits closed: late hard-mode, duplicate guesses, clue after finish.
expect {
    late_hard = play(init(0), ["crane", "hard on"])
    dup = play(init(0), ["crane", "crane"])
    late_clue = play(init(0), ["amber", "clue"])
    !late_hard.hard_mode and Str.contains(late_hard.notice, "before your first guess") and
        List.len(dup.rows) == 1 and Str.contains(dup.notice, "Already guessed") and
        late_clue.clues_used == 0 and !late_clue.clue_revealed
}

# 41. Live scoring: potential win-next points, goal/button rows, loss consolation.
expect {
    start = init(0)
    mid = update(start, 1, "crane")
    lost = play(init(0), ["slate", "crane", "flint", "quilt", "woven", "tulip"])
    potential_score(start) == 700 and potential_score(mid) == 600 and
        Str.contains(view(mid), "GOAL: quarter 0/5 wins, 0/3 losses") and
        Str.contains(view(mid), "Win-next +600") and
        Str.contains(view(mid), "[Hint] [Undo] [Give Up] [Next] [Stats] [Legend] [Help] [Reset]") and
        lost.round_score == 15 and lost.total_score == 15
}

# 42. Play to completion: five wins clear the quarter, level bonus applies,
# and [Next] then deals an escalated (hard-pool) sprint word.
expect {
    s = play(init(0), [
        "amber", "day 1", "apart", "day 2", "basil",
        "day 3", "birch", "day 4", "brisk",
    ])
    nxt = update(s, 1, "[Next]")
    s.games_won == 5 and s.round_score == 850 and level_of(s) == 3 and
        Str.contains(s.notice, "QUARTER CLEARED") and
        Str.contains(records(s), "\"quarters_cleared\":1") and
        Str.contains(records(s), "\"goal_progress\":0") and
        nxt.status == Playing and nxt.mode == SprintMode and
        current_entry(nxt).difficulty == "hard"
}

# 43. Snapshot roundtrip across the new mechanics; tape holds canonical tokens only.
expect {
    s = play(init(3), ["hint", "crane", "undo", "slate", "give up", "next", "clue"])
    same_model(restore(snapshot(s)), s) and
        !Str.contains(snapshot(s), "hint") and
        !Str.contains(snapshot(s), "give up")
}

# 44. Escalation: Level 2 sprint/next draws med/hard only; state-aware
# buttons deck on every view (replay swaps in its playback deck, no [Hint]).
expect {
    s = play(init(0), ["amber", "day 1", "apart", "next"])
    main_v = view(s)
    help_v = view(update(s, 1, "help"))
    stats_v = view(update(s, 1, "stats"))
    replay_v = view(update(s, 1, "replay"))
    views = [main_v, help_v, stats_v, replay_v]
    play_deck = "Buttons: [Hint] [Hard On] [Give Up] [Next] [Stats] [Legend] [Help] [Reset]"
    level_of(s) == 2 and current_entry(s).difficulty != "easy" and
        List.all([main_v, help_v, stats_v], |v| Str.contains(v, play_deck)) and
        Str.contains(replay_v, "Buttons: [Replay Play] [Replay Pause] [Replay Next] [Replay Prev] [Replay]") and
        !Str.contains(replay_v, "[Hint]") and
        List.all(views, |v| no_escape_bytes(v) and all_lines_within(v, 78))
}

# Lane RE: button hint + guesses-left board header.
expect Str.contains(view(init(1)), "Buttons: [Hint] [Hard On]") and Str.contains(view(init(1)), "6 left")

# 45. XZ anti-farm: repeat known word via day selector is practice (win+lose).
expect {
    farm_win = play(init(0), ["amber", "day 0"])
    farm_win2 = update(farm_win, 1, "amber")
    farm_lose = play(init(0), ["crane", "giveup", "day 0", "crane", "giveup"])
    potential_score(farm_win) == 0 and is_practice(farm_win) and
        Str.contains(farm_win.notice, "PRACTICE") and
        farm_win2.status == Won and farm_win2.round_score == 0 and
        farm_win2.games_won == 1 and farm_win2.total_score == 700 and
        farm_win2.current_streak == 1 and
        farm_lose.games_lost == 1 and farm_lose.round_score == 0 and
        farm_lose.total_score == 0 and
        Str.contains(records(farm_win), "\"practice\":true")
}

# 46. XZ Buttons: state-aware verbatim deck; every label parses as shown.
expect {
    start = init(0)
    mid = update(start, 1, "crane")
    clued = update(start, 1, "clue")
    won = update(start, 1, "amber")
    replay_v = update(won, 1, "[Replay]")
    Str.contains(view(start), "Buttons: [Hint] [Hard On] [Give Up] [Next] [Stats] [Legend] [Help] [Reset]") and
        !Str.contains(view(start), "[Undo]") and
        Str.contains(view(mid), "Buttons: [Hint] [Undo] [Give Up] [Next] [Stats] [Legend] [Help] [Reset]") and
        !Str.contains(view(clued), "[Hint]") and
        Str.contains(view(won), "Buttons: [Next] [Replay] [Stats] [Legend] [Help] [Reset]") and
        Str.contains(view(replay_v), "Buttons: [Replay Play]") and
        update(start, 1, "[Hard On]").hard_mode and Str.contains(view(update(start, 1, "[Hard On]")), "[Hard Off]") and
        Str.contains(update(replay_v, 1, "[Replay Play]").notice, "Replay playing") and
        update(won, 1, "[Next]").status == Playing
}

# 47. XZ GOAL/DANGER/grade feedback; win and lose both reach completion.
expect {
    start = init(0)
    last = play(start, ["slate", "crane", "flint", "quilt", "woven"])
    won = update(start, 1, "amber")
    lost = update(last, 1, "tulip")
    Str.contains(view(start), "GOAL: quarter 0/5 wins, 0/3 losses") and
        Str.contains(view(start), "DANGER: 6 misses") and
        Str.contains(view(last), "DANGER: LAST guess") and
        won.status == Won and grade_of(won) == "S" and
        Str.contains(view(won), "GRADE: S") and Str.contains(view(won), "SCORE: 700") and
        lost.status == Lost and grade_of(lost) == "F" and
        Str.contains(view(lost), "DANGER: streak reset")
}

# 48. XZ strict arity + delimiter canonicalisation: no silent/divergent input.
expect {
    start = init(0)
    bad_clue = update(start, 1, "clue please")
    bad_guess = update(start, 1, "guess amber extra")
    bad_next = update(update(start, 1, "crane"), 1, "next please")
    semi = update(start, 1, "amber;")
    !bad_clue.clue_revealed and Str.contains(bad_clue.notice, "Usage: clue") and
        List.len(bad_guess.rows) == 0 and Str.contains(bad_guess.notice, "Usage: guess") and
        bad_next.status == Playing and List.len(bad_next.rows) == 1 and
        semi.status == Won and snapshot(semi) == "DL1:0:1:amber" and
        same_model(restore(snapshot(semi)), semi)
}

# 49. XZ tape-full freeze: snapshot cannot silently truncate; reset recovers.
expect {
    full = play(init(0), List.repeat("help", 240))
    blocked = update(full, 1, "crane")
    List.len(full.command_log) == 240 and
        List.len(blocked.rows) == 0 and
        Str.contains(blocked.notice, "Tape full") and
        snapshot(blocked) == snapshot(full) and
        List.len(update(blocked, 1, "reset").command_log) == 0
}

# 50. AAJ junk input: ERROR feedback, zero state change (snapshot/records/
# inspect/score identical), no raw echo (escape bytes / long junk stay safe).
expect {
    start = play(init(0), ["crane", "stats"])
    junk1 = update(start, 1, "frobnicate the widget please")
    junk2 = update(start, 1, "clue please")
    junk3 = update(start, 1, "")
    esc = update(start, 1, "bad\u(001b)[31mcommand here")
    long = update(start, 1, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa bbbb")
    Str.starts_with(junk1.notice, "ERROR:") and
        snapshot(junk1) == snapshot(start) and records(junk1) == records(start) and
        junk1.inspect == start.inspect and junk1.total_score == start.total_score and
        List.len(junk1.rows) == 1 and
        snapshot(junk2) == snapshot(start) and !junk2.clue_revealed and
        Str.starts_with(junk3.notice, "ERROR:") and snapshot(junk3) == snapshot(start) and
        no_escape_bytes(view(esc)) and all_lines_within(view(long), 78)
}

# 51. AAJ clue-shop / undo-shop closed: switching after seeing the clue or
# spending an undo forfeits (+0, streak/quarter loss), like a started round.
expect {
    clue_shop = play(init(0), ["amber", "day 1", "clue", "next"])
    undo_shop = play(init(0), ["crane", "undo", "next"])
    clue_shop.games_played == 2 and clue_shop.games_lost == 1 and
        clue_shop.current_streak == 0 and clue_shop.quarter_losses == 1 and
        Str.contains(clue_shop.notice, "Forfeited") and
        undo_shop.games_lost == 1 and undo_shop.total_score == 0 and
        Str.contains(undo_shop.notice, "Forfeited")
}

# 52. AAJ quit pays 0 (no consolation farm); natural 6-miss loss still pays.
expect {
    quit = play(init(0), ["abbey", "giveup"])
    natural = play(init(0), ["slate", "crane", "flint", "quilt", "woven", "tulip"])
    quit.round_score == 0 and quit.total_score == 0 and
        Str.contains(quit.notice, "no consolation") and
        natural.round_score == 15 and natural.total_score == 15
}

# 53. AAJ quarter lose-to-completion + loss-ease mercy: 3 losses fail the
# quarter and reset it; 2 straight losses grant a second undo.
expect {
    failed = play(init(0), ["giveup", "day 1", "giveup", "day 2", "giveup"])
    mercy = play(init(0), ["giveup", "day 1", "giveup", "day 2", "crane", "undo", "slate", "undo"])
    failed.quarters_failed == 1 and failed.quarter_losses == 0 and
        failed.quarter_wins == 0 and Str.contains(failed.notice, "QUARTER LOST") and
        mercy.loss_streak == 2 and undos_allowed(mercy) == 2 and
        mercy.undos_used == 2 and List.len(mercy.rows) == 0
}

# 54. AAJ escalation win-up / loss-ease pool: level 3 hard pool drops a tier
# per straight loss; [Next] skips banked words (no identical practice deal).
expect {
    wins4 = play(init(0), ["amber", "day 1", "apart", "day 2", "basil", "day 3", "birch"])
    hard_next = update(wins4, 1, "next")
    eased = play(wins4, ["day 4", "giveup", "next"])
    eased2 = play(eased, ["giveup", "next"])
    fresh = play(init(0), ["amber", "next"])
    level_of(wins4) == 3 and current_entry(hard_next).difficulty == "hard" and
        pool_level(eased) == 2 and current_entry(eased).difficulty != "easy" and
        pool_level(eased2) == 1 and undos_allowed(eased2) == 2 and
        fresh.answer != "amber" and !is_practice(fresh)
}

# 55. AAJ grade recovery: recent-form grade reaches S after a losing start
# (session average would still be far below the S threshold).
expect {
    s = play(init(0), [
        "giveup", "day 1", "giveup", "day 2", "giveup", "day 3", "giveup", "day 4", "giveup",
        "day 5", "charm", "day 6", "coral", "day 7", "crane", "day 8", "daisy", "day 9", "drape",
    ])
    grade_of(s) == "S" and grade_avg(s) >= 650 and
        s.total_score / s.games_played < 650 and
        Str.contains(view(s), "GRADE: S")
}

# 56. AAJ oracle leaks removed: no category/difficulty preview before the
# clue, legend example is not a pool word, overlay label/cause carry no
# answer (only the player's own guesses appear in frames).
expect {
    start = init(0)
    won = update(start, 1, "amber")
    sprinted = update(start, 1, "sprint 40")
    !Str.contains(view(start), "Nature") and
        !Str.contains(sprinted.notice, "/") and
        !Str.contains(view(update(start, 1, "legend")), "AMBER") and
        !Str.contains(Overlay.encode_json(won.timeline), "\"amber\"") and
        Str.contains(view(start), "SCORE: 0") and
        Str.contains(view(start), "GRADE: -") and
        update(start, 1, "[Legend]").inspect == "legend"
}

# 57. AAJ legacy snapshots preserved: alias + recorded-junk tapes restore;
# forged reset/seed tapes (never recorded by any build) are rejected.
expect {
    legacy_junk = restore("DL1:0:3:clue please;crane;amber")
    legacy_alias = restore("DL1:0:2:hint;amber")
    legacy_junk.status == Won and snapshot(legacy_junk) == "DL1:0:2:crane;amber" and
        legacy_alias.status == Won and legacy_alias.clue_revealed and
        same_model(restore("DL1:0:2:amber;reset"), init(0)) and
        same_model(restore("DL1:0:1:seed 5"), init(0)) and
        same_model(restore(snapshot(legacy_junk)), legacy_junk)
}

# 58. AAJ replay junk validated: out-of-range speed/filter are ERROR
# zero-change; in-range values still apply.
expect {
    start = play(init(0), ["amber", "replay"])
    bad_speed = update(start, 1, "replay speed 99999")
    bad_filter = update(start, 1, "replay filter last0")
    good = update(start, 1, "replay speed 200")
    Str.starts_with(bad_speed.notice, "ERROR:") and snapshot(bad_speed) == snapshot(start) and
        Str.starts_with(bad_filter.notice, "ERROR:") and snapshot(bad_filter) == snapshot(start) and
        good.replay_ctrl.speed_x100 == 200
}
