import kit.Commands
import kit.Panel
import textkit.AsciiWords
import util.Workspace
import lib.RocText
import primitives.OptionalCap

App := {}.{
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
    program = Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

Model : {
    input : Str,
    saved : List(Str),
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    game_level : U64,
    game_score : U64,
    game_lives : U64,
    game_tries : U64,
    game_hints : U64,
    game_streak : U64,
    game_status : U64,
    game_variant : U64,
    game_mistakes : U64,
    game_tier : U64,
    game_debt : U64,
    prev_level : U64,
    prev_score : U64,
    prev_lives : U64,
    prev_tries : U64,
    prev_hints : U64,
    prev_streak : U64,
    prev_status : U64,
    prev_variant : U64,
    prev_mistakes : U64,
    prev_tier : U64,
    prev_debt : U64,
    has_prev : Bool,
}

title = "Text Case & Slug Converter"
app_id = "case-slug-convert"
help = "Enter convert followed by text to see every case, the URL slug and identifier forms. Enter save to keep the current text. Try convert Hello, World App!"
extra_help = "Also: preview <max-bytes> <text>, check <text>, join <sep> <text>, dot <text>."
workspace_help = "Workspace: preset <n|name>, preset save|load|del <name>, presets, history [clear], pin [a|b|clear], compare, undo, redo, export csv|md|json|graph."
game_help = "Case Challenge: play, guess <answer>, hint/clue, undo, score, quit, next/again. Win escalates tier, loss eases and grades F; hint debt survives quit/reset."
full_help = "${help} ${extra_help} ${game_help} ${workspace_help}"

max_view_cols : U64
max_view_cols = 78

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

domain_presets : List({ idx : U64, name : Str, text : Str, note : Str })
domain_presets = [
    { idx: 1, name: "greeting", text: "Hello, World App!", note: "Sample greeting phrase" },
    { idx: 2, name: "http", text: "HTTPServer2Mode", note: "Acronym & digit camel humps" },
    { idx: 3, name: "snake", text: "already_snake-case 42", note: "Mixed separators and digits" },
    { idx: 4, name: "api", text: "GetUserProfileV2", note: "PascalCase API method" },
]

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: panel_lines(model), message: sanitize_ascii(model.message), ok: model.ok }

## State-aware Buttons row: only controls that are valid right now
## are shown (no dead play/next mid-game, no guess/hint/quit while
## idle, no hint once hints or the debt cap are spent, no undo
## unless it would actually step something back). Every label is
## the exact lowercase command string, so it parses verbatim.
button_row_for : Model -> Str
button_row_for = |model| {
    undoable_game = model.has_prev and model.prev_status == 1 and model.prev_level < model.game_level
    workspace_undo = !List.is_empty(model.workspace.undo_stack)
    parts = if model.game_status == 1 {
        hint_part = if hint_available(model) { ["[hint]"] } else { [] }
        undo_part = if undoable_game { ["[undo]"] } else { [] }
        List.concat(List.concat(["[guess]"], hint_part), List.concat(undo_part, ["[score]", "[help]", "[quit]", "[reset]"]))
    } else if model.game_status == 2 or model.game_status == 3 {
        undo_part = if workspace_undo { ["[undo]"] } else { [] }
        List.concat(["[next]", "[play]"], List.concat(undo_part, ["[score]", "[help]", "[reset]"]))
    } else if model.game_level > 0 {
        undo_part = if workspace_undo { ["[undo]"] } else { [] }
        List.concat(["[play]", "[next]"], List.concat(undo_part, ["[score]", "[help]", "[reset]"]))
    } else {
        undo_part = if workspace_undo { ["[undo]"] } else { [] }
        List.concat(["[play]"], List.concat(undo_part, ["[score]", "[help]", "[reset]"]))
    }
    "Buttons: ${Str.join_with(parts, " ")}"
}

## Panel = game section, then the tool's own lines, then buttons.
## While a game is playing the tool lines are hidden: a conversion
## made before play would otherwise display the round's answer forms.
## lines() itself stays tool-only.
panel_lines : Model -> List(Str)
panel_lines = |model| {
    if model.game_status == 1 {
        List.concat(game_lines(model), [button_row_for(model)])
    } else {
        List.concat(game_lines(model), List.concat(lines(model), [button_row_for(model)]))
    }
}

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    footer = if model.game_status == 1 { "Guess the exact conversion" } else { "Try an example" }
    sanitize_ascii(Panel.with_help(panel(model), footer))
}

stdio_view : Model -> Str
stdio_view = |model| {
    raw_lines = if Str.contains(model.message, "\n") {
        head = if model.ok { [title] } else { [title, "Error:"] }
        List.concat(head, List.concat(panel_lines(model), Str.split_on(model.message, "\n")))
    } else {
        Str.split_on(Panel.text(panel(model)), "\n")
    }
    clean_lines = List.map(raw_lines, sanitize_ascii)
    Str.join_with(wrap_all_lines(clean_lines, max_view_cols), "\n")
}

records : Model -> Str
records = |model| Panel.records(panel(model))

## reset/help/example are intercepted here, before Commands.dispatch:
## dispatch would call reset as init(seed), wiping the converter
## setup and the phrase set, and would swallow extra arguments to
## help/example silently. Routing them ourselves keeps case and
## arity handling identical for the button labels and typed verbs.
update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    words = simple_words(raw)
    verb = if List.is_empty(words) { "" } else { lower_ascii(Commands.arg(words, 0)) }
    known = List.contains(["play", "start", "begin", "next", "again", "guess", "hint", "clue", "quit", "score", "undo", "presets", "preset", "history", "pin", "compare", "redo", "export", "convert", "save", "preview", "check", "join", "dot"], verb)
    if verb == "reset" or verb == "help" or verb == "example" or !known {
        route(model, words)
    } else {
        Commands.dispatch(model, raw, 160, full_help, { reset: init, example: example_action, apply: route })
    }
}

## Whitespace tokenisation for the intercepted verbs only; every
## other command keeps dispatch's own tokenisation and length cap.
simple_words : Str -> List(Str)
simple_words = |raw| {
    spaced = Str.from_utf8_lossy(List.map(Str.to_utf8(raw), |b| if b == 9 or b == 10 or b == 13 { 32 } else { b }))
    List.fold(Str.split_on(spaced, " "), [], |acc, word| if word == "" { acc } else { List.append(acc, word) })
}

## Reset abandons the game but keeps the converter setup (input,
## saved entries, workspace), the campaign tier (escalated after a
## win, eased after a loss), and the hint debt. If a phrase set was
## seen it rotates to the next set, so reset-then-convert-then-play
## cannot oracle the round just abandoned; the score is not kept.
reset_action : Model -> Model
reset_action = |model| {
    variant = if model.game_level == 0 { model.game_variant } else { (model.game_variant + 1) % 12 }
    tier = next_tier(model.game_status, model.game_tier)
    debt = carried_debt(model)
    message = if model.game_level == 0 {
        "Reset. Converter setup kept. Tier ${tier.to_str()} and hint debt ${debt.to_str()} kept."
    } else {
        "Reset Case Challenge (score ${model.game_score.to_str()} cleared). Converter setup kept; next play uses a new phrase set at tier ${tier.to_str()} with hint debt ${debt.to_str()}."
    }
    {
        ..model,
        game_level: 0,
        game_score: 0,
        game_lives: 3,
        game_tries: 3,
        game_hints: 0,
        game_streak: 0,
        game_status: 0,
        game_variant: variant,
        game_mistakes: 0,
        game_tier: tier,
        game_debt: debt,
        prev_level: 0,
        prev_score: 0,
        prev_lives: 3,
        prev_tries: 3,
        prev_hints: 0,
        prev_streak: 0,
        prev_status: 0,
        prev_variant: variant,
        prev_mistakes: 0,
        prev_tier: tier,
        prev_debt: debt,
        has_prev: Bool.False,
        ok: Bool.True,
        message,
    }
}

## The example conversion is a tool command, so it is paused mid-game.
example_action : Model -> Model
example_action = |model| {
    if model.game_status == 1 {
        paused_refusal(model)
    } else {
        apply_convert(model, "Hello, World App!")
    }
}

paused_refusal : Model -> Model
paused_refusal = |model| { ..model, ok: Bool.False, message: "ERROR: Case Challenge in progress - converter paused. Use guess, hint, undo, score, or quit." }

lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## Game verbs route first; while a game is playing, undo is the game's
## restricted undo and every other tool/workspace command is paused.
## With no game playing, workspace commands behave exactly as before.
## The verb is lowercased so button labels (Play, Guess, ...) and typed
## capitals parse verbatim; payloads (guess answers, convert text,
## preset names) keep their exact case. Reset/Help/Example reach
## here from update's interception, in any capitalisation.
route : Model, List(Str) -> Model
route = |model, words| {
    if List.is_empty(words) {
        { ..model, ok: Bool.False, message: "ERROR: enter a command - nothing changed. ${full_help}" }
    } else {
        verb = lower_ascii(Commands.arg(words, 0))
        norm = List.concat([verb], List.drop_first(words, 1))
        if verb == "reset" or verb == "help" or verb == "example" {
            if List.len(norm) != 1 {
                { ..model, ok: Bool.False, message: "ERROR: use ${verb} with no arguments - nothing changed." }
            } else if verb == "reset" {
                reset_action(model)
            } else if verb == "help" {
                { ..model, ok: Bool.True, message: full_help }
            } else {
                example_action(model)
            }
        } else if List.contains(["play", "start", "begin", "next", "again", "guess", "hint", "clue", "quit", "score"], verb) {
            game_command(model, norm)
        } else if model.game_status == 1 and verb == "undo" {
            game_undo(model, norm)
        } else if model.game_status == 1 {
            paused_refusal(model)
        } else {
            match apply_workspace(model, norm) {
                Handled(next) => next
                NotWorkspace => submit(model, norm)
            }
        }
    }
}

## The seed picks one of twelve phrase sets (same format ladder), so
## seeded games differ; seed 0 is the original set.
init : U64 -> Model
init = |seed| {
    variant = seed % 12
    {
        input: "",
        saved: [],
        message: help,
        ok: Bool.True,
        workspace: empty_workspace,
        game_level: 0,
        game_score: 0,
        game_lives: 3,
        game_tries: 3,
        game_hints: 0,
        game_streak: 0,
        game_status: 0,
        game_variant: variant,
        game_mistakes: 0,
        game_tier: 0,
        game_debt: 0,
        prev_level: 0,
        prev_score: 0,
        prev_lives: 3,
        prev_tries: 3,
        prev_hints: 0,
        prev_streak: 0,
        prev_status: 0,
        prev_variant: variant,
        prev_mistakes: 0,
        prev_tier: 0,
        prev_debt: 0,
        has_prev: Bool.False,
    }
}

submit : Model, List(Str) -> Model
submit = |model, words| {
    verb = Commands.arg(words, 0)
    if verb == "convert" {
        apply_convert(model, join_tail(words, 1))
    } else if verb == "save" and List.len(words) == 1 {
        apply_save(model)
    } else if verb == "preview" {
        apply_preview(model, words)
    } else if verb == "check" {
        apply_check(model, join_tail(words, 1))
    } else if verb == "join" {
        apply_join(model, words)
    } else if verb == "dot" {
        apply_dot(model, join_tail(words, 1))
    } else {
        { ..model, ok: Bool.False, message: "ERROR: unknown command - nothing changed. Try convert followed by text, or save on its own. ${help}" }
    }
}

join_tail : List(Str), U64 -> Str
join_tail = |words, start| Str.join_with(List.drop_first(words, start), " ")

## --- Case Challenge -------------------------------------------------
## Six rounds: convert the prompt phrase into the requested format,
## exact case and separators required. 3 tries per round, 3 lives;
## running out of tries loses a life and retries the same round.
## game_status: 0 idle/quit, 1 playing, 2 won, 3 lost.

game_rounds : List({ prompt : Str, format : Str, answer : Str, hint1 : Str, hint2 : Str })
game_rounds = [
    { prompt: "Hello World App", format: "slug", answer: "hello-world-app", hint1: "Slug: all lowercase, words joined by hyphens.", hint2: "Starts with \"hel\" and is 15 characters long." },
    { prompt: "User Profile Page", format: "snake_case", answer: "user_profile_page", hint1: "snake_case: all lowercase, words joined by underscores.", hint2: "Starts with \"use\" and is 17 characters long." },
    { prompt: "shopping cart total", format: "camelCase", answer: "shoppingCartTotal", hint1: "camelCase: first word lowercase, later words capitalized, no separators.", hint2: "Starts with \"sho\" and is 17 characters long." },
    { prompt: "game over screen", format: "PascalCase", answer: "GameOverScreen", hint1: "PascalCase: every word capitalized, no separators.", hint2: "Starts with \"Gam\" and is 14 characters long." },
    { prompt: "max retry count", format: "SCREAMING_SNAKE", answer: "MAX_RETRY_COUNT", hint1: "SCREAMING_SNAKE: all uppercase, words joined by underscores.", hint2: "Starts with \"MAX\" and is 15 characters long." },
    { prompt: "Quarter Arcade Champion", format: "slug", answer: "quarter-arcade-champion", hint1: "Slug: all lowercase, words joined by hyphens.", hint2: "Starts with \"qua\" and is 23 characters long." },
]

## Phrase sets 2 and 3: same format ladder, different phrases, so a
## memorised set does not carry over. The seed picks the first set and
## each fresh game after a quit/win/lose rotates to the next set.
game_rounds_v1 : List({ prompt : Str, format : Str, answer : Str, hint1 : Str, hint2 : Str })
game_rounds_v1 = [
    { prompt: "Purple Rocket Launch", format: "slug", answer: "purple-rocket-launch", hint1: "Slug: all lowercase, words joined by hyphens.", hint2: "Starts with \"pur\" and is 20 characters long." },
    { prompt: "Daily Quest Reward", format: "snake_case", answer: "daily_quest_reward", hint1: "snake_case: all lowercase, words joined by underscores.", hint2: "Starts with \"dai\" and is 18 characters long." },
    { prompt: "hidden treasure map", format: "camelCase", answer: "hiddenTreasureMap", hint1: "camelCase: first word lowercase, later words capitalized, no separators.", hint2: "Starts with \"hid\" and is 17 characters long." },
    { prompt: "crystal dragon cave", format: "PascalCase", answer: "CrystalDragonCave", hint1: "PascalCase: every word capitalized, no separators.", hint2: "Starts with \"Cry\" and is 17 characters long." },
    { prompt: "turbo boost mode", format: "SCREAMING_SNAKE", answer: "TURBO_BOOST_MODE", hint1: "SCREAMING_SNAKE: all uppercase, words joined by underscores.", hint2: "Starts with \"TUR\" and is 16 characters long." },
    { prompt: "Golden Pixel Trophy", format: "slug", answer: "golden-pixel-trophy", hint1: "Slug: all lowercase, words joined by hyphens.", hint2: "Starts with \"gol\" and is 19 characters long." },
]

game_rounds_v2 : List({ prompt : Str, format : Str, answer : Str, hint1 : Str, hint2 : Str })
game_rounds_v2 = [
    { prompt: "Cosmic Banana Parade", format: "slug", answer: "cosmic-banana-parade", hint1: "Slug: all lowercase, words joined by hyphens.", hint2: "Starts with \"cos\" and is 20 characters long." },
    { prompt: "Secret Garden Gate", format: "snake_case", answer: "secret_garden_gate", hint1: "snake_case: all lowercase, words joined by underscores.", hint2: "Starts with \"sec\" and is 18 characters long." },
    { prompt: "electric rainbow bridge", format: "camelCase", answer: "electricRainbowBridge", hint1: "camelCase: first word lowercase, later words capitalized, no separators.", hint2: "Starts with \"ele\" and is 21 characters long." },
    { prompt: "midnight castle tower", format: "PascalCase", answer: "MidnightCastleTower", hint1: "PascalCase: every word capitalized, no separators.", hint2: "Starts with \"Mid\" and is 19 characters long." },
    { prompt: "laser shield power", format: "SCREAMING_SNAKE", answer: "LASER_SHIELD_POWER", hint1: "SCREAMING_SNAKE: all uppercase, words joined by underscores.", hint2: "Starts with \"LAS\" and is 18 characters long." },
    { prompt: "Velvet Thunder Crown", format: "slug", answer: "velvet-thunder-crown", hint1: "Slug: all lowercase, words joined by hyphens.", hint2: "Starts with \"vel\" and is 20 characters long." },
]

## Sets 4-12 are generated from word banks on the same format
## ladder (rounds 5-6 escalate to four words), so cycling quit/next
## or reset does not return to a memorised set after three games
## and the seed distinguishes twelve starting sets, not three.
## Sets 1-3 above are byte-for-byte the originals, so snapshots
## taken on them restore to the same rounds.
bank_first : List(Str)
bank_first = ["amber", "brisk", "copper", "daring", "ember", "frosty", "gentle", "ivory", "jolly"]

bank_second : List(Str)
bank_second = ["falcon", "garden", "harbor", "island", "jungle", "kitten", "lantern", "meadow", "nectar"]

bank_third : List(Str)
bank_third = ["voyage", "window", "yellow", "zephyr", "beacon", "cinder", "delta", "eclipse", "fjord"]

bank_fourth : List(Str)
bank_fourth = ["quest", "river", "summit", "temple", "umbrella", "valley", "willow", "yarn", "zenith"]

format_hint : Str -> Str
format_hint = |format| {
    if format == "snake_case" {
        "snake_case: all lowercase, words joined by underscores."
    } else if format == "camelCase" {
        "camelCase: first word lowercase, later words capitalized, no separators."
    } else if format == "PascalCase" {
        "PascalCase: every word capitalized, no separators."
    } else if format == "SCREAMING_SNAKE" {
        "SCREAMING_SNAKE: all uppercase, words joined by underscores."
    } else {
        "Slug: all lowercase, words joined by hyphens."
    }
}

generated_round : U64, U64 -> { prompt : Str, format : Str, answer : Str, hint1 : Str, hint2 : Str }
generated_round = |idx, variant| {
    formats_ladder = ["slug", "snake_case", "camelCase", "PascalCase", "SCREAMING_SNAKE", "slug"]
    format = List.get(formats_ladder, idx) ?? "slug"
    first = List.get(bank_first, (variant + idx * 2) % 9) ?? "amber"
    second = List.get(bank_second, (variant * 2 + idx * 3) % 9) ?? "falcon"
    third = List.get(bank_third, (variant * 4 + idx) % 9) ?? "voyage"
    fourth = List.get(bank_fourth, (variant * 5 + idx * 7) % 9) ?? "quest"
    words = if idx >= 4 { [first, second, third, fourth] } else { [first, second, third] }
    style = if idx == 1 {
        AsciiWords.Style.Snake
    } else if idx == 2 {
        AsciiWords.Style.Camel
    } else if idx == 3 {
        AsciiWords.Style.Pascal
    } else if idx == 4 {
        AsciiWords.Style.Constant
    } else {
        AsciiWords.Style.Kebab
    }
    answer = AsciiWords.format_words(words, style)
    prefix = Str.from_utf8_lossy(List.sublist(Str.to_utf8(answer), { start: 0, len: 3 }))
    {
        prompt: AsciiWords.format_words(words, AsciiWords.Style.Title),
        format,
        answer,
        hint1: format_hint(format),
        hint2: "Starts with \"${prefix}\" and is ${Str.count_utf8_bytes(answer).to_str()} characters long.",
    }
}

game_round : U64, U64 -> { prompt : Str, format : Str, answer : Str, hint1 : Str, hint2 : Str }
game_round = |level, variant| {
    idx = if level == 0 { 0 } else if level > 6 { 5 } else { level - 1 }
    if variant == 1 {
        List.get(game_rounds_v1, idx) ?? generated_round(idx, variant)
    } else if variant == 2 {
        List.get(game_rounds_v2, idx) ?? generated_round(idx, variant)
    } else if variant == 0 {
        List.get(game_rounds, idx) ?? generated_round(idx, variant)
    } else {
        generated_round(idx, variant)
    }
}

## Deterministic messages: play/advance/win/lose (and snapshot restore)
## all use these exact texts, so a restored game equals the live one.
game_prompt_text : U64, U64 -> Str
game_prompt_text = |level, variant| {
    round = game_round(level, variant)
    "Round ${level.to_str()}/6: convert \"${round.prompt}\" to ${round.format} - guess <answer>."
}

game_advance_text : U64, U64, U64 -> Str
game_advance_text = |level, score, variant| "Correct! Score: ${score.to_str()}. ${game_prompt_text(level, variant)}"

## Campaign tier: a win escalates the next game (cap tier 5: +25
## points a round, grade bar +150, pricier hints, and from tier 2
## only one hint a round); a loss eases it back down. Quit/reset
## keep the tier, so neither farms an easier replay. Hint debt is
## the unpaid hint cost: it is deducted from the next correct
## award(s) and survives quit, reset, and snapshot restore, capped
## at 200 so hints cannot be farmed across abandoned games.
max_game_tier : U64
max_game_tier = 5

max_hint_debt : U64
max_hint_debt = 200

hint_cap : U64 -> U64
hint_cap = |tier| if tier >= 2 { 1 } else { 2 }

hint_cost : U64, U64 -> U64
hint_cost = |hints, tier| {
    if hints == 0 { 0 } else if hints == 1 { 15 + 10 * tier } else { 45 + 20 * tier }
}

capped_debt : U64 -> U64
capped_debt = |debt| if debt > max_hint_debt { max_hint_debt } else { debt }

next_tier : U64, U64 -> U64
next_tier = |status, tier| {
    if status == 2 {
        if tier >= max_game_tier { max_game_tier } else { tier + 1 }
    } else if status == 3 {
        if tier > 0 { tier - 1 } else { 0 }
    } else {
        tier
    }
}

## Debt carried out of a game being abandoned (quit/reset) or
## restarted after a loss: this round's unpaid hints join it.
carried_debt : Model -> U64
carried_debt = |model| {
    if model.game_status == 1 or model.game_status == 3 {
        capped_debt(model.game_debt + hint_cost(model.game_hints, model.game_tier))
    } else {
        model.game_debt
    }
}

hint_available : Model -> Bool
hint_available = |model| {
    model.game_hints < hint_cap(model.game_tier) and
        model.game_debt + hint_cost(model.game_hints + 1, model.game_tier) <= max_hint_debt
}

## Grades span the reachable winning range: the cheapest possible
## tier-0 win (max hints and wrong-guess penalty every round)
## scores 1530 and a clean run 2200; each tier adds 150 to both
## the clean score and every threshold. A loss always grades F,
## however many rounds were cleared first.
game_grade_fields : U64, U64 -> Str
game_grade_fields = |score, tier| {
    lift = 150 * tier
    if score >= 2100 + lift { "S" } else if score >= 1950 + lift { "A" } else if score >= 1850 + lift { "B" } else if score >= 1750 + lift { "C" } else { "D" }
}

game_grade : U64 -> Str
game_grade = |score| game_grade_fields(score, 0)

game_win_text : U64, U64 -> Str
game_win_text = |score, tier| {
    escalated = next_tier(2, tier)
    "You win the Case Challenge! Final score: ${score.to_str()}. Grade: ${game_grade_fields(score, tier)}. Enter next for a new phrase set at tier ${escalated.to_str()}, or play to play again."
}

game_lose_text : U64, U64, U64, U64 -> Str
game_lose_text = |level, score, variant, tier| {
    cleared = if level > 0 { level - 1 } else { 0 }
    answer = game_round(level, variant).answer
    eased = next_tier(3, tier)
    "Game over! Answer: ${answer}. Score: ${score.to_str()}. Grade: F. Rounds cleared: ${cleared.to_str()}/6. Enter next for a new phrase set eased to tier ${eased.to_str()}, or play to retry."
}

game_quit_text : U64, U64 -> Str
game_quit_text = |score, debt| {
    "Quit Case Challenge. Score: ${score.to_str()}. Hint debt ${debt.to_str()} carries to the next game. Converter is back - convert <text> or play."
}

game_message_for : U64, U64, U64, U64, U64, U64 -> Str
game_message_for = |status, level, score, variant, tier, debt| {
    if status == 1 {
        if level <= 1 { game_prompt_text(level, variant) } else { game_advance_text(level, score, variant) }
    } else if status == 2 {
        game_win_text(score, tier)
    } else if status == 3 {
        game_lose_text(level, score, variant, tier)
    } else if level >= 1 {
        game_quit_text(score, debt)
    } else {
        help
    }
}

## Remember the current game state for the restricted game undo.
with_prev : Model -> Model
with_prev = |model| {
    ..model,
    prev_level: model.game_level,
    prev_score: model.game_score,
    prev_lives: model.game_lives,
    prev_tries: model.game_tries,
    prev_hints: model.game_hints,
    prev_streak: model.game_streak,
    prev_status: model.game_status,
    prev_variant: model.game_variant,
    prev_mistakes: model.game_mistakes,
    prev_tier: model.game_tier,
    prev_debt: model.game_debt,
    has_prev: Bool.True,
}

game_command : Model, List(Str) -> Model
game_command = |model, words| {
    verb = Commands.arg(words, 0)
    if verb == "guess" {
        game_guess(model, words)
    } else if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: use ${verb} with no arguments - nothing changed." }
    } else if verb == "hint" or verb == "clue" {
        game_hint(model)
    } else if verb == "quit" {
        game_quit(model)
    } else if verb == "score" {
        { ..model, ok: Bool.True, message: game_score_text(model) }
    } else {
        game_start(model)
    }
}

game_start : Model -> Model
game_start = |model| {
    if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "ERROR: already playing round ${model.game_level.to_str()}/6 - nothing changed. Guess, hint, or quit first." }
    } else {
        base = with_prev(model)
        ## First game uses the seed's set; every later fresh game
        ## rotates to the next phrase set instead of repeating it.
        ## A win escalates the tier and a loss eases it (its unpaid
        ## hints join the debt); quit/reset already settled both.
        variant = if model.game_level == 0 { model.game_variant } else { (model.game_variant + 1) % 12 }
        tier = next_tier(model.game_status, model.game_tier)
        debt = carried_debt(model)
        {
            ..base,
            game_level: 1,
            game_score: 0,
            game_lives: 3,
            game_tries: 3,
            game_hints: 0,
            game_streak: 0,
            game_status: 1,
            game_variant: variant,
            game_mistakes: 0,
            game_tier: tier,
            game_debt: debt,
            ok: Bool.True,
            message: game_prompt_text(1, variant),
        }
    }
}

game_score_text : Model -> Str
game_score_text = |model| {
    state = if model.game_status == 1 {
        "playing round ${model.game_level.to_str()}/6"
    } else if model.game_status == 2 {
        "won"
    } else if model.game_status == 3 {
        "lost"
    } else {
        "not playing"
    }
    set_num = model.game_variant + 1
    "Case Challenge (${state}, set ${set_num.to_str()}/12, tier ${model.game_tier.to_str()}): score ${model.game_score.to_str()} | lives ${model.game_lives.to_str()} | tries ${model.game_tries.to_str()} | streak ${model.game_streak.to_str()} | hints ${model.game_hints.to_str()}/${hint_cap(model.game_tier).to_str()} | hint debt ${model.game_debt.to_str()}"
}

game_quit : Model -> Model
game_quit = |model| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "ERROR: no Case Challenge in progress - nothing changed. Enter play to start." }
    } else {
        base = with_prev(model)
        debt = carried_debt(model)
        { ..base, game_status: 0, game_debt: debt, ok: Bool.True, message: game_quit_text(model.game_score, debt) }
    }
}

game_hint : Model -> Model
game_hint = |model| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "ERROR: no Case Challenge in progress - nothing changed. Enter play to start." }
    } else if !hint_available(model) {
        { ..model, ok: Bool.False, message: "ERROR: no hints left this round (tier cap or hint-debt cap ${max_hint_debt.to_str()}) - nothing changed. Guess, undo, or quit." }
    } else {
        round = game_round(model.game_level, model.game_variant)
        base = with_prev(model)
        next_hints = model.game_hints + 1
        hint_text = if next_hints == 1 { round.hint1 } else { round.hint2 }
        cost = hint_cost(next_hints, model.game_tier) - hint_cost(model.game_hints, model.game_tier)
        { ..base, game_hints: next_hints, ok: Bool.True, message: "Hint ${next_hints.to_str()}/${hint_cap(model.game_tier).to_str()} (-${cost.to_str()} from the award, debt if abandoned): ${hint_text}" }
    }
}

## Award: 100 per round level plus 25 a tier, streak bonus from the
## second straight correct answer on, minus 25 per wrong guess this
## round (capped at two, and kept across a lost life so failing a
## round cannot erase the penalty), this round's hint cost, and as
## much carried hint debt as the award can pay (the rest stays owed).
## A clean tier-0 run scores 100+200+310+420+530+640 = 2200.
game_net_fields : U64, U64, U64, U64, U64 -> U64
game_net_fields = |level, streak, hints, mistakes, tier| {
    streak_bonus = if streak > 1 { 10 * (streak - 1) } else { 0 }
    capped_mistakes = if mistakes > 2 { 2 } else { mistakes }
    penalty = 25 * capped_mistakes + hint_cost(hints, tier)
    gross = 100 * level + 25 * tier + streak_bonus
    if gross > penalty { gross - penalty } else { 0 }
}

game_award_fields : U64, U64, U64, U64, U64, U64 -> U64
game_award_fields = |level, streak, hints, mistakes, tier, debt| {
    net = game_net_fields(level, streak, hints, mistakes, tier)
    if net > debt { net - debt } else { 0 }
}

game_debt_left_fields : U64, U64, U64, U64, U64, U64 -> U64
game_debt_left_fields = |level, streak, hints, mistakes, tier, debt| {
    net = game_net_fields(level, streak, hints, mistakes, tier)
    if debt > net { debt - net } else { 0 }
}

game_award : Model -> U64
game_award = |model| game_award_fields(model.game_level, model.game_streak, model.game_hints, model.game_mistakes, model.game_tier, model.game_debt)

game_debt_left : Model -> U64
game_debt_left = |model| game_debt_left_fields(model.game_level, model.game_streak, model.game_hints, model.game_mistakes, model.game_tier, model.game_debt)

game_guess : Model, List(Str) -> Model
game_guess = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "ERROR: no Case Challenge in progress - nothing changed. Enter play to start." }
    } else if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "ERROR: use guess <answer> with one exact token, capitals and separators included - nothing changed." }
    } else if Commands.arg(words, 1) == game_round(model.game_level, model.game_variant).answer {
        base = with_prev(model)
        next_score = model.game_score + game_award(model)
        debt_left = game_debt_left(model)
        if model.game_level >= 6 {
            {
                ..base,
                game_score: next_score,
                game_streak: model.game_streak + 1,
                game_hints: 0,
                game_tries: 3,
                game_status: 2,
                game_mistakes: 0,
                game_debt: debt_left,
                ok: Bool.True,
                message: game_win_text(next_score, model.game_tier),
            }
        } else {
            next_level = model.game_level + 1
            {
                ..base,
                game_level: next_level,
                game_score: next_score,
                game_streak: model.game_streak + 1,
                game_hints: 0,
                game_tries: 3,
                game_mistakes: 0,
                game_debt: debt_left,
                ok: Bool.True,
                message: game_advance_text(next_level, next_score, model.game_variant),
            }
        }
    } else {
        base = with_prev(model)
        mistakes = if model.game_mistakes < 9 { model.game_mistakes + 1 } else { 9 }
        tries_left = if model.game_tries > 0 { model.game_tries - 1 } else { 0 }
        if tries_left > 0 {
            {
                ..base,
                game_tries: tries_left,
                game_streak: 0,
                game_mistakes: mistakes,
                ok: Bool.False,
                message: "DANGER: wrong - check capitals and separators. Tries left: ${tries_left.to_str()}.",
            }
        } else {
            lives_left = if model.game_lives > 0 { model.game_lives - 1 } else { 0 }
            if lives_left == 0 {
                {
                    ..base,
                    game_tries: 0,
                    game_lives: 0,
                    game_streak: 0,
                    game_status: 3,
                    game_mistakes: mistakes,
                    ok: Bool.False,
                    message: game_lose_text(model.game_level, model.game_score, model.game_variant, model.game_tier),
                }
            } else {
                {
                    ..base,
                    game_tries: 3,
                    game_lives: lives_left,
                    game_streak: 0,
                    game_mistakes: mistakes,
                    ok: Bool.False,
                    message: "DANGER: out of tries - life lost. Lives left: ${lives_left.to_str()}. Same round, tries reset; score penalty stays.",
                }
            }
        }
    }
}

## Undo only steps back an immediately-preceding correct guess that
## advanced a round (score and round penalties roll back with it, so
## re-answering re-earns the same award). Undoing a wrong guess, a
## hint, or a lost life would refund tries/hints/lives and erase
## revealed information, so those refuse with no state change.
game_undo : Model, List(Str) -> Model
game_undo = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: use undo with no arguments - nothing changed." }
    } else if model.has_prev and model.prev_status == 1 and model.prev_level < model.game_level {
        {
            ..model,
            game_level: model.prev_level,
            game_score: model.prev_score,
            game_lives: model.prev_lives,
            game_tries: model.prev_tries,
            game_hints: model.prev_hints,
            game_streak: model.prev_streak,
            game_status: model.prev_status,
            game_variant: model.prev_variant,
            game_mistakes: model.prev_mistakes,
            game_tier: model.prev_tier,
            game_debt: model.prev_debt,
            has_prev: Bool.False,
            ok: Bool.True,
            message: game_message_for(model.prev_status, model.prev_level, model.prev_score, model.prev_variant, model.prev_tier, model.prev_debt),
        }
    } else {
        { ..model, ok: Bool.False, message: "ERROR: nothing undoable - nothing changed: undo only steps back a correct guess that advanced a round. Tries, hints, and lives cannot be refunded." }
    }
}

game_lines : Model -> List(Str)
game_lines = |model| {
    s_bar = 2100 + 150 * model.game_tier
    if model.game_status == 1 {
        round = game_round(model.game_level, model.game_variant)
        set_num = model.game_variant + 1
        danger = if model.game_lives == 1 and model.game_tries == 1 {
            "DANGER: last life and last try!"
        } else if model.game_lives == 1 {
            "DANGER: last life - 3 wrong guesses end the game!"
        } else if model.game_tries == 1 {
            "DANGER: last try this life - a wrong guess loses a life!"
        } else {
            "DANGER: a wrong guess costs a try; 3 wrong lose a life."
        }
        [
            "GOAL: clear 6/6 rounds at tier ${model.game_tier.to_str()}; ${s_bar.to_str()}+ earns grade S.",
            "SCORE: ${model.game_score.to_str()} | Round ${model.game_level.to_str()}/6 | Lives: ${model.game_lives.to_str()} | Tries: ${model.game_tries.to_str()}",
            "Streak: ${model.game_streak.to_str()} | Hints: ${model.game_hints.to_str()}/${hint_cap(model.game_tier).to_str()} | Hint debt: ${model.game_debt.to_str()}",
            "Convert \"${round.prompt}\" to ${round.format} (phrase set ${set_num.to_str()}/12). Exact case matters.",
            danger,
        ]
    } else if model.game_status == 2 {
        [
            "GOAL cleared: 6/6 rounds at tier ${model.game_tier.to_str()}!",
            "SCORE: ${model.game_score.to_str()} | Grade: ${game_grade_fields(model.game_score, model.game_tier)} | Debt: ${model.game_debt.to_str()}",
            "DANGER: next escalates to tier ${next_tier(2, model.game_tier).to_str()} on a new phrase set.",
        ]
    } else if model.game_status == 3 {
        cleared = if model.game_level > 0 { model.game_level - 1 } else { 0 }
        [
            "GOAL missed: cleared ${cleared.to_str()}/6 rounds (goal was 6/6).",
            "SCORE: ${model.game_score.to_str()} | Grade: F | Debt: ${model.game_debt.to_str()}",
            "Answer was: ${game_round(model.game_level, model.game_variant).answer}",
            "DANGER: next uses a new phrase set eased to tier ${next_tier(3, model.game_tier).to_str()}; unpaid hints join the debt.",
        ]
    } else if model.game_level == 0 {
        [
            "GOAL: clear 6 rounds, exact case and separators. Type play.",
            "SCORE: 0 at tier ${model.game_tier.to_str()}; ${s_bar.to_str()}+ earns grade S. Hint debt: ${model.game_debt.to_str()}.",
            "DANGER: 3 wrong guesses lose a life; 3 lives, then grade F.",
        ]
    } else {
        [
            "Case Challenge quit at round ${model.game_level.to_str()}/6.",
            "SCORE: ${model.game_score.to_str()} at tier ${model.game_tier.to_str()} | Hint debt: ${model.game_debt.to_str()}",
            "GOAL: type play for a new phrase set; the debt is deducted there.",
        ]
    }
}

## Invalid input is a typed error in the panel: it never crashes and it
## leaves the previous input and saved entries untouched.
apply_convert : Model, Str -> Model
apply_convert = |model, text| {
    if text == "" {
        { ..model, ok: Bool.False, message: "Enter the text to convert after convert." }
    } else if List.is_empty(words_of(text)) {
        { ..model, ok: Bool.False, message: "That text has no letters or digits to convert. Try convert Hello, World App!" }
    } else {
        base = { ..model, input: text, ok: Bool.True, message: "Converted: ${slug(text)}" }
        input_cmd = "convert ${text}"
        summary = calc_summary(text)
        label = slug(text)
        next_ws = Workspace.finish_calculation(model.workspace, label, { input: input_cmd, summary })
        { ..base, workspace: next_ws }
    }
}

apply_save : Model -> Model
apply_save = |model| {
    if model.input == "" {
        { ..model, ok: Bool.False, message: "Convert some text before saving it." }
    } else if List.contains(model.saved, model.input) {
        { ..model, ok: Bool.True, message: "Already saved: ${model.input}" }
    } else {
        { ..model, saved: List.append(model.saved, model.input), ok: Bool.True, message: "Saved: ${model.input}" }
    }
}

apply_preview : Model, List(Str) -> Model
apply_preview = |model, words| {
    max_raw = Commands.arg(words, 1)
    text = join_tail(words, 2)
    if text == "" {
        { ..model, ok: Bool.False, message: "Use preview <max-bytes> <text>." }
    } else {
        match parse_u64(max_raw) {
            Err(_) => { ..model, ok: Bool.False, message: "Enter a whole-number output byte budget for preview." }
            Ok(budget) => match AsciiWords.slug_preview(text, 4096, budget) {
                Err(_) => { ..model, ok: Bool.False, message: "Text exceeds the 4096-byte budget." }
                Ok(res) => {
                    msg = "Preview (${budget.to_str()} B): ${res.slug} | omitted words: ${res.omitted_words.to_str()}"
                    { ..model, ok: Bool.True, message: msg }
                }
            }
        }
    }
}

apply_check : Model, Str -> Model
apply_check = |model, text| {
    if text == "" {
        { ..model, ok: Bool.False, message: "Use check <text> to test ASCII identifier validity." }
    } else {
        valid = AsciiWords.is_ascii_identifier(text, 4096) ?? Bool.False
        count = AsciiWords.word_count(text, 4096) ?? 0
        verdict = if valid { "valid ASCII identifier" } else { "not an ASCII identifier" }
        { ..model, ok: Bool.True, message: "\"${text}\": ${verdict} | words: ${count.to_str()} | bytes: ${Str.count_utf8_bytes(text).to_str()}" }
    }
}

apply_join : Model, List(Str) -> Model
apply_join = |model, words| {
    sep = Commands.arg(words, 1)
    text = join_tail(words, 2)
    if sep == "" or text == "" {
        { ..model, ok: Bool.False, message: "Use join <sep> <text>." }
    } else {
        match AsciiWords.join(text, 4096, sep) {
            Err(_) => { ..model, ok: Bool.False, message: "Text exceeds the 4096-byte budget." }
            Ok(joined) => { ..model, ok: Bool.True, message: "Joined (${sep}): ${joined}" }
        }
    }
}

apply_dot : Model, Str -> Model
apply_dot = |model, text| {
    if text == "" {
        { ..model, ok: Bool.False, message: "Use dot <text>." }
    } else {
        match AsciiWords.convert(text, 4096, AsciiWords.Style.Dot) {
            Err(_) => { ..model, ok: Bool.False, message: "Text exceeds the 4096-byte budget." }
            Ok(dotted) => { ..model, ok: Bool.True, message: "dot.case: ${dotted}" }
        }
    }
}

words_of : Str -> List(Str)
words_of = |source_text| AsciiWords.split(source_text, 4096) ?? []

slug : Str -> Str
slug = |source_text| AsciiWords.format_words(words_of(source_text), AsciiWords.Style.Kebab)

calc_summary : Str -> Str
calc_summary = |source_text| {
    words = words_of(source_text)
    count = AsciiWords.word_count(source_text, 4096) ?? 0
    kebab = AsciiWords.format_words(words, AsciiWords.Style.Kebab)
    camel = AsciiWords.format_words(words, AsciiWords.Style.Camel)
    dot = AsciiWords.format_words(words, AsciiWords.Style.Dot)
    "slug=${kebab} | camel=${camel} | dot=${dot} | words=${count.to_str()}"
}

formats : Str -> List(Str)
formats = |source_text| {
    words = words_of(source_text)
    sentence = Str.join_with(List.map_with_index(words, |word, i|
        if i == 0 { AsciiWords.format_words([word], AsciiWords.Style.Title) } else { word }), " ")
    [
        "Sentence: ${sentence}",
        "Title: ${AsciiWords.format_words(words, AsciiWords.Style.Title)}",
        "camelCase: ${AsciiWords.format_words(words, AsciiWords.Style.Camel)}",
        "PascalCase: ${AsciiWords.format_words(words, AsciiWords.Style.Pascal)}",
        "snake_case: ${AsciiWords.format_words(words, AsciiWords.Style.Snake)}",
        "kebab-case: ${AsciiWords.format_words(words, AsciiWords.Style.Kebab)}",
        "SCREAMING_SNAKE: ${AsciiWords.format_words(words, AsciiWords.Style.Constant)}",
        "Slug: ${AsciiWords.format_words(words, AsciiWords.Style.Kebab)}",
    ]
}

## One panel: the converted forms for the current input, then the
## saved-entries section. Nothing is rendered before the first convert.
lines : Model -> List(Str)
lines = |model| {
    results = if model.input == "" { [] } else { formats(model.input) }
    List.concat(results, List.map(model.saved, |entry| "Saved: ${entry}"))
}

find_domain_preset : Str -> Try({ idx : U64, name : Str, text : Str, note : Str }, [NotFound])
find_domain_preset = |key| {
    trimmed = lower_ascii(Str.trim(key))
    List.fold(domain_presets, Err(NotFound), |acc, p| match acc {
        Ok(found) => Ok(found)
        Err(_) => if p.name == trimmed or p.idx.to_str() == trimmed { Ok(p) } else { Err(NotFound) }
    })
}

active_entry : Model -> Try(Workspace.Entry, [NoActive])
active_entry = |model| {
    if model.input == "" {
        Err(NoActive)
    } else {
        input_cmd = "convert ${model.input}"
        match List.first(Workspace.recent_entries(model.workspace)) {
            Ok(latest) if latest.input == input_cmd => Ok(latest)
            _ => Ok({ seq: 0, label: slug(model.input), input: input_cmd, summary: calc_summary(model.input) })
        }
    }
}

apply_domain_only : Model, Str -> Try(Model, [BadState])
apply_domain_only = |model, text| {
    if text == "" {
        Ok({ ..model, input: "", ok: Bool.True, message: help })
    } else if Str.starts_with(text, "convert ") {
        payload = Str.drop_prefix(text, "convert ")
        if payload == "" or List.is_empty(words_of(payload)) {
            Err(BadState)
        } else {
            Ok({ ..model, input: payload, ok: Bool.True, message: "Converted: ${slug(payload)}" })
        }
    } else {
        Err(BadState)
    }
}

apply_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
apply_workspace = |model, words| {
    cmd = Commands.arg(words, 0)
    if cmd == "presets" {
        if List.len(words) != 1 {
            Handled({ ..model, ok: Bool.False, message: "ERROR: use presets with no arguments - nothing changed." })
        } else {
            builtin = List.map(domain_presets, |p| "${p.idx.to_str()}:${p.name} (${p.note})")
            saved = Workspace.list_presets(model.workspace)
            saved_part = if List.is_empty(saved) {
                "Saved: none."
            } else {
                rows = List.map(saved, |p| "${p.name} (${p.summary})")
                "Saved (${List.len(saved).to_str()}): ${Str.join_with(rows, "; ")}"
            }
            Handled({ ..model, ok: Bool.True, message: "Built-in: ${Str.join_with(builtin, "; ")}. ${saved_part}" })
        }
    } else if cmd == "preset" {
        Handled(handle_preset(model, words))
    } else if cmd == "history" {
        Handled(handle_history(model, words))
    } else if cmd == "pin" {
        Handled(handle_pin(model, words))
    } else if cmd == "compare" {
        if List.len(words) == 1 {
            Handled(compare_slots(model))
        } else {
            Handled({ ..model, ok: Bool.False, message: "ERROR: use compare with no arguments - nothing changed." })
        }
    } else if cmd == "undo" {
        Handled(handle_undo(model, words))
    } else if cmd == "redo" {
        Handled(handle_redo(model, words))
    } else if cmd == "export" {
        Handled(handle_export(model, words))
    } else {
        NotWorkspace
    }
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| {
    sub = lower_ascii(Commands.arg(words, 1))
    name = join_tail(words, 2)
    if sub == "" {
        { ..model, ok: Bool.False, message: "Use preset <1-4|name>, preset save|load|del <name>, or presets." }
    } else if sub == "save" {
        if model.input == "" {
            { ..model, ok: Bool.False, message: "Convert some text before saving a preset." }
        } else {
            match Workspace.save_preset(model.workspace, name, "convert ${model.input}", calc_summary(model.input)) {
                Err(EmptyPresetName) => { ..model, ok: Bool.False, message: "Enter a preset name: preset save <name>." }
                Ok(next_ws) => { ..model, workspace: next_ws, ok: Bool.True, message: "Saved preset \"${name}\"." }
            }
        }
    } else if sub == "load" {
        if name == "" {
            { ..model, ok: Bool.False, message: "Enter a preset name: preset load <name>." }
        } else {
            load_named_preset(model, name)
        }
    } else if sub == "del" {
        if name == "" {
            { ..model, ok: Bool.False, message: "Enter a preset name: preset del <name>." }
        } else {
            match Workspace.delete_preset(model.workspace, name) {
                Err(PresetNotFound) => { ..model, ok: Bool.False, message: "Preset \"${name}\" not found." }
                Ok(next_ws) => { ..model, workspace: next_ws, ok: Bool.True, message: "Deleted preset \"${name}\"." }
            }
        }
    } else {
        load_named_preset(model, join_tail(words, 1))
    }
}

load_named_preset : Model, Str -> Model
load_named_preset = |model, key| {
    match find_domain_preset(key) {
        Ok(p) => {
            applied = apply_convert(model, p.text)
            { ..applied, message: "Preset ${p.idx.to_str()} (${p.name}): ${slug(p.text)}" }
        }
        Err(_) => match Workspace.load_preset(model.workspace, key) {
            Err(PresetNotFound) => { ..model, ok: Bool.False, message: "Preset \"${key}\" not found. Try preset 1..4 or presets." }
            Ok(next_ws) => match apply_domain_only({ ..model, workspace: next_ws }, next_ws.active.input) {
                Ok(loaded) => { ..loaded, workspace: next_ws, ok: Bool.True, message: "Loaded preset \"${key}\"." }
                Err(BadState) => { ..model, ok: Bool.False, message: "Preset \"${key}\" contains invalid input." }
            }
        }
    }
}

handle_history : Model, List(Str) -> Model
handle_history = |model, words| {
    if List.len(words) == 1 {
        recent = Workspace.recent_entries(model.workspace)
        msg = if List.is_empty(recent) {
            "History is empty."
        } else {
            rows = List.map(recent, |e| "#${e.seq.to_str()} ${e.label} -> ${e.summary}")
            "History (newest first): ${Str.join_with(rows, "; ")}"
        }
        { ..model, ok: Bool.True, message: msg }
    } else if List.len(words) == 2 and lower_ascii(Commands.arg(words, 1)) == "clear" {
        { ..model, workspace: Workspace.clear_history(model.workspace), ok: Bool.True, message: "History cleared." }
    } else {
        { ..model, ok: Bool.False, message: "ERROR: use history or history clear - nothing changed." }
    }
}

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| {
    slot = lower_ascii(Commands.arg(words, 1))
    if List.len(words) == 2 and slot == "clear" {
        { ..model, workspace: Workspace.clear_slots(model.workspace), ok: Bool.True, message: "Cleared comparison slots." }
    } else if List.len(words) > 2 or (List.len(words) == 2 and slot != "a" and slot != "b") {
        { ..model, ok: Bool.False, message: "ERROR: use pin, pin a, pin b, or pin clear - nothing changed." }
    } else {
        match active_entry(model) {
            Err(NoActive) => { ..model, ok: Bool.False, message: "Convert some text before pinning a slot." }
            Ok(entry) => {
                target = if List.len(words) == 1 {
                    match model.workspace.slot_a {
                        Empty => "a"
                        Pinned(_) => "b"
                    }
                } else {
                    slot
                }
                if target == "a" {
                    next_ws = Workspace.pin_slot_a(model.workspace, entry)
                    { ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot A: ${entry.label} (${entry.summary})." }
                } else {
                    next_ws = Workspace.pin_slot_b(model.workspace, entry)
                    { ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot B: ${entry.label} (${entry.summary})." }
                }
            }
        }
    }
}

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: use undo with no arguments - nothing changed." }
    } else {
        match Workspace.undo(model.workspace) {
            Err(NothingToUndo) => { ..model, ok: Bool.False, message: "Nothing to undo." }
            Ok(next_ws) => match apply_domain_only({ ..model, workspace: next_ws }, next_ws.active.input) {
                Ok(restored) => {
                    msg = if next_ws.active.input == "" { "Undone to initial state." } else { "Undone to ${restored.input}." }
                    { ..restored, workspace: next_ws, ok: Bool.True, message: msg }
                }
                Err(BadState) => { ..model, ok: Bool.False, message: "Could not restore previous state." }
            }
        }
    }
}

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: use redo with no arguments - nothing changed." }
    } else {
        match Workspace.redo(model.workspace) {
            Err(NothingToRedo) => { ..model, ok: Bool.False, message: "Nothing to redo." }
            Ok(next_ws) => match apply_domain_only({ ..model, workspace: next_ws }, next_ws.active.input) {
                Ok(restored) => {
                    msg = if next_ws.active.input == "" { "Redone to initial state." } else { "Redone to ${restored.input}." }
                    { ..restored, workspace: next_ws, ok: Bool.True, message: msg }
                }
                Err(BadState) => { ..model, ok: Bool.False, message: "Could not restore next state." }
            }
        }
    }
}

handle_export : Model, List(Str) -> Model
handle_export = |model, words| {
    fmt = lower_ascii(Commands.arg(words, 1))
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "ERROR: use export csv, export md, export json, or export graph - nothing changed." }
    } else if fmt == "csv" {
        { ..model, ok: Bool.True, message: Workspace.to_csv(model.workspace) }
    } else if fmt == "md" {
        { ..model, ok: Bool.True, message: Workspace.to_markdown(model.workspace) }
    } else if fmt == "json" {
        { ..model, ok: Bool.True, message: Workspace.to_json(model.workspace) }
    } else if fmt == "graph" {
        { ..model, ok: Bool.True, message: Workspace.to_graph_records(model.workspace, app_id) }
    } else {
        { ..model, ok: Bool.False, message: "ERROR: use export csv, export md, export json, or export graph - nothing changed." }
    }
}

format_slot : Str, Workspace.Slot -> Str
format_slot = |label, slot| match slot {
    Empty => "Slot ${label}: empty"
    Pinned(e) => "Slot ${label}: #${e.seq.to_str()} ${e.label} (${e.summary})"
}

compare_slots : Model -> Model
compare_slots = |model| {
    ws = model.workspace
    if Workspace.has_comparison(ws) {
        extra = match (ws.slot_a, ws.slot_b) {
            (Pinned(ea), Pinned(eb)) => {
                len_a = Str.count_utf8_bytes(ea.label)
                len_b = Str.count_utf8_bytes(eb.label)
                same = if ea.label == eb.label { "identical slug" } else { "different slugs" }
                " | Slug bytes: ${len_a.to_str()} vs ${len_b.to_str()} (${same})"
            }
            _ => ""
        }
        { ..model, ok: Bool.True, message: "Compare A vs B | ${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}${extra}" }
    } else {
        match (ws.slot_a, ws.slot_b) {
            (Empty, Empty) => { ..model, ok: Bool.False, message: "Nothing pinned. Use pin a and pin b to compare two conversions." }
            _ => { ..model, ok: Bool.False, message: "${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}" }
        }
    }
}

## Canonical snapshot: empty when untouched; otherwise ws1\n... encoding
## active input, saved entries, presets, history, pinned slots, and undo/redo.
game_is_default : Model -> Bool
game_is_default = |model| {
    model.game_level == 0 and model.game_score == 0 and model.game_lives == 3 and
        model.game_tries == 3 and model.game_hints == 0 and model.game_streak == 0 and
        model.game_status == 0 and model.game_variant == 0 and model.game_mistakes == 0 and
        model.game_tier == 0 and model.game_debt == 0 and
        model.prev_level == 0 and model.prev_score == 0 and
        model.prev_lives == 3 and model.prev_tries == 3 and model.prev_hints == 0 and
        model.prev_streak == 0 and model.prev_status == 0 and model.prev_variant == 0 and
        model.prev_mistakes == 0 and model.prev_tier == 0 and model.prev_debt == 0 and !model.has_prev
}

snapshot : Model -> Str
snapshot = |model| {
    tool_snapshot = if model.input == "" and List.is_empty(model.saved) and Workspace.is_pristine(model.workspace) {
        ""
    } else {
        encode_ws_snapshot(model.input, model.saved, model.workspace)
    }
    if game_is_default(model) {
        tool_snapshot
    } else {
        base = if tool_snapshot == "" {
            encode_ws_snapshot("", [], model.workspace)
        } else {
            tool_snapshot
        }
        has_prev_num : U64
        has_prev_num = if model.has_prev { 1 } else { 0 }
        row = "${base}\ngame\t${model.game_level.to_str()}\t${model.game_score.to_str()}\t${model.game_lives.to_str()}\t${model.game_tries.to_str()}\t${model.game_hints.to_str()}\t${model.game_streak.to_str()}\t${model.game_status.to_str()}\t${model.prev_level.to_str()}\t${model.prev_score.to_str()}\t${model.prev_lives.to_str()}\t${model.prev_tries.to_str()}\t${model.prev_hints.to_str()}\t${model.prev_streak.to_str()}\t${model.prev_status.to_str()}\t${has_prev_num.to_str()}\t${model.game_variant.to_str()}\t${model.game_mistakes.to_str()}\t${model.prev_variant.to_str()}\t${model.prev_mistakes.to_str()}"
        ## Additive tier/debt suffix: omitted when all zero, so
        ## pre-tier snapshots stay byte-identical and still restore.
        if model.game_tier == 0 and model.game_debt == 0 and model.prev_tier == 0 and model.prev_debt == 0 {
            row
        } else {
            "${row}\t${model.game_tier.to_str()}\t${model.game_debt.to_str()}\t${model.prev_tier.to_str()}\t${model.prev_debt.to_str()}"
        }
    }
}

restore : Str -> Model
restore = |text| {
    if text == "" {
        init(0)
    } else if Str.starts_with(text, "ws1\n") {
        match decode_ws_snapshot(text) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "saved ") or Str.starts_with(text, "input ") {
        restore_legacy(text)
    } else {
        init(0)
    }
}

restore_legacy : Str -> Model
restore_legacy = |text| {
    step = |model, line| {
        words = Str.split_on(line, " ")
        rest = join_tail(words, 1)
        if Commands.arg(words, 0) == "saved" and rest != "" and !List.contains(model.saved, rest) {
            { ..model, saved: List.append(model.saved, rest) }
        } else if Commands.arg(words, 0) == "input" and rest != "" {
            { ..model, input: rest }
        } else {
            model
        }
    }
    done = List.fold(Str.split_on(text, "\n"), init(0), step)
    if done.input == "" and List.is_empty(done.saved) {
        init(0)
    } else {
        { ..done, message: help, ok: Bool.True }
    }
}

encode_ws_snapshot : Str, List(Str), Workspace.State -> Str
encode_ws_snapshot = |active_input, saved, ws| {
    header = [
        "ws1",
        "state\t${RocText.escape_line(active_input)}",
        "caps\t${ws.history_cap.to_str()}\t${ws.undo_cap.to_str()}\t${ws.next_seq.to_str()}",
        "active\t${RocText.escape_line(ws.active.input)}\t${RocText.escape_line(ws.active.summary)}",
    ]
    saved_lines = List.map(saved, |item| "saved\t${RocText.escape_line(item)}")
    preset_lines = List.map(ws.presets, |p|
        "preset\t${RocText.escape_line(p.name)}\t${RocText.escape_line(p.input)}\t${RocText.escape_line(p.summary)}")
    history_lines = List.map(ws.history, |e|
        "history\t${e.seq.to_str()}\t${RocText.escape_line(e.label)}\t${RocText.escape_line(e.input)}\t${RocText.escape_line(e.summary)}")
    slot_a_lines = match ws.slot_a {
        Empty => []
        Pinned(e) => ["slot_a\t${e.seq.to_str()}\t${RocText.escape_line(e.label)}\t${RocText.escape_line(e.input)}\t${RocText.escape_line(e.summary)}"]
    }
    slot_b_lines = match ws.slot_b {
        Empty => []
        Pinned(e) => ["slot_b\t${e.seq.to_str()}\t${RocText.escape_line(e.label)}\t${RocText.escape_line(e.input)}\t${RocText.escape_line(e.summary)}"]
    }
    undo_lines = List.map(ws.undo_stack, |s|
        "undo\t${RocText.escape_line(s.input)}\t${RocText.escape_line(s.summary)}")
    redo_lines = List.map(ws.redo_stack, |s|
        "redo\t${RocText.escape_line(s.input)}\t${RocText.escape_line(s.summary)}")
    all = List.concat(
        List.concat(List.concat(header, saved_lines), preset_lines),
        List.concat(
            List.concat(history_lines, List.concat(slot_a_lines, slot_b_lines)),
            List.concat(undo_lines, redo_lines),
        ),
    )
    Str.join_with(all, "\n")
}

## Highest score reachable before a round: cumulative clean awards
## 100, 300, 610, 1030, 1560 at tier 0 (a win reaches 2200), plus
## 25 a tier for each round already cleared.
game_score_cap : U64, U64, U64 -> U64
game_score_cap = |level, status, tier| {
    cleared = if status == 2 { 6 } else if level > 0 { level - 1 } else { 0 }
    base = if status == 2 {
        2200
    } else if level <= 1 {
        0
    } else if level == 2 {
        100
    } else if level == 3 {
        300
    } else if level == 4 {
        610
    } else if level == 5 {
        1030
    } else {
        1560
    }
    base + 25 * tier * cleared
}

## Cheapest score reachable with the rounds before this one cleared:
## each cleared round awards at least the tier-0 floor below plus a
## per-tier lift (max hints at that tier's prices and the capped
## two-mistake penalty), so a tier-0 win
## scores at least 1530. Carried hint debt can eat up to 200 more.
game_score_floor : U64, U64, U64, Bool -> U64
game_score_floor = |level, status, tier, has_debt| {
    cleared = if status == 2 { 6 } else if level > 0 { level - 1 } else { 0 }
    base = if status == 2 {
        1530
    } else if level <= 1 {
        0
    } else if level == 2 {
        5
    } else if level == 3 {
        110
    } else if level == 4 {
        315
    } else if level == 5 {
        620
    } else {
        1025
    }
    per_round_lift = if tier == 0 { 0 } else if tier == 1 { 5 } else { 15 * tier + 30 }
    lifted = base + per_round_lift * cleared
    if has_debt {
        if lifted > max_hint_debt { lifted - max_hint_debt } else { 0 }
    } else {
        lifted
    }
}

## A restored game state must be one live play can reach: bounded
## lives/tries/hints/streak/score/mistakes/variant, a status that
## agrees with them, and the relations live play maintains between
## them (tries are spent exactly by this round's mistakes, a mistake
## zeroes the streak, losing lives this round caps lives left, and
## the score is neither above the clean-run cap nor below the
## cheapest-clear floor). Tampered rows fail the whole snapshot
## instead of crashing (huge streak/score) or refunding tries.
valid_game_state : U64, U64, U64, U64, U64, U64, U64, U64, U64, U64, U64, Bool -> Bool
valid_game_state = |level, score, lives, tries, hints, streak, status, variant, mistakes, tier, debt, has_debt| {
    bounded = level <= 6 and status <= 3 and variant <= 11 and mistakes <= 9 and
        lives <= 3 and tries <= 3 and hints <= hint_cap(tier) and streak <= 6 and
        tier <= max_game_tier and debt <= max_hint_debt and
        score <= game_score_cap(level, status, tier) and score >= game_score_floor(level, status, tier, has_debt)
    relations = (mistakes == 0 or streak == 0) and
        (if status == 3 {
            mistakes >= 3 and mistakes % 3 == 0 and tries == 0
        } else if level == 0 {
            tries == 3 and mistakes == 0
        } else {
            tries == 3 - (mistakes % 3)
        }) and
        (mistakes < 3 or status == 3 or lives <= 2) and
        (mistakes < 6 or status == 3 or lives <= 1)
    consistent = if status == 0 {
        (level == 0 and score == 0 and lives == 3 and tries == 3 and hints == 0 and streak == 0 and mistakes == 0) or
            (level >= 1 and lives >= 1 and tries >= 1 and streak < level)
    } else if status == 1 {
        level >= 1 and lives >= 1 and tries >= 1 and streak < level
    } else if status == 2 {
        level == 6 and lives >= 1 and tries == 3 and hints == 0 and mistakes == 0 and streak >= 1
    } else {
        level >= 1 and lives == 0 and tries == 0 and streak == 0
    }
    bounded and relations and consistent
}

## For current-format (20/24-column) rows with a remembered previous
## state, the pair must be one live transition apart: a fresh start,
## a hint, a wrong guess (try or life spent), a correct guess (score
## rises by exactly that round's award), quit, win, or loss. This
## stops a forged prev_* from making undo jump to a state live play
## never came from. Legacy 16-column rows skip this: their mistakes
## count is derived, so an exact award check could reject a genuine
## legacy game that had lost a life before advancing.
valid_prev_transition : U64, U64, U64, U64, U64, U64, U64, U64, U64, U64, U64, U64, U64, U64, U64, U64, U64, U64, U64, U64, U64, U64, Bool -> Bool
valid_prev_transition = |level, score, lives, tries, hints, streak, status, variant, mistakes, tier, debt, p_level, p_score, p_lives, p_tries, p_hints, p_streak, p_status, p_variant, p_mistakes, p_tier, p_debt, has_prev| {
    if !has_prev {
        Bool.True
    } else if p_status == 1 {
        award = game_award_fields(p_level, p_streak, p_hints, p_mistakes, p_tier, p_debt)
        debt_left = game_debt_left_fields(p_level, p_streak, p_hints, p_mistakes, p_tier, p_debt)
        variant == p_variant and tier == p_tier and (
            (status == 1 and level == p_level and score == p_score and (
                (hints == p_hints + 1 and lives == p_lives and tries == p_tries and streak == p_streak and mistakes == p_mistakes and debt == p_debt) or
                (mistakes == p_mistakes + 1 and streak == 0 and hints == p_hints and debt == p_debt and (
                    (p_tries > 1 and tries == p_tries - 1 and lives == p_lives) or
                    (p_tries == 1 and tries == 3 and lives + 1 == p_lives and lives >= 1)
                ))
            )) or
            (status == 1 and level == p_level + 1 and tries == 3 and hints == 0 and mistakes == 0 and
                lives == p_lives and streak == p_streak + 1 and score == p_score + award and debt == debt_left) or
            (status == 0 and level == p_level and score == p_score and lives == p_lives and
                tries == p_tries and hints == p_hints and streak == p_streak and mistakes == p_mistakes and
                debt == capped_debt(p_debt + hint_cost(p_hints, p_tier))) or
            (status == 2 and level == 6 and p_level == 6 and tries == 3 and hints == 0 and mistakes == 0 and
                lives == p_lives and streak == p_streak + 1 and score == p_score + award and debt == debt_left) or
            (status == 3 and level == p_level and score == p_score and lives == 0 and tries == 0 and
                streak == 0 and hints == p_hints and mistakes == p_mistakes + 1 and p_lives == 1 and p_tries == 1 and debt == p_debt)
        )
    } else {
        ## The %3 arm keeps pre-expansion snapshots restorable:
        ## rotation used to wrap set 3 back to set 1.
        status == 1 and level == 1 and score == 0 and lives == 3 and tries == 3 and
            hints == 0 and streak == 0 and mistakes == 0 and
            tier == next_tier(p_status, p_tier) and
            debt == (if p_status == 3 { capped_debt(p_debt + hint_cost(p_hints, p_tier)) } else { p_debt }) and
            (if p_level == 0 { variant == p_variant } else { variant == (p_variant + 1) % 12 or (p_variant < 3 and variant == (p_variant + 1) % 3) })
    }
}

unescape_or_empty : Str -> Try(Str, [BadEncoding])
unescape_or_empty = |text| if text == "" { Ok("") } else { RocText.unescape_line(text) }

decode_ws_snapshot : Str -> Try(Model, [BadSnapshot])
decode_ws_snapshot = |text| {
    if Str.count_utf8_bytes(text) > 65536 {
        Err(BadSnapshot)
    } else {
        rows = List.drop_first(Str.split_on(text, "\n"), 1)
        init_acc = {
            ok: Bool.True,
            input: "",
            saved: [],
            ws: empty_workspace,
            saw_state: Bool.False,
            saw_caps: Bool.False,
            saw_active: Bool.False,
            saw_game: Bool.False,
            saw_slot_a: Bool.False,
            saw_slot_b: Bool.False,
            game_level: 0,
            game_score: 0,
            game_lives: 3,
            game_tries: 3,
            game_hints: 0,
            game_streak: 0,
            game_status: 0,
            game_variant: 0,
            game_mistakes: 0,
            game_tier: 0,
            game_debt: 0,
            prev_level: 0,
            prev_score: 0,
            prev_lives: 3,
            prev_tries: 3,
            prev_hints: 0,
            prev_streak: 0,
            prev_status: 0,
            prev_variant: 0,
            prev_mistakes: 0,
            prev_tier: 0,
            prev_debt: 0,
            has_prev: Bool.False,
        }
        parsed = List.fold(rows, init_acc, |acc, line| {
            if !acc.ok {
                acc
            } else {
                cols = Str.split_on(line, "\t")
                tag = Commands.arg(cols, 0)
                if tag == "state" and !acc.saw_state and (List.len(cols) == 2 or List.len(cols) == 1) {
                    match unescape_or_empty(Commands.arg(cols, 1)) {
                        Ok(inp) => { ..acc, input: inp, saw_state: Bool.True }
                        Err(_) => { ..acc, ok: Bool.False }
                    }
                } else if tag == "saved" and List.len(cols) == 2 {
                    match RocText.unescape_line(Commands.arg(cols, 1)) {
                        Ok(item) => if item == "" or List.contains(acc.saved, item) {
                            { ..acc, ok: Bool.False }
                        } else {
                            { ..acc, saved: List.append(acc.saved, item) }
                        }
                        Err(_) => { ..acc, ok: Bool.False }
                    }
                } else if tag == "caps" and !acc.saw_caps and List.len(cols) == 4 {
                    match (parse_u64(Commands.arg(cols, 1)), parse_u64(Commands.arg(cols, 2)), parse_u64(Commands.arg(cols, 3))) {
                        (Ok(hcap), Ok(ucap), Ok(nseq)) => {
                            if hcap >= 1 and hcap <= 10000 and ucap >= 1 and ucap <= 10000 and nseq >= 1 and nseq <= 100000000 {
                                ws = acc.ws
                                { ..acc, ws: { ..ws, history_cap: hcap, undo_cap: ucap, next_seq: nseq }, saw_caps: Bool.True }
                            } else {
                                { ..acc, ok: Bool.False }
                            }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else if tag == "active" and !acc.saw_active and (List.len(cols) == 3 or List.len(cols) == 2 or List.len(cols) == 1) {
                    match (unescape_or_empty(Commands.arg(cols, 1)), unescape_or_empty(Commands.arg(cols, 2))) {
                        (Ok(inp), Ok(sum)) => {
                            ws = acc.ws
                            { ..acc, ws: { ..ws, active: { input: inp, summary: sum } }, saw_active: Bool.True }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else if tag == "preset" and List.len(cols) == 4 {
                    match (RocText.unescape_line(Commands.arg(cols, 1)), RocText.unescape_line(Commands.arg(cols, 2)), RocText.unescape_line(Commands.arg(cols, 3))) {
                        (Ok(name), Ok(inp), Ok(sum)) => {
                            ws = acc.ws
                            if name == "" or List.any(ws.presets, |preset| preset.name == name) {
                                { ..acc, ok: Bool.False }
                            } else {
                                { ..acc, ws: { ..ws, presets: List.append(ws.presets, { name, input: inp, summary: sum }) } }
                            }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else if (tag == "history" or tag == "slot_a" or tag == "slot_b") and List.len(cols) == 5 {
                    match (parse_u64(Commands.arg(cols, 1)), RocText.unescape_line(Commands.arg(cols, 2)), RocText.unescape_line(Commands.arg(cols, 3)), RocText.unescape_line(Commands.arg(cols, 4))) {
                        (Ok(seq), Ok(lbl), Ok(inp), Ok(sum)) => {
                            entry = { seq, label: lbl, input: inp, summary: sum }
                            ws = acc.ws
                            next_ws = if tag == "history" {
                                { ..ws, history: List.append(ws.history, entry) }
                            } else if tag == "slot_a" {
                                { ..ws, slot_a: Pinned(entry) }
                            } else {
                                { ..ws, slot_b: Pinned(entry) }
                            }
                            if (tag == "slot_a" and acc.saw_slot_a) or (tag == "slot_b" and acc.saw_slot_b) {
                                { ..acc, ok: Bool.False }
                            } else {
                                {
                                    ..acc,
                                    ws: next_ws,
                                    saw_slot_a: acc.saw_slot_a or tag == "slot_a",
                                    saw_slot_b: acc.saw_slot_b or tag == "slot_b",
                                }
                            }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else if tag == "game" and !acc.saw_game and (List.len(cols) == 16 or List.len(cols) == 20 or List.len(cols) == 24) {
                    match (parse_u64(Commands.arg(cols, 1)), parse_u64(Commands.arg(cols, 2)), parse_u64(Commands.arg(cols, 3)), parse_u64(Commands.arg(cols, 4)), parse_u64(Commands.arg(cols, 5)), parse_u64(Commands.arg(cols, 6)), parse_u64(Commands.arg(cols, 7)), parse_u64(Commands.arg(cols, 8)), parse_u64(Commands.arg(cols, 9)), parse_u64(Commands.arg(cols, 10)), parse_u64(Commands.arg(cols, 11)), parse_u64(Commands.arg(cols, 12)), parse_u64(Commands.arg(cols, 13)), parse_u64(Commands.arg(cols, 14)), parse_u64(Commands.arg(cols, 15))) {
                        (Ok(g_level), Ok(g_score), Ok(g_lives), Ok(g_tries), Ok(g_hints), Ok(g_streak), Ok(g_status), Ok(p_level), Ok(p_score), Ok(p_lives), Ok(p_tries), Ok(p_hints), Ok(p_streak), Ok(p_status), Ok(has_prev_num)) => {
                            ## Legacy 16-column rows predate phrase sets and
                            ## the mistakes counter: set 1, mistakes derived
                            ## from tries spent this life.
                            extras = if List.len(cols) == 24 {
                                match (parse_u64(Commands.arg(cols, 16)), parse_u64(Commands.arg(cols, 17)), parse_u64(Commands.arg(cols, 18)), parse_u64(Commands.arg(cols, 19)), parse_u64(Commands.arg(cols, 20)), parse_u64(Commands.arg(cols, 21)), parse_u64(Commands.arg(cols, 22)), parse_u64(Commands.arg(cols, 23))) {
                                    (Ok(v), Ok(m), Ok(pv), Ok(pm), Ok(t), Ok(d), Ok(pt), Ok(pd)) => Ok({ variant: v, mistakes: m, prev_variant: pv, prev_mistakes: pm, tier: t, debt: d, prev_tier: pt, prev_debt: pd })
                                    _ => Err(BadSnapshot)
                                }
                            } else if List.len(cols) == 20 {
                                match (parse_u64(Commands.arg(cols, 16)), parse_u64(Commands.arg(cols, 17)), parse_u64(Commands.arg(cols, 18)), parse_u64(Commands.arg(cols, 19))) {
                                    (Ok(v), Ok(m), Ok(pv), Ok(pm)) => Ok({ variant: v, mistakes: m, prev_variant: pv, prev_mistakes: pm, tier: 0, debt: 0, prev_tier: 0, prev_debt: 0 })
                                    _ => Err(BadSnapshot)
                                }
                            } else {
                                Ok({
                                    variant: 0,
                                    mistakes: if g_tries < 3 { 3 - g_tries } else { 0 },
                                    prev_variant: 0,
                                    prev_mistakes: if p_tries < 3 { 3 - p_tries } else { 0 },
                                    tier: 0,
                                    debt: 0,
                                    prev_tier: 0,
                                    prev_debt: 0,
                                })
                            }
                            match extras {
                                Ok(ex) => {
                                    if has_prev_num <= 1 and
                                        valid_game_state(g_level, g_score, g_lives, g_tries, g_hints, g_streak, g_status, ex.variant, ex.mistakes, ex.tier, ex.debt, List.len(cols) == 24) and
                                        valid_game_state(p_level, p_score, p_lives, p_tries, p_hints, p_streak, p_status, ex.prev_variant, ex.prev_mistakes, ex.prev_tier, ex.prev_debt, List.len(cols) == 24) and
                                        (List.len(cols) == 16 or valid_prev_transition(g_level, g_score, g_lives, g_tries, g_hints, g_streak, g_status, ex.variant, ex.mistakes, ex.tier, ex.debt, p_level, p_score, p_lives, p_tries, p_hints, p_streak, p_status, ex.prev_variant, ex.prev_mistakes, ex.prev_tier, ex.prev_debt, has_prev_num == 1)) {
                                        {
                                            ..acc,
                                            game_level: g_level,
                                            game_score: g_score,
                                            game_lives: g_lives,
                                            game_tries: g_tries,
                                            game_hints: g_hints,
                                            game_streak: g_streak,
                                            game_status: g_status,
                                            game_variant: ex.variant,
                                            game_mistakes: ex.mistakes,
                                            game_tier: ex.tier,
                                            game_debt: ex.debt,
                                            prev_level: p_level,
                                            prev_score: p_score,
                                            prev_lives: p_lives,
                                            prev_tries: p_tries,
                                            prev_hints: p_hints,
                                            prev_streak: p_streak,
                                            prev_status: p_status,
                                            prev_variant: ex.prev_variant,
                                            prev_mistakes: ex.prev_mistakes,
                                            prev_tier: ex.prev_tier,
                                            prev_debt: ex.prev_debt,
                                            has_prev: has_prev_num == 1,
                                            saw_game: Bool.True,
                                        }
                                    } else {
                                        { ..acc, ok: Bool.False }
                                    }
                                }
                                Err(_) => { ..acc, ok: Bool.False }
                            }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else if (tag == "undo" or tag == "redo") and List.len(cols) == 3 {
                    match (unescape_or_empty(Commands.arg(cols, 1)), unescape_or_empty(Commands.arg(cols, 2))) {
                        (Ok(inp), Ok(sum)) => {
                            snap = { input: inp, summary: sum }
                            ws = acc.ws
                            next_ws = if tag == "undo" {
                                { ..ws, undo_stack: List.append(ws.undo_stack, snap) }
                            } else {
                                { ..ws, redo_stack: List.append(ws.redo_stack, snap) }
                            }
                            { ..acc, ws: next_ws }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else {
                    { ..acc, ok: Bool.False }
                }
            }
        })
        history_seqs = List.map(parsed.ws.history, |entry| entry.seq)
        seqs_ok = List.all(history_seqs, |seq| seq >= 1 and seq < parsed.ws.next_seq) and
            List.len(history_seqs) == List.len(List.fold(history_seqs, [], |seen, seq| if List.contains(seen, seq) { seen } else { List.append(seen, seq) })) and
            (match parsed.ws.slot_a {
                Empty => Bool.True
                Pinned(entry) => entry.seq < parsed.ws.next_seq
            }) and
            (match parsed.ws.slot_b {
                Empty => Bool.True
                Pinned(entry) => entry.seq < parsed.ws.next_seq
            })
        lengths_ok = List.len(parsed.ws.history) <= parsed.ws.history_cap and
            List.len(parsed.ws.undo_stack) <= parsed.ws.undo_cap and
            List.len(parsed.ws.redo_stack) <= parsed.ws.undo_cap
        if !parsed.ok or !parsed.saw_state or !parsed.saw_caps or !parsed.saw_active or !seqs_ok or !lengths_ok {
            Err(BadSnapshot)
        } else {
            Ok({
                input: parsed.input,
                saved: parsed.saved,
                message: game_message_for(parsed.game_status, parsed.game_level, parsed.game_score, parsed.game_variant, parsed.game_tier, parsed.game_debt),
                ok: parsed.game_status != 3,
                workspace: parsed.ws,
                game_level: parsed.game_level,
                game_score: parsed.game_score,
                game_lives: parsed.game_lives,
                game_tries: parsed.game_tries,
                game_hints: parsed.game_hints,
                game_streak: parsed.game_streak,
                game_status: parsed.game_status,
                game_variant: parsed.game_variant,
                game_mistakes: parsed.game_mistakes,
                game_tier: parsed.game_tier,
                game_debt: parsed.game_debt,
                prev_level: parsed.prev_level,
                prev_score: parsed.prev_score,
                prev_lives: parsed.prev_lives,
                prev_tries: parsed.prev_tries,
                prev_hints: parsed.prev_hints,
                prev_streak: parsed.prev_streak,
                prev_status: parsed.prev_status,
                prev_variant: parsed.prev_variant,
                prev_mistakes: parsed.prev_mistakes,
                prev_tier: parsed.prev_tier,
                prev_debt: parsed.prev_debt,
                has_prev: parsed.has_prev,
            })
        }
    }
}

sanitize_ascii : Str -> Str
sanitize_ascii = |text| {
    bytes = List.fold(Str.to_utf8(text), [], |out, b| {
        if b == 27 or b == 13 {
            out
        } else if b == 9 {
            List.append(out, 32)
        } else if b < 32 and b != 10 {
            out
        } else {
            List.append(out, b)
        }
    })
    Str.from_utf8_lossy(bytes)
}

wrap_all_lines : List(Str), U64 -> List(Str)
wrap_all_lines = |src, width| List.fold(src, [], |acc, line| List.concat(acc, wrap_one_line(line, width)))

wrap_one_line : Str, U64 -> List(Str)
wrap_one_line = |line, width| {
    if Str.count_utf8_bytes(line) <= width {
        [line]
    } else {
        chunks = wrap_bytes_step(Str.to_utf8(line), width, [])
        List.map(chunks, Str.from_utf8_lossy)
    }
}

wrap_bytes_step : List(U8), U64, List(List(U8)) -> List(List(U8))
wrap_bytes_step = |bytes, width, acc| {
    len = List.len(bytes)
    if len <= width {
        List.append(acc, bytes)
    } else {
        cut = find_break(bytes, width, width)
        head = List.sublist(bytes, { start: 0, len: cut })
        skip = if cut < len and (List.get(bytes, cut) ?? 0) == 32 { cut + 1 } else { cut }
        tail = List.sublist(bytes, { start: skip, len: len - skip })
        wrap_bytes_step(tail, width, List.append(acc, head))
    }
}

find_break : List(U8), U64, U64 -> U64
find_break = |bytes, pos, fallback| {
    if pos == 0 {
        fallback
    } else if (List.get(bytes, pos - 1) ?? 0) == 32 {
        pos - 1
    } else {
        find_break(bytes, pos - 1, fallback)
    }
}

has_no_esc_and_fits_78 : Str -> Bool
has_no_esc_and_fits_78 = |text| {
    no_esc = !List.any(Str.to_utf8(text), |b| b == 27)
    fits = List.all(Str.split_on(text, "\n"), |line| Str.count_utf8_bytes(line) <= max_view_cols)
    no_esc and fits
}

parse_u64 : Str -> Try(U64, [BadUint])
parse_u64 = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len == 0 or len > 18 {
        Err(BadUint)
    } else {
        res = List.fold(bytes, { value: 0, ok: Bool.True }, |acc, b| {
            if !acc.ok or b < 48 or b > 57 {
                { ..acc, ok: Bool.False }
            } else {
                { value: acc.value * 10 + (b - 48).to_u64(), ok: Bool.True }
            }
        })
        if res.ok { Ok(res.value) } else { Err(BadUint) }
    }
}

## Test helper: a ws1 snapshot carrying one raw game row.
snapshot_with_game_row : Str -> Str
snapshot_with_game_row = |row| "ws1\nstate\t\ncaps\t10\t10\t1\nactive\t\t\n${row}"

## 1. Golden worked example slug.
expect slug("Hello, World App!") == "hello-world-app"
## 2. camelCase conversion.
expect List.contains(formats("Hello, World App!"), "camelCase: helloWorldApp")
## 3. SCREAMING_SNAKE conversion.
expect List.contains(formats("Hello, World App!"), "SCREAMING_SNAKE: HELLO_WORLD_APP")
## 4. Camel humps and mixed separators.
expect List.contains(formats("helloWorldApp"), "Slug: hello-world-app") and List.contains(formats("already_snake-case 42"), "snake_case: already_snake_case_42")
## 5. Invalid convert inputs leave previous state untouched.
expect !update(init(0), 1, "convert").ok and !update(init(0), 1, "convert !!!").ok and update(init(0), 1, "convert !!!").input == ""
## 6. Save refuses empty input and deduplicates repeats.
expect {
    empty_save = update(init(0), 1, "save")
    m1 = update(init(0), 1, "convert Hello, World App!")
    s1 = update(m1, 1, "save")
    s2 = update(s1, 1, "save")
    !empty_save.ok and s1.ok and s1.saved == ["Hello, World App!"] and s2.saved == ["Hello, World App!"]
}
## 7. id-text-tools slug preview with omitted word count.
expect {
    r = update(init(0), 1, "preview 12 HTTPServer2Mode")
    r.ok and Str.contains(r.message, "http-server2") and Str.contains(r.message, "omitted words: 1")
}
## 8. id-text-tools identifier check, dot.case, and custom join separator.
expect {
    c1 = update(init(0), 1, "check _valid_id9")
    c2 = update(init(0), 1, "check 9bad")
    d = update(init(0), 1, "dot HTTPServer2Mode")
    j = update(init(0), 1, "join / helloWorld_42")
    c1.ok and Str.contains(c1.message, "valid ASCII identifier") and
        c2.ok and Str.contains(c2.message, "not an ASCII identifier") and
        d.ok and d.message == "dot.case: http.server2.mode" and
        j.ok and j.message == "Joined (/): hello/world/42"
}
## 9. Built-in domain presets by number and name.
expect {
    p1 = update(init(0), 1, "preset 1")
    p2 = update(init(0), 1, "preset http")
    pl = update(p2, 1, "presets")
    p1.ok and p1.input == "Hello, World App!" and
        p2.ok and p2.input == "HTTPServer2Mode" and
        pl.ok and Str.contains(pl.message, "greeting") and Str.contains(pl.message, "api")
}
## 10. Unknown preset fails cleanly.
expect !update(init(0), 1, "preset missing").ok
## 11. User-saved preset lifecycle: save, load, delete.
expect {
    m1 = update(init(0), 1, "convert My Custom Title")
    m2 = update(m1, 1, "preset save blog")
    m3 = update(m2, 1, "convert Another One")
    m4 = update(m3, 1, "preset load blog")
    m5 = update(m4, 1, "preset del blog")
    m2.ok and m4.ok and m4.input == "My Custom Title" and m5.ok and List.is_empty(Workspace.list_presets(m5.workspace))
}
## 12. Undo and redo restore active input cleanly.
expect {
    m1 = update(init(0), 1, "convert Hello, World App!")
    m2 = update(m1, 1, "convert HTTPServer2Mode")
    u1 = update(m2, 1, "undo")
    u0 = update(u1, 1, "undo")
    ue = update(u0, 1, "undo")
    r1 = update(u0, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and u1.input == "Hello, World App!" and u0.ok and u0.input == "" and !ue.ok and
        r1.ok and r1.input == "Hello, World App!" and r2.ok and r2.input == "HTTPServer2Mode"
}
## 13. Bounded history ring lists newest first and clears without resetting seq.
expect {
    m1 = update(init(0), 1, "convert Hello, World App!")
    m2 = update(m1, 1, "convert HTTPServer2Mode")
    h1 = update(m2, 1, "history")
    h2 = update(m2, 1, "history clear")
    m3 = update(h2, 1, "convert Third One")
    h1.ok and Str.starts_with(h1.message, "History (newest first): #2 ") and Str.contains(h1.message, "#1 ") and
        h2.ok and List.is_empty(Workspace.recent_entries(h2.workspace)) and
        m3.workspace.next_seq == 4
}
## 14. Pinned side-by-side comparison reports identical vs different slugs.
expect {
    m1 = update(init(0), 1, "convert Hello, World App!")
    m2 = update(m1, 1, "pin")
    m3 = update(m2, 1, "convert helloWorldApp")
    m4 = update(m3, 1, "pin")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok and Str.contains(cmp.message, "identical slug")
}
## 15. Pin clear and empty compare.
expect {
    m1 = update(update(init(0), 1, "convert Hello World"), 1, "pin a")
    cleared = update(m1, 1, "pin clear")
    cmp = update(cleared, 1, "compare")
    cleared.ok and !cmp.ok and Str.contains(cmp.message, "Nothing pinned")
}
## 16. Structured exports: csv, md, json, graph match Workspace helpers.
expect {
    m1 = update(init(0), 1, "convert Hello, World App!")
    m2 = update(m1, 1, "preset save hello")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    js = update(m2, 1, "export json")
    gr = update(m2, 1, "export graph")
    csv.message == Workspace.to_csv(m2.workspace) and
        md.message == Workspace.to_markdown(m2.workspace) and
        js.message == Workspace.to_json(m2.workspace) and
        gr.message == Workspace.to_graph_records(m2.workspace, app_id) and
        Str.contains(gr.message, "id.utility/v1:case-slug-convert:preset:hello\t")
}
## 17. Legacy snapshot compatibility for saved/input lines.
expect {
    recovered = restore("saved Hello, World App!\ninput Hello, World App!")
    recovered.input == "Hello, World App!" and recovered.saved == ["Hello, World App!"]
}
## 18. Canonical ws1 snapshot round-trip preserves saved entries, presets, history, and slots.
expect {
    m1 = update(init(0), 1, "convert HTTPServer2Mode")
    m2 = update(m1, 1, "save")
    m3 = update(m2, 1, "preset save srv")
    m4 = update(m3, 1, "pin a")
    m5 = update(m4, 1, "convert GetUserProfileV2")
    m6 = update(m5, 1, "pin b")
    snap = snapshot(m6)
    restored = restore(snap)
    Str.starts_with(snap, "ws1\n") and restored.input == "GetUserProfileV2" and
        restored.saved == ["HTTPServer2Mode"] and restored.workspace == m6.workspace
}
## 19. Malformed snapshots fall back cleanly to init(0).
expect {
    restore("junk payload") == init(0) and
        restore("ws1\nstate\tHello") == init(0) and
        restore("ws1\nbad\trow") == init(0)
}
## 20. Escape-free ASCII view (no 0x1B, <= 78 cols) across views and records.
expect {
    m0 = init(0)
    m1 = update(m0, 1, "preset 1")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset 4")
    m4 = update(m3, 1, "pin b")
    m_cmp = update(m4, 1, "compare")
    m_hist = update(m4, 1, "history")
    m_pre = update(m4, 1, "presets")
    m_md = update(m4, 1, "export md")
    has_no_esc_and_fits_78(stdio_view(m0)) and
        has_no_esc_and_fits_78(stdio_view(m1)) and
        has_no_esc_and_fits_78(stdio_view(m_cmp)) and
        has_no_esc_and_fits_78(stdio_view(m_hist)) and
        has_no_esc_and_fits_78(stdio_view(m_pre)) and
        has_no_esc_and_fits_78(stdio_view(m_md)) and
        Str.contains(records(m1), "hello-world-app") and
        Str.contains(view(m1), "Text Case & Slug Converter")
}
## 21. Play starts round 1; prompt and button row appear in the view.
expect {
    p = update(init(0), 1, "play")
    p.ok and p.game_status == 1 and p.game_level == 1 and p.game_lives == 3 and p.game_tries == 3
}
expect Str.contains(stdio_view(update(init(0), 1, "play")), "Convert \"Hello World App\" to slug")
expect Str.contains(view(init(0)), "Buttons: [play] [score] [help] [reset]")
expect Str.contains(view(init(0)), "GOAL: clear 6 rounds")
## 22. A correct exact guess advances to round 2.
expect {
    p = update(init(0), 1, "play")
    g = update(p, 1, "guess hello-world-app")
    g.ok and g.game_level == 2 and g.game_score == 100 and g.game_streak == 1 and
        Str.contains(g.message, "User Profile Page")
}
## 23. Full clean clear wins with score 2200 (100+200+310+420+530+640).
expect {
    answers = ["guess hello-world-app", "guess user_profile_page", "guess shoppingCartTotal", "guess GameOverScreen", "guess MAX_RETRY_COUNT", "guess quarter-arcade-champion"]
    done = List.fold(answers, update(init(0), 1, "play"), |m, cmd| update(m, 1, cmd))
    done.ok and done.game_status == 2 and done.game_score == 2200 and
        Str.contains(done.message, "Final score: 2200") and
        Str.contains(view(done), "SCORE: 2200") and Str.contains(view(done), "GOAL cleared: 6/6")
}
## 24. Wrong guesses consume a try; exact case matters.
expect {
    p = update(init(0), 1, "play")
    w1 = update(p, 1, "guess Hello-World-App")
    w2 = update(w1, 1, "guess nope")
    !w1.ok and w1.game_tries == 2 and Str.contains(w1.message, "DANGER") and
        !w2.ok and w2.game_tries == 1 and w2.game_level == 1 and w2.game_score == 0
}
## 25. One hint then correct on round 1 awards 85; hints cap at two.
expect {
    p = update(init(0), 1, "play")
    h1 = update(p, 1, "hint")
    g = update(h1, 1, "guess hello-world-app")
    h2 = update(p, 1, "hint")
    h3 = update(h2, 1, "hint")
    h4 = update(h3, 1, "hint")
    h1.ok and Str.contains(h1.message, "Hint 1/2") and g.ok and g.game_score == 85 and
        h3.ok and Str.contains(h3.message, "Hint 2/2") and Str.contains(h3.message, "hel") and
        !h4.ok and h4.game_hints == 2
}
## 26. Game undo only steps back a correct advancing guess; it never
## refunds tries, hints, or lives (see also 34).
expect {
    p = update(init(0), 1, "play")
    g = update(p, 1, "guess hello-world-app")
    u = update(g, 1, "undo")
    u2 = update(u, 1, "undo")
    g.game_level == 2 and g.game_score == 100 and u.ok and u.game_level == 1 and
        u.game_score == 0 and !u2.ok and u2.game_level == 1
}
## 27. Tool and workspace commands are paused while playing.
expect {
    m1 = update(init(0), 1, "convert Hello World")
    p = update(m1, 1, "play")
    c = update(p, 1, "convert Other Text")
    h = update(p, 1, "history")
    e = update(p, 1, "example")
    n = update(p, 1, "next")
    !c.ok and c.input == "Hello World" and !h.ok and !e.ok and e.input == "Hello World" and
        !n.ok and n.game_level == 1 and Str.contains(c.message, "paused")
}
## 28. Quit returns to the converter; convert works again.
expect {
    p = update(init(0), 1, "play")
    q = update(p, 1, "quit")
    c = update(q, 1, "convert Hello, World App!")
    q.ok and q.game_status == 0 and c.ok and c.input == "Hello, World App!"
}
## 29. Next after a win restarts a fresh game.
expect {
    answers = ["guess hello-world-app", "guess user_profile_page", "guess shoppingCartTotal", "guess GameOverScreen", "guess MAX_RETRY_COUNT", "guess quarter-arcade-champion"]
    done = List.fold(answers, update(init(0), 1, "play"), |m, cmd| update(m, 1, cmd))
    again = update(done, 1, "next")
    again.ok and again.game_status == 1 and again.game_level == 1 and again.game_score == 0 and
        again.game_lives == 3 and again.game_tries == 3
}
## 30. Nine wrong guesses (3 tries x 3 lives) lose and reveal the answer.
expect {
    wrongs = ["guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope"]
    done = List.fold(wrongs, update(init(0), 1, "play"), |m, cmd| update(m, 1, cmd))
    !done.ok and done.game_status == 3 and done.game_lives == 0 and
        Str.contains(done.message, "hello-world-app") and
        Str.contains(view(done), "Answer was: hello-world-app")
}
## 31. Snapshot/restore round-trips a live game exactly; legacy has defaults.
expect Str.contains(snapshot(update(init(0), 1, "play")), "\ngame\t")
expect restore(snapshot(update(init(0), 1, "play"))).game_level == 1
expect restore(snapshot(update(init(0), 1, "play"))).game_status == 1
expect restore(snapshot(update(init(0), 1, "play"))).game_score == 0
expect restore(snapshot(update(init(0), 1, "play"))).has_prev
expect restore(snapshot(update(init(0), 1, "play"))).message == update(init(0), 1, "play").message
expect restore(snapshot(update(init(0), 1, "play"))).ok
expect restore(snapshot(update(init(0), 1, "play"))).input == ""
expect snapshot(restore(snapshot(update(init(0), 1, "play")))) == snapshot(update(init(0), 1, "play"))
expect restore(snapshot(update(init(0), 1, "play"))).workspace == update(init(0), 1, "play").workspace
expect restore(snapshot(update(init(0), 1, "play"))) == update(init(0), 1, "play")
expect {
    g = update(update(init(0), 1, "play"), 1, "guess hello-world-app")
    restore(snapshot(g)) == g
}
expect {
    legacy = restore("saved Hello, World App!\ninput Hello, World App!")
    legacy.game_status == 0 and legacy.game_level == 0 and snapshot(init(0)) == ""
}
## 32. Score reports state; guess/hint with no game refuse cleanly.
expect {
    s0 = update(init(0), 1, "score")
    p = update(init(0), 1, "play")
    s1 = update(p, 1, "score")
    g0 = update(init(0), 1, "guess hello-world-app")
    h0 = update(init(0), 1, "hint")
    s0.ok and Str.contains(s0.message, "not playing") and
        s1.ok and Str.contains(s1.message, "playing round 1/6") and
        !g0.ok and !h0.ok and has_no_esc_and_fits_78(stdio_view(p))
}

## 33. Declared button row is present and every label parses verbatim
## as a command; capitalised verbs work, payload case is preserved.
expect {
    p = update(init(0), 1, "Play")
    h = update(p, 1, "Hint")
    g0 = update(h, 1, "Guess")
    u = update(g0, 1, "Undo")
    n = update(u, 1, "Next")
    q = update(n, 1, "Quit")
    r = update(q, 1, "Reset")
    g = update(update(init(0), 1, "play"), 1, "Guess hello-world-app")
    c = update(init(0), 1, "Convert Hello World")
    Str.contains(view(init(0)), button_row_for(init(0))) and
        p.ok and p.game_status == 1 and h.ok and h.game_hints == 1 and
        !g0.ok and g0.game_tries == 3 and g0.game_hints == 1 and
        !u.ok and u.game_hints == 1 and !n.ok and n.game_level == 1 and
        q.ok and q.game_status == 0 and r.game_status == 0 and r.game_level == 0 and r.input == "" and
        g.ok and g.game_level == 2 and c.ok and c.input == "Hello World"
}
## 34. Undo cannot refund a wrong guess, revealed hints, or a lost
## life; undoing a correct guess then re-answering earns no extra.
expect {
    p = update(init(0), 1, "play")
    w = update(update(p, 1, "guess nope"), 1, "undo")
    h = update(update(update(p, 1, "hint"), 1, "hint"), 1, "undo")
    life = List.fold(["guess nope", "guess nope", "guess nope"], p, |m, cmd| update(m, 1, cmd))
    life_u = update(life, 1, "undo")
    back = update(update(p, 1, "guess hello-world-app"), 1, "undo")
    again = update(back, 1, "guess hello-world-app")
    !w.ok and w.game_tries == 2 and w.game_mistakes == 1 and
        !h.ok and h.game_hints == 2 and
        life.game_lives == 2 and !life_u.ok and life_u.game_lives == 2 and
        back.ok and back.game_level == 1 and again.ok and again.game_level == 2 and again.game_score == 100
}
## 35. The wrong-guess score penalty survives losing a life, so
## failing a round on purpose cannot erase it.
expect {
    p = update(init(0), 1, "play")
    two_wrong = List.fold(["guess nope", "guess nope"], p, |m, cmd| update(m, 1, cmd))
    a = update(two_wrong, 1, "guess hello-world-app")
    three_wrong = update(two_wrong, 1, "guess nope")
    b = update(three_wrong, 1, "guess hello-world-app")
    hinted = List.fold(["hint", "guess nope", "guess nope", "guess nope"], p, |m, cmd| update(m, 1, cmd))
    c = update(hinted, 1, "guess hello-world-app")
    a.game_score == 50 and three_wrong.game_lives == 2 and three_wrong.game_tries == 3 and
        b.game_score == 50 and c.game_score == 35
}
## 36. Tool conversion lines (which contain the answer forms) are
## hidden while playing and return after quit; state is preserved.
expect {
    m1 = update(init(0), 1, "convert Hello World App")
    p = update(m1, 1, "play")
    q = update(p, 1, "quit")
    Str.contains(view(m1), "Slug: hello-world-app") and
        !Str.contains(view(p), "hello-world-app") and
        !Str.contains(records(p), "hello-world-app") and
        p.input == "Hello World App" and Str.contains(view(q), "Slug: hello-world-app")
}
## 37. The seed picks the phrase set, fresh games rotate sets instead
## of repeating, and snapshots preserve the set.
expect {
    p1 = update(init(1), 1, "play")
    g1 = update(p1, 1, "guess purple-rocket-launch")
    p2 = update(init(2), 1, "play")
    p3 = update(init(3), 1, "play")
    rot1 = update(update(update(init(0), 1, "play"), 1, "quit"), 1, "next")
    rot2 = update(update(rot1, 1, "quit"), 1, "next")
    Str.contains(p1.message, "Purple Rocket Launch") and g1.ok and g1.game_level == 2 and g1.game_score == 100 and
        Str.contains(p2.message, "Cosmic Banana Parade") and
        p3.game_variant == 3 and Str.contains(p3.message, "Daring Lantern Zephyr") and
        rot1.game_variant == 1 and Str.contains(rot1.message, "Purple Rocket Launch") and
        rot2.game_variant == 2 and Str.contains(rot2.message, "Cosmic Banana Parade") and
        restore(snapshot(init(1))) == init(1) and restore(snapshot(p1)) == p1
}
## 38. Tampered game snapshot rows are rejected whole; a legacy
## 16-column game row still restores as phrase set 1.
expect {
    legacy = restore(snapshot_with_game_row("game\t1\t0\t3\t3\t0\t0\t1\t0\t0\t3\t3\t0\t0\t0\t1"))
    legacy.game_status == 1 and legacy.game_level == 1 and legacy.game_variant == 0 and legacy.game_mistakes == 0 and
        restore(snapshot_with_game_row("game\t1\t0\t99\t3\t0\t0\t1\t0\t0\t3\t3\t0\t0\t0\t1")) == init(0) and
        restore(snapshot_with_game_row("game\t1\t0\t3\t3\t0\t999999999\t1\t0\t0\t3\t3\t0\t0\t0\t1")) == init(0) and
        restore(snapshot_with_game_row("game\t1\t2200\t3\t3\t0\t0\t1\t0\t0\t3\t3\t0\t0\t0\t1")) == init(0) and
        restore(snapshot_with_game_row("game\t1\t0\t3\t3\t3\t0\t1\t0\t0\t3\t3\t0\t0\t0\t1")) == init(0) and
        restore(snapshot_with_game_row("game\t1\t0\t3\t0\t0\t0\t1\t0\t0\t3\t3\t0\t0\t0\t1")) == init(0) and
        restore(snapshot_with_game_row("game\t1\t0\t3\t3\t0\t1\t2\t0\t0\t3\t3\t0\t0\t0\t1")) == init(0) and
        restore(snapshot_with_game_row("game\t1\t0\t3\t3\t0\t0\t1\t1\t0\t99\t3\t0\t0\t1\t1\t0\t0\t0\t0")) == init(0) and
        restore(snapshot_with_game_row("game\t1\t0\t3\t3\t0\t0\t1\t0\t0\t3\t3\t0\t0\t0\t1\t3\t0\t0\t0")) == init(0) and
        restore(snapshot_with_game_row("game\t1\t0\t3\t3\t0\t0\t1\t0\t0\t3\t3\t0\t0\t0\t1\t0\t10\t0\t0")) == init(0)
}
## 39. Game verbs reject extra arguments with no state change;
## malformed guesses and unknown verbs give feedback, cost nothing.
expect {
    p = update(init(0), 1, "play")
    play_extra = update(init(0), 1, "play now")
    hint_extra = update(p, 1, "hint please")
    quit_extra = update(p, 1, "quit now")
    score_extra = update(p, 1, "score now")
    next_extra = update(init(0), 1, "next round")
    guess_none = update(p, 1, "guess")
    guess_two = update(p, 1, "guess a b")
    unknown = update(init(0), 1, "frobnicate")
    cmp_extra = update(update(init(0), 1, "convert Hello World"), 1, "compare now")
    !play_extra.ok and play_extra.game_status == 0 and
        !hint_extra.ok and hint_extra.game_hints == 0 and
        !quit_extra.ok and quit_extra.game_status == 1 and
        !score_extra.ok and !next_extra.ok and next_extra.game_status == 0 and
        !guess_none.ok and guess_none.game_tries == 3 and
        !guess_two.ok and guess_two.game_tries == 3 and
        !unknown.ok and !cmp_extra.ok and Str.contains(cmp_extra.message, "compare")
}
## 40. Win reports a grade and next rotates the set; lose reports
## rounds cleared. A full set-2 game wins and a set-3 game loses.
expect {
    answers = ["guess hello-world-app", "guess user_profile_page", "guess shoppingCartTotal", "guess GameOverScreen", "guess MAX_RETRY_COUNT", "guess quarter-arcade-champion"]
    won = List.fold(answers, update(init(0), 1, "play"), |m, cmd| update(m, 1, cmd))
    nxt = update(won, 1, "next")
    wrongs = ["guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope"]
    lost = List.fold(wrongs, update(init(0), 1, "play"), |m, cmd| update(m, 1, cmd))
    answers_v1 = ["guess purple-rocket-launch", "guess daily_quest_reward", "guess hiddenTreasureMap", "guess CrystalDragonCave", "guess TURBO_BOOST_MODE", "guess golden-pixel-trophy"]
    won_v1 = List.fold(answers_v1, update(init(1), 1, "play"), |m, cmd| update(m, 1, cmd))
    lost_v2 = List.fold(wrongs, update(init(2), 1, "play"), |m, cmd| update(m, 1, cmd))
    won.game_status == 2 and Str.contains(won.message, "Grade: S") and Str.contains(view(won), "Grade: S") and
        nxt.game_variant == 1 and Str.contains(nxt.message, "Purple Rocket Launch") and
        lost.game_status == 3 and Str.contains(lost.message, "Rounds cleared: 0/6") and
        won_v1.game_status == 2 and won_v1.game_score == 2200 and
        lost_v2.game_status == 3 and Str.contains(lost_v2.message, "cosmic-banana-parade")
}
## 41. Capitalised workspace subcommands parse; preset names and
## saved-preset names keep their case.
expect {
    m1 = update(init(0), 1, "convert Hello World")
    pin_a = update(m1, 1, "pin A")
    csv_upper = update(m1, 1, "export CSV")
    csv_lower = update(m1, 1, "export csv")
    preset_http = update(init(0), 1, "preset HTTP")
    hist_clear = update(m1, 1, "history CLEAR")
    saved = update(m1, 1, "preset SAVE blog")
    loaded = update(saved, 1, "preset LOAD blog")
    pin_a.ok and csv_upper.ok and csv_upper.message == csv_lower.message and
        preset_http.ok and preset_http.input == "HTTPServer2Mode" and
        hist_clear.ok and List.is_empty(Workspace.recent_entries(hist_clear.workspace)) and
        saved.ok and loaded.ok and loaded.input == "Hello World"
}
## 42. Snapshots preserve hint/mistake/life counts mid-game and
## round-trip won and lost games exactly.
expect {
    p = update(init(0), 1, "play")
    hinted = restore(snapshot(update(p, 1, "hint")))
    wronged = restore(snapshot(update(p, 1, "guess nope")))
    life_lost = List.fold(["guess nope", "guess nope", "guess nope"], p, |m, cmd| update(m, 1, cmd))
    restored_life = restore(snapshot(life_lost))
    answers = ["guess hello-world-app", "guess user_profile_page", "guess shoppingCartTotal", "guess GameOverScreen", "guess MAX_RETRY_COUNT", "guess quarter-arcade-champion"]
    won = List.fold(answers, p, |m, cmd| update(m, 1, cmd))
    wrongs = ["guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope"]
    lost = List.fold(wrongs, p, |m, cmd| update(m, 1, cmd))
    hinted.game_status == 1 and hinted.game_hints == 1 and
        wronged.game_tries == 2 and wronged.game_mistakes == 1 and
        restored_life.game_lives == 2 and restored_life.game_tries == 3 and restored_life.game_mistakes == 3 and
        restore(snapshot(won)) == won and restore(snapshot(lost)) == lost
}
## 43. The Buttons row is state-aware: no dead controls are shown
## (no Play/Next mid-game, no Guess/Hint/Quit while idle, no Hint
## once spent, Undo only when it would step something back).
expect {
    p = update(init(0), 1, "play")
    g = update(p, 1, "guess hello-world-app")
    hints_spent = update(update(p, 1, "hint"), 1, "hint")
    answers = ["guess hello-world-app", "guess user_profile_page", "guess shoppingCartTotal", "guess GameOverScreen", "guess MAX_RETRY_COUNT", "guess quarter-arcade-champion"]
    won = List.fold(answers, p, |m, cmd| update(m, 1, cmd))
    converted = update(init(0), 1, "convert Hello World")
    quit = update(p, 1, "quit")
    button_row_for(init(0)) == "Buttons: [play] [score] [help] [reset]" and
        button_row_for(p) == "Buttons: [guess] [hint] [score] [help] [quit] [reset]" and
        Str.contains(button_row_for(g), "[undo]") and !Str.contains(button_row_for(g), "[next]") and
        !Str.contains(button_row_for(hints_spent), "[hint]") and
        Str.contains(button_row_for(won), "[next]") and !Str.contains(button_row_for(won), "[guess]") and
        !Str.contains(button_row_for(won), "[quit]") and
        Str.contains(button_row_for(converted), "[undo]") and
        Str.contains(button_row_for(quit), "[play]") and !Str.contains(button_row_for(quit), "[guess]")
}
## 44. Reset keeps the converter setup, rotates a seen phrase set
## (no reset-convert-replay oracle), and reset/help/example reject
## extra arguments in any capitalisation instead of swallowing them.
expect {
    m1 = update(update(init(0), 1, "convert Hello World App"), 1, "save")
    p = update(m1, 1, "play")
    g = update(p, 1, "guess hello-world-app")
    r = update(g, 1, "reset")
    replay = update(r, 1, "play")
    capital = update(p, 1, "Reset")
    extra = update(p, 1, "reset now")
    help_extra = update(p, 1, "help foo")
    example_extra = update(p, 1, "example foo")
    help_upper = update(p, 1, "HELP")
    pristine = update(init(5), 1, "reset")
    r.ok and r.game_status == 0 and r.game_level == 0 and r.game_score == 0 and
        r.input == "Hello World App" and r.saved == ["Hello World App"] and
        List.len(Workspace.recent_entries(r.workspace)) == 1 and
        r.game_variant == 1 and Str.contains(replay.message, "Purple Rocket Launch") and
        capital.ok and capital.game_variant == 1 and capital.input == "Hello World App" and
        !extra.ok and extra.game_status == 1 and extra.game_level == 1 and
        !help_extra.ok and !example_extra.ok and example_extra.input == "Hello World App" and
        help_upper.ok and help_upper.message == full_help and
        pristine.ok and pristine.game_variant == 5
}
## 45. Generated phrase sets (4-12) play to a win and a loss, the
## seed distinguishes twelve sets, and cycling quit/next three
## times no longer returns to the memorised first set.
expect {
    answers_v3 = ["guess daring-lantern-zephyr", "guess frosty_falcon_beacon", "guess ivoryIslandCinder", "guess AmberLanternDelta", "guess COPPER_FALCON_ECLIPSE_YARN", "guess ember-island-fjord-valley"]
    won_v3 = List.fold(answers_v3, update(init(3), 1, "play"), |m, cmd| update(m, 1, cmd))
    wrongs = ["guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope"]
    lost_v3 = List.fold(wrongs, update(init(3), 1, "play"), |m, cmd| update(m, 1, cmd))
    hinted_v3 = update(update(update(init(3), 1, "play"), 1, "hint"), 1, "hint")
    cycle1 = update(update(update(init(0), 1, "play"), 1, "quit"), 1, "next")
    cycle2 = update(update(cycle1, 1, "quit"), 1, "next")
    cycle3 = update(update(cycle2, 1, "quit"), 1, "next")
    won_v3.ok and won_v3.game_status == 2 and won_v3.game_score == 2200 and
        Str.contains(won_v3.message, "Grade: S") and restore(snapshot(won_v3)) == won_v3 and
        !lost_v3.ok and lost_v3.game_status == 3 and Str.contains(lost_v3.message, "daring-lantern-zephyr") and
        Str.contains(hinted_v3.message, "dar") and Str.contains(hinted_v3.message, "21 characters") and
        cycle3.game_variant == 3 and Str.contains(cycle3.message, "Daring Lantern Zephyr") and
        init(11).game_variant == 11 and init(12).game_variant == 0 and
        restore(snapshot(init(3))) == init(3)
}
## 46. Grades span the reachable winning range: the cheapest win
## (both hints and two wrong guesses every round) scores the 1530
## floor and grades D, a clean 2200 grades S.
expect {
    cheapest_cmds = ["hint", "hint", "guess nope", "guess nope", "guess hello-world-app",
        "hint", "hint", "guess nope", "guess nope", "guess user_profile_page",
        "hint", "hint", "guess nope", "guess nope", "guess shoppingCartTotal",
        "hint", "hint", "guess nope", "guess nope", "guess GameOverScreen",
        "hint", "hint", "guess nope", "guess nope", "guess MAX_RETRY_COUNT",
        "hint", "hint", "guess nope", "guess nope", "guess quarter-arcade-champion"]
    cheapest = List.fold(cheapest_cmds, update(init(0), 1, "play"), |m, cmd| update(m, 1, cmd))
    cheapest.game_status == 2 and cheapest.game_score == 1530 and
        Str.contains(cheapest.message, "Grade: D") and
        game_grade(2200) == "S" and game_grade(2100) == "S" and game_grade(2099) == "A" and
        game_grade(1950) == "A" and game_grade(1949) == "B" and game_grade(1850) == "B" and
        game_grade(1849) == "C" and game_grade(1750) == "C" and game_grade(1749) == "D"
}
## 47. Forged snapshot relations are rejected whole: tries refunded
## against the mistake count, streak kept through a mistake, score
## below the cheapest-clear floor, an undo prev_* that is not one
## live transition away, duplicate singleton rows, and absurd caps.
## A pre-expansion restart row (set 3 wrapping to set 1) still loads.
expect {
    legit = "game\t2\t100\t3\t3\t0\t1\t1\t1\t0\t3\t3\t0\t0\t1\t1\t0\t0\t0\t0"
    restore(snapshot_with_game_row(legit)).game_level == 2 and
        restore(snapshot_with_game_row("game\t2\t90\t3\t3\t0\t1\t1\t1\t0\t3\t3\t0\t0\t1\t1\t0\t0\t0\t0")) == init(0) and
        restore(snapshot_with_game_row("game\t1\t0\t3\t3\t0\t0\t1\t0\t0\t3\t3\t0\t0\t0\t1\t0\t2\t0\t0")) == init(0) and
        restore(snapshot_with_game_row("game\t3\t300\t3\t2\t0\t2\t1\t0\t0\t3\t3\t0\t0\t0\t0\t0\t1\t0\t0")) == init(0) and
        restore(snapshot_with_game_row("game\t6\t1000\t3\t3\t0\t0\t1\t0\t0\t3\t3\t0\t0\t0\t0\t0\t0\t0\t0")) == init(0) and
        restore(snapshot_with_game_row("game\t6\t1000\t3\t3\t0\t1\t2\t0\t0\t3\t3\t0\t0\t0\t0\t0\t0\t0\t0")) == init(0) and
        restore("${snapshot_with_game_row(legit)}\n${legit}") == init(0) and
        restore("ws1\nstate\t\nstate\t\ncaps\t10\t10\t1\nactive\t\t") == init(0) and
        restore("ws1\nstate\t\ncaps\t99999\t10\t1\nactive\t\t") == init(0) and
        restore(snapshot_with_game_row("game\t1\t0\t3\t3\t0\t0\t1\t1\t0\t3\t3\t0\t0\t0\t1\t0\t0\t2\t0")).game_variant == 0 and
        restore(snapshot_with_game_row("game\t1\t0\t3\t3\t0\t0\t1\t0\t0\t3\t3\t0\t0\t0\t1\t12\t0\t0\t0")) == init(0)
}
## 48. No oracle leaks mid-round through help, export, presets, or a
## wrong guess: the answer form stays out of view, records, and
## messages while the converter is paused.
expect {
    m1 = update(init(0), 1, "convert Hello World App")
    p = update(m1, 1, "play")
    h = update(p, 1, "help")
    e = update(p, 1, "export csv")
    pr = update(p, 1, "preset 1")
    w = update(p, 1, "guess nope")
    h.ok and h.game_status == 1 and !Str.contains(view(h), "hello-world-app") and
        !e.ok and !pr.ok and pr.input == "Hello World App" and
        !w.ok and !Str.contains(w.message, "hello-world-app") and
        !Str.contains(records(w), "hello-world-app")
}
## 49. A win escalates the tier: +25 a round, pricier hints, and
## from tier 2 only one hint a round. Tier survives snapshots.
expect {
    answers = ["guess hello-world-app", "guess user_profile_page", "guess shoppingCartTotal", "guess GameOverScreen", "guess MAX_RETRY_COUNT", "guess quarter-arcade-champion"]
    won = List.fold(answers, update(init(0), 1, "play"), |m, cmd| update(m, 1, cmd))
    tier1 = update(won, 1, "next")
    hinted = update(update(tier1, 1, "hint"), 1, "guess purple-rocket-launch")
    answers_v1 = ["guess purple-rocket-launch", "guess daily_quest_reward", "guess hiddenTreasureMap", "guess CrystalDragonCave", "guess TURBO_BOOST_MODE", "guess golden-pixel-trophy"]
    won1 = List.fold(answers_v1, tier1, |m, cmd| update(m, 1, cmd))
    tier2 = update(won1, 1, "next")
    hint2 = update(update(tier2, 1, "hint"), 1, "hint")
    reset_won = update(won, 1, "reset")
    won.game_tier == 0 and tier1.game_tier == 1 and tier1.game_variant == 1 and
        restore(snapshot(tier1)) == tier1 and hinted.game_score == 100 and
        won1.game_status == 2 and won1.game_score == 2350 and Str.contains(won1.message, "Grade: S") and
        restore(snapshot(won1)) == won1 and tier2.game_tier == 2 and
        !hint2.ok and hint2.game_hints == 1 and !Str.contains(button_row_for(hint2), "[hint]") and
        reset_won.game_tier == 1 and update(reset_won, 1, "play").game_tier == 1
}
## 50. A loss grades F and eases the tier; its unpaid hints join
## the debt deducted from the next game's first award.
expect {
    answers = ["guess hello-world-app", "guess user_profile_page", "guess shoppingCartTotal", "guess GameOverScreen", "guess MAX_RETRY_COUNT", "guess quarter-arcade-champion"]
    won = List.fold(answers, update(init(0), 1, "play"), |m, cmd| update(m, 1, cmd))
    tier1 = update(won, 1, "next")
    wrongs = ["guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope"]
    lost1 = List.fold(wrongs, tier1, |m, cmd| update(m, 1, cmd))
    eased = update(lost1, 1, "next")
    hinted_lost = List.fold(List.concat(["hint", "hint"], wrongs), update(init(0), 1, "play"), |m, cmd| update(m, 1, cmd))
    indebted = update(hinted_lost, 1, "next")
    paid = update(indebted, 1, "guess purple-rocket-launch")
    lost1.game_status == 3 and lost1.game_tier == 1 and Str.contains(lost1.message, "Grade: F") and
        Str.contains(view(lost1), "Grade: F") and eased.game_tier == 0 and eased.game_variant == 2 and
        hinted_lost.game_status == 3 and indebted.game_debt == 45 and
        restore(snapshot(indebted)) == indebted and paid.game_score == 55 and paid.game_debt == 0
}
## 51. Hint debt survives quit, reset, and snapshot restore, and is
## paid out of the next correct award instead of being erased.
expect {
    p = update(init(0), 1, "play")
    quit = update(update(update(p, 1, "hint"), 1, "hint"), 1, "quit")
    replay = update(quit, 1, "next")
    paid = update(replay, 1, "guess purple-rocket-launch")
    reset = update(update(p, 1, "hint"), 1, "reset")
    restored = restore(snapshot(reset))
    reset_paid = update(update(restored, 1, "play"), 1, "guess purple-rocket-launch")
    undone = update(paid, 1, "undo")
    repaid = update(undone, 1, "guess purple-rocket-launch")
    quit.game_debt == 45 and restore(snapshot(quit)) == quit and
        replay.game_debt == 45 and paid.game_score == 55 and paid.game_debt == 0 and
        reset.game_debt == 15 and reset.game_variant == 1 and restored.game_debt == 15 and
        reset_paid.game_score == 85 and reset_paid.game_debt == 0 and
        undone.ok and undone.game_level == 1 and undone.game_debt == 45 and
        repaid.game_score == 55 and repaid.game_debt == 0
}
## 52. Hint costs escalate (15 then 30 at tier 0) and the debt cap
## refuses further hints; forged tier/debt rows are rejected whole
## while legacy 20-column rows restore at tier 0 with no debt.
expect {
    two_hints = update(update(update(update(init(0), 1, "play"), 1, "hint"), 1, "hint"), 1, "guess hello-world-app")
    indebted = restore(snapshot_with_game_row("game\t1\t0\t3\t3\t0\t0\t1\t0\t0\t3\t3\t0\t0\t0\t0\t0\t0\t0\t0\t0\t190\t0\t0"))
    refused = update(indebted, 1, "hint")
    paid = update(indebted, 1, "guess hello-world-app")
    two_hints.game_score == 55 and indebted.game_debt == 190 and
        !refused.ok and refused.game_hints == 0 and !Str.contains(button_row_for(indebted), "[hint]") and
        paid.game_level == 2 and paid.game_score == 0 and paid.game_debt == 90 and
        restore(snapshot(paid)) == paid and
        restore(snapshot_with_game_row("game\t1\t0\t3\t3\t0\t0\t1\t0\t0\t3\t3\t0\t0\t0\t0\t0\t0\t0\t0\t6\t0\t0\t0")) == init(0) and
        restore(snapshot_with_game_row("game\t1\t0\t3\t3\t0\t0\t1\t0\t0\t3\t3\t0\t0\t0\t0\t0\t0\t0\t0\t0\t201\t0\t0")) == init(0) and
        restore(snapshot_with_game_row("game\t2\t100\t3\t3\t0\t1\t1\t1\t0\t3\t3\t0\t0\t1\t1\t0\t0\t0\t0")).game_tier == 0
}
## 53. Junk, empty, and wrong-arity input is a loud ERROR and
## atomically changes nothing (the snapshot is byte-identical).
expect {
    p = update(update(init(0), 1, "play"), 1, "hint")
    junk = ["", "frobnicate", "guess a b", "hint please", "play now", "quit now", "score now", "undo now"]
    results = List.map(junk, |cmd| update(p, 1, cmd))
    idle_junk = update(update(init(0), 1, "convert Hello World"), 1, "save extra")
    List.all(results, |r| !r.ok and Str.contains(r.message, "ERROR") and snapshot(r) == snapshot(p)) and
        !idle_junk.ok and Str.contains(idle_junk.message, "ERROR") and idle_junk.saved == []
}
## 54. GOAL/SCORE/DANGER lines are present in every state and the
## lowercase Buttons labels parse verbatim (score/help included).
expect {
    p = update(init(0), 1, "play")
    scored = update(p, 1, "score")
    helped = update(p, 1, "help")
    answers = ["guess hello-world-app", "guess user_profile_page", "guess shoppingCartTotal", "guess GameOverScreen", "guess MAX_RETRY_COUNT", "guess quarter-arcade-champion"]
    won = List.fold(answers, p, |m, cmd| update(m, 1, cmd))
    Str.contains(view(init(0)), "GOAL:") and Str.contains(view(init(0)), "SCORE:") and
        Str.contains(view(init(0)), "DANGER:") and
        Str.contains(view(p), "GOAL: clear 6/6 rounds at tier 0; 2100+") and
        Str.contains(view(p), "SCORE: 0") and Str.contains(view(p), "DANGER:") and
        scored.ok and snapshot(scored) == snapshot(p) and helped.ok and snapshot(helped) == snapshot(p) and
        button_row_for(won) == "Buttons: [next] [play] [score] [help] [reset]" and
        Str.contains(view(won), "DANGER: next escalates to tier 1")
}
## 55. Even a five-round clear that then loses grades F (the loss
## grade is capped), and next rotates to a fresh phrase set.
expect {
    answers = ["guess hello-world-app", "guess user_profile_page", "guess shoppingCartTotal", "guess GameOverScreen", "guess MAX_RETRY_COUNT"]
    cleared5 = List.fold(answers, update(init(0), 1, "play"), |m, cmd| update(m, 1, cmd))
    wrongs = ["guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope", "guess nope"]
    lost = List.fold(wrongs, cleared5, |m, cmd| update(m, 1, cmd))
    nxt = update(lost, 1, "next")
    cleared5.game_score == 1560 and lost.game_status == 3 and lost.game_score == 1560 and
        Str.contains(lost.message, "Grade: F") and Str.contains(view(lost), "SCORE: 1560 | Grade: F") and
        nxt.game_variant == 1 and nxt.game_tier == 0 and Str.contains(nxt.message, "Purple Rocket Launch")
}
## 56. Forged workspace rows beyond their caps are rejected whole:
## history longer than history_cap and undo deeper than undo_cap.
expect {
    restore("ws1\nstate\t\ncaps\t1\t10\t3\nactive\t\t\nhistory\t1\ta\tconvert a\ts\nhistory\t2\tb\tconvert b\ts") == init(0) and
        restore("ws1\nstate\t\ncaps\t10\t1\t1\nactive\t\t\nundo\tconvert a\ts\nundo\tconvert b\ts") == init(0) and
        restore("ws1\nstate\t\ncaps\t10\t1\t1\nactive\t\t\nundo\tconvert a\ts").game_status == 0
}
