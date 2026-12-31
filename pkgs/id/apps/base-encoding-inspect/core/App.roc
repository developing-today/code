import kit.Commands
import kit.Panel
import encoding.Base16
import encoding.Base32
import encoding.Base58
import encoding.Base64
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

## `lines` holds the last result and `command` the input line that made it.
## The game fields hold the decode challenge: status 0 none, 1 playing,
## 2 won, 3 lost. game_variant (0 to 2, from the init seed) picks which
## set of words the rounds use. The prev_* fields mirror the game state
## from before the last guess or hint; undo may only take back a correct
## guess, so tries, hints and lives already spent are never refunded.
## game_bank is score banked by winning earlier cycles and game_cycle
## counts those wins: next after a win banks the cycle score and starts
## a harder cycle with fewer lives, while a loss or quit keeps the bank
## but discards the unfinished cycle's score.
Model : {
    lines : List(Str),
    command : Str,
    message : Str,
    ok : Bool,
    game_variant : U64,
    game_level : U64,
    game_score : U64,
    game_lives : U64,
    game_tries : U64,
    game_hints : U64,
    game_streak : U64,
    game_status : U64,
    game_bank : U64,
    game_cycle : U64,
    prev_level : U64,
    prev_score : U64,
    prev_lives : U64,
    prev_tries : U64,
    prev_hints : U64,
    prev_streak : U64,
    prev_status : U64,
    has_prev : Bool,
}

title = "Base Encoding Inspector"
app_id = "base-encoding-inspect"
help = "GOAL: clear all 6 decode rounds. Type play to start, then guess <word> (or just the word) to decode each encoded word; a win is graded A to F, and next after a win banks the score and starts a harder cycle with fewer lives. hint gives up to 2 hints a round at 15 points each, deducted from the round award or, on quit or loss, from the cycle score and then the bank, so a hint is never free; undo takes back a correct guess only, so tries, hints and lives spent cannot be refunded; score, quit and next also work, and reset is paused while a game is running. The inspector is paused and its previous result hidden while a game is running, so it cannot decode for you. Inspector: enter encode and some text, like encode hello, to see it as hex, base32, base58, base64 and base64url. Enter hex, base32, base58, base64 or base64url and encoded text to decode it, or detect and the text to see which encodings accept it."
button_row = "Buttons: [play] [guess] [hint] [undo] [next] [quit] [reset]"

limit : U64
limit = 1024

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

## While a game is running the previous inspector result is hidden as
## well as paused: it may happen to show the round's word (the example
## encodes hello, a round answer), and the tool must not decode for you.
## The lines are kept in the model and reappear when the game ends.
panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: List.concat(game_lines(model), List.concat(if model.game_status == 1 { [] } else { model.lines }, [button_row])), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

lines : Model -> List(Str)
lines = |model| model.lines

init : U64 -> Model
init = |seed| {
    lines: [],
    command: "",
    message: help,
    ok: Bool.True,
    game_variant: seed % 3,
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_hints: 0,
    game_streak: 0,
    game_status: 0,
    game_bank: 0,
    game_cycle: 0,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 3,
    prev_tries: 3,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    has_prev: Bool.False,
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(canonical_command(raw), limit) {
    TooLong => Commands.fail(model, "Use at most 1024 UTF-8 bytes. Enter help for an example.")
    Multiline => Commands.fail(model, "Enter one line at a time: the text cannot hold a line break.")
    Help => { ..model, ok: Bool.True, message: "Encode treats the text as UTF-8, exactly as typed after encode and one space. ${help}" }
    Reset => reset_game(model)
    Example => apply(model, "encode hello", ["encode", "hello"])
    Submit(words) => apply(model, line_of(raw), words)
}

## A whole-line help, reset or example in any case, or as a button label
## like [Reset], reaches Commands.read in its canonical spelling. Any
## other line is passed through exactly as typed, so encoded and plain
## text keep their case.
canonical_command : Str -> Str
canonical_command = |raw| {
    word = normalize_verb(line_of(raw))
    if word == "reset" or word == "help" or word == "example" {
        word
    } else {
        raw
    }
}

## Reset clears any finished game and the banked score, but keeps the
## inspector setup (its last result and command) and never wipes a game
## in progress: quit first. The seed variant is kept before the first
## game and advanced after one, so reset cannot be used to replay the
## same words or to farm a banked score.
reset_game : Model -> Model
reset_game = |model| {
    if model.game_status == 1 {
        Commands.fail(model, "Reset is paused during round ${model.game_level.to_str()}/6: guess, hint, undo or quit first. Nothing was cleared.")
    } else {
        variant = if model.game_level > 0 { (model.game_variant + 1) % 3 } else { model.game_variant }
        { ..init(0), lines: model.lines, command: model.command, game_variant: variant, message: "Reset: game and bank cleared; inspector result kept. Type play for a fresh decode challenge, or keep inspecting." }
    }
}

## A finished inspector command, keeping the game state as it was.
done : Model, Str, List(Str), Str -> Model
done = |model, command, result, message| { ..model, lines: result, command, ok: Bool.True, message }

Codec : [Hex, B32, B58, B64, B64Url]

codecs : List(Codec)
codecs = [Hex, B32, B58, B64, B64Url]

name : Codec -> Str
name = |codec| match codec {
    Hex => "Hex"
    B32 => "Base32"
    B58 => "Base58"
    B64 => "Base64"
    B64Url => "Base64url"
}

encode : Codec, List(U8) -> Str
encode = |codec, bytes| match codec {
    Hex => Base16.encode(bytes)
    B32 => Base32.encode(bytes)
    B58 => Base58.encode(bytes)
    B64 => Base64.encode(bytes)
    B64Url => Base64.encode_url(bytes)
}

decode : Codec, Str -> Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
decode = |codec, text| match codec {
    Hex => Base16.decode(text)
    B32 => Base32.decode(text)
    B58 => Base58.decode(text)
    B64 => Base64.decode(text)
    B64Url => Base64.decode_url(text)
}

apply : Model, Str, List(Str) -> Model
apply = |model, line, words| {
    verb = normalize_verb(Commands.arg(words, 0))
    second = normalize_verb(Commands.arg(words, 1))
    extra = List.len(words) > 1
    allowed_phrase = List.len(words) == 2 and ((is_start_verb(verb) and (second == "again" or second == "game" or second == "round")) or (verb == "give" and second == "up"))
    if model.game_status == 1 and is_tool_verb(verb) {
        Commands.fail(model, "Inspector paused during round ${model.game_level.to_str()}/6: guess, hint, undo or quit first. The tool will not decode for you.")
    } else if is_no_arg_verb(verb) and extra and !allowed_phrase {
        Commands.fail(model, "Type ${verb} on its own, with nothing after it. Nothing was changed and no try was spent.")
    } else {
        match verb {
            "play" => start_game(model)
            "start" => start_game(model)
            "begin" => start_game(model)
            "next" => start_game(model)
            "again" => start_game(model)
            "restart" => start_game(model)
            "guess" => make_guess(model, after_words(line, 1))
            "hint" => game_hint(model)
            "clue" => game_hint(model)
            "undo" => undo_game(model)
            "quit" => quit_game(model)
            "giveup" => quit_game(model)
            "give-up" => quit_game(model)
            "surrender" => quit_game(model)
            "give" => if second == "up" {
                quit_game(model)
            } else if model.game_status == 1 {
                make_guess(model, line)
            } else {
                Commands.fail(model, help)
            }
            "skip" => no_skip(model)
            "reveal" => no_skip(model)
            "answer" => no_skip(model)
            "solve" => no_skip(model)
            "score" => score_game(model)
            "status" => score_game(model)
            "reset" => reset_game(model)
            "help" => { ..model, ok: Bool.True, message: "Encode treats the text as UTF-8, exactly as typed after encode and one space. ${help}" }
            "example" => apply(model, "encode hello", ["encode", "hello"])
            "encode" => {
                bytes = Str.to_utf8(after_words(line, 1))
                done(model, line, show(bytes), "Encoded ${size(bytes)} of UTF-8 text.")
            }
            "hex" => from(model, line, Hex, Str.join_with(List.drop_first(words, 1), ""))
            "base32" => one_word(model, line, B32, words)
            "base58" => one_word(model, line, B58, words)
            "base64" => one_word(model, line, B64, words)
            "base64url" => one_word(model, line, B64Url, words)
            "detect" => detect(model, line, words)
            _ => if model.game_status == 1 {
                make_guess(model, line)
            } else {
                Commands.fail(model, help)
            }
        }
    }
}

is_tool_verb : Str -> Bool
is_tool_verb = |verb| verb == "encode" or verb == "hex" or verb == "base32" or verb == "base58" or verb == "base64" or verb == "base64url" or verb == "detect"

is_start_verb : Str -> Bool
is_start_verb = |verb| verb == "play" or verb == "start" or verb == "begin" or verb == "next" or verb == "again" or verb == "restart"

## Commands that take no argument. Trailing junk after one is refused
## outright instead of being silently ignored (or, mid-game, spending a
## try as a bare guess).
is_no_arg_verb : Str -> Bool
is_no_arg_verb = |verb| is_start_verb(verb) or verb == "hint" or verb == "clue" or verb == "undo" or verb == "quit" or verb == "giveup" or verb == "give-up" or verb == "surrender" or verb == "skip" or verb == "reveal" or verb == "answer" or verb == "solve" or verb == "score" or verb == "status" or verb == "reset" or verb == "help" or verb == "example"

## A verb in any case, or a button label like [Play] or [Guess], is the
## same command. Only the verb is folded; arguments keep their case.
normalize_verb : Str -> Str
normalize_verb = |verb| {
    bytes = Str.to_utf8(lower_ascii(trim_spaces(verb)))
    if List.len(bytes) >= 2 and List.first(bytes) == Ok(91) and List.last(bytes) == Ok(93) {
        Str.from_utf8_lossy(List.drop_last(List.drop_first(bytes, 1), 1))
    } else {
        Str.from_utf8_lossy(bytes)
    }
}

## There is no skip and no reveal: the word is never given away free,
## and asking spends no try either.
no_skip : Model -> Model
no_skip = |model| {
    if model.game_status == 1 {
        Commands.fail(model, "No skip or reveal: guess the word, take a hint, or quit. No try was spent.")
    } else {
        Commands.fail(model, "No game is running. Type play to start the decode challenge.")
    }
}

## Every encoding of `bytes`, with the bytes as text when they are
## printable UTF-8.
show : List(U8) -> List(Str)
show = |bytes| {
    if List.is_empty(bytes) {
        ["Empty input, 0 bytes"]
    } else {
        List.concat([size(bytes), "Text ${as_text(bytes)}"], List.map(codecs, |codec| "${name(codec)} ${encode(codec, bytes)}"))
    }
}

size : List(U8) -> Str
size = |bytes| {
    count = List.len(bytes)
    if count == 1 { "1 byte" } else { "${count.to_str()} bytes" }
}

as_text : List(U8) -> Str
as_text = |bytes| {
    printable = List.all(bytes, |b| b >= 32 and b != 127)
    match Str.from_utf8(bytes) {
        Ok(text) if printable => text
        _ => "(not printable UTF-8)"
    }
}

one_word : Model, Str, Codec, List(Str) -> Model
one_word = |model, line, codec, words| {
    if List.len(words) > 2 {
        Commands.fail(model, "Give the ${name(codec)} text as one word, without spaces.")
    } else {
        from(model, line, codec, Commands.arg(words, 1))
    }
}

from : Model, Str, Codec, Str -> Model
from = |model, line, codec, text| {
    if text == "" {
        Commands.fail(model, "Enter ${command_word(codec)} and the encoded text, like ${command_word(codec)} ${encode(codec, Str.to_utf8("hello"))}.")
    } else {
        match decode(codec, text) {
            Ok(bytes) => done(model, line, show(bytes), "Decoded ${name(codec)} to ${size(bytes)}.")
            Err(problem) => Commands.fail(model, explain(codec, text, problem))
        }
    }
}

command_word : Codec -> Str
command_word = |codec| match codec {
    Hex => "hex"
    B32 => "base32"
    B58 => "base58"
    B64 => "base64"
    B64Url => "base64url"
}

## Why `text` is not valid in the encoding, naming the first bad character
## by its position counted in characters from 1.
explain : Codec, Str, [InvalidChar(U64), BadLength, BadPadding, TrailingBits] -> Str
explain = |codec, text, problem| match problem {
    InvalidChar(offset) => {
        bytes = Str.to_utf8(text)
        c = List.get(bytes, offset) ?? 0
        place = List.len(List.keep_if(List.take_first(bytes, offset), |b| b < 128 or b >= 192)) + 1
        "${name(codec)} cannot contain ${shown(c)} at position ${place.to_str()}.${hint(codec, c)}"
    }
    BadLength => "${count_chars(text)} ${name(codec)} characters do not make whole bytes: one is missing or extra."
    BadPadding => match codec {
        Hex => "Hex has no = padding."
        B58 => "Base58 has no = padding."
        B32 => "The = padding does not fit: base32 pads to a multiple of 8 characters."
        _ => "The = padding does not fit: ${name(codec)} pads to a multiple of 4 characters."
    }
    TrailingBits => "The last character holds bits that should be zero, so this is not the ${name(codec)} encoding of any bytes."
}

count_chars : Str -> Str
count_chars = |text| List.len(List.keep_if(Str.to_utf8(text), |b| b < 128 or b >= 192)).to_str()

shown : U8 -> Str
shown = |c| {
    if c >= 128 {
        "a non-ASCII character"
    } else if c == 61 {
        "= padding"
    } else if c < 33 or c == 127 {
        "a control character"
    } else {
        "'${Str.from_utf8_lossy([c])}'"
    }
}

## A pointer to the encoding the character probably came from.
hint : Codec, U8 -> Str
hint = |codec, c| match codec {
    B64 if c == 45 or c == 95 => " It looks like base64url: try base64url."
    B64Url if c == 43 or c == 47 => " It looks like standard base64: try base64."
    B58 if c == 48 or c == 79 or c == 73 or c == 108 => " Base58 leaves out 0, O, I and l so that no two characters look alike."
    Hex if (c >= 103 and c <= 122) or (c >= 71 and c <= 90) => " Hex uses only 0 to 9 and a to f."
    _ => ""
}

## Which encodings accept the text, and why the others do not.
detect : Model, Str, List(Str) -> Model
detect = |model, line, words| {
    text = Commands.arg(words, 1)
    if text == "" or List.len(words) > 2 {
        Commands.fail(model, "Enter detect and one word of encoded text, like detect aGVsbG8=.")
    } else {
        results = List.map(codecs, |codec| match decode(codec, text) {
            Ok(bytes) => { codec, good: Bool.True, line: "${name(codec)}: ${size(bytes)}, text ${as_text(bytes)}" }
            Err(problem) => { codec, good: Bool.False, line: "${name(codec)}: no. ${explain(codec, text, problem)}" }
        })
        accepted = List.map(List.keep_if(results, |r| r.good), |r| name(r.codec))
        count = List.len(accepted)
        message = if count == 0 {
            "No encoding accepts this text."
        } else if count == 1 {
            "Only ${Str.join_with(accepted, "")} accepts this text."
        } else {
            "${Str.join_with(List.drop_last(accepted, 1), ", ")} and ${Str.join_with(List.drop_first(accepted, count - 1), "")} accept this text."
        }
        done(model, line, List.map(results, |r| r.line), message)
    }
}

## The decode challenge: 6 rounds of encoded words, from a short hex
## word up to a longer one. The init seed picks one of three word sets
## (variant 0, 1 or 2) with the same encodings and word lengths, and
## each new game after the first advances to the next set, so replaying
## does not repeat the same answers. Encodings checked against the
## inspector's own codecs and an independent encoder: 636174 is cat in
## hex, ZG9n is dog in base64, MZXW6=== is foo in base32, Cn8eVZg is
## hello in base58, YXJjYWRl is arcade in base64 and 71756172746572 is
## quarter in hex; likewise pig/hen/bar/world/planet/journey and
## fox/owl/zip/coder/rocket/compass in the same encodings.
Round : { label : Str, encoded : Str, answer : Str, hint1 : Str }

round_info : U64, U64 -> Round
round_info = |variant, level| {
    label = if level == 2 or level == 5 {
        "Base64"
    } else if level == 3 {
        "Base32"
    } else if level == 4 {
        "Base58"
    } else {
        "Hex"
    }
    hint1 = if level == 1 {
        "hex writes each byte as two digits; lowercase letters run from 61 for a upwards."
    } else if level == 2 {
        "base64 writes three bytes as four characters from A-Z, a-z, 0-9, + and /; four characters with no padding is three letters."
    } else if level == 3 {
        "base32 uses A-Z and 2-7, padded with = to a multiple of 8 characters; three = signs mean three bytes."
    } else if level == 4 {
        "base58 is the Bitcoin alphabet with no padding, and it leaves out 0, O, I and l so nothing looks alike."
    } else if level == 5 {
        "split it into two base64 groups of four characters: each group is three letters."
    } else {
        "read the hex in pairs, one byte a pair; lowercase letters run from 61 for a to 7a for z."
    }
    answer = if variant == 1 {
        if level == 1 { "pig" } else if level == 2 { "hen" } else if level == 3 { "bar" } else if level == 4 { "world" } else if level == 5 { "planet" } else { "journey" }
    } else if variant == 2 {
        if level == 1 { "fox" } else if level == 2 { "owl" } else if level == 3 { "zip" } else if level == 4 { "coder" } else if level == 5 { "rocket" } else { "compass" }
    } else {
        if level == 1 { "cat" } else if level == 2 { "dog" } else if level == 3 { "foo" } else if level == 4 { "hello" } else if level == 5 { "arcade" } else { "quarter" }
    }
    encoded = if variant == 1 {
        if level == 1 { "706967" } else if level == 2 { "aGVu" } else if level == 3 { "MJQXE===" } else if level == 4 { "EUYUqQf" } else if level == 5 { "cGxhbmV0" } else { "6a6f75726e6579" }
    } else if variant == 2 {
        if level == 1 { "666f78" } else if level == 2 { "b3ds" } else if level == 3 { "PJUXA===" } else if level == 4 { "CDfmXHT" } else if level == 5 { "cm9ja2V0" } else { "636f6d70617373" }
    } else {
        if level == 1 { "636174" } else if level == 2 { "ZG9n" } else if level == 3 { "MZXW6===" } else if level == 4 { "Cn8eVZg" } else if level == 5 { "YXJjYWRl" } else { "71756172746572" }
    }
    { label, encoded, answer, hint1 }
}

current_round : Model -> Round
current_round = |model| round_info(model.game_variant, model.game_level)

## The text of hint 1 or 2 for a round, shared by the hint command,
## the panel (so a taken hint stays visible) and snapshot restore.
hint_text : Round, U64 -> Str
hint_text = |info, taken| {
    if taken <= 1 {
        "Hint 1: ${info.hint1}"
    } else {
        first = Str.from_utf8_lossy([List.get(Str.to_utf8(info.answer), 0) ?? 63])
        "Hint 2: the word starts with '${first}' and has ${List.len(Str.to_utf8(info.answer)).to_str()} letters."
    }
}

danger_text : U64, U64 -> Str
danger_text = |lives, tries| {
    if tries == 1 {
        " DANGER: last try this round."
    } else if lives == 1 {
        " DANGER: last life."
    } else {
        ""
    }
}

game_lines : Model -> List(Str)
game_lines = |model| {
    if model.game_status == 1 {
        info = current_round(model)
        hint_lines = if model.game_hints >= 2 {
            [hint_text(info, 1), hint_text(info, 2)]
        } else if model.game_hints == 1 {
            [hint_text(info, 1)]
        } else {
            []
        }
        List.concat(
            [
                "Round ${model.game_level.to_str()}/6  Score ${total_score(model).to_str()}  Bank ${model.game_bank.to_str()}  Cycle ${(model.game_cycle + 1).to_str()}  Lives ${model.game_lives.to_str()}  Tries ${model.game_tries.to_str()}  Streak ${model.game_streak.to_str()}  Hints ${model.game_hints.to_str()}/2",
                "Decode this ${info.label}: ${info.encoded}",
                "GOAL: clear all 6 rounds. Type guess <word>; hint costs 15 from this round's award.${danger_text(model.game_lives, model.game_tries)}",
            ],
            hint_lines,
        )
    } else if model.game_status == 2 {
        [
            "YOU WIN! Final score ${total_score(model).to_str()}. Grade ${grade_for(model.game_score)}.",
            "GOAL met: cleared all 6 rounds with ${model.game_lives.to_str()} lives left. Type next to bank the score and play a harder cycle, or use the inspector.",
        ]
    } else if model.game_status == 3 {
        info = current_round(model)
        [
            "Game over. Final score ${total_score(model).to_str()}. Grade ${grade_for(model.game_score)}.",
            "GOAL missed at round ${model.game_level.to_str()}/6. The word was ${info.answer}. Type next to retry (bank kept), or use the inspector.",
        ]
    } else if model.game_level > 0 {
        [
            "Decode challenge quit at round ${model.game_level.to_str()}/6. Score ${total_score(model).to_str()}.",
            "GOAL not met. Type play to start again (bank kept), or use the inspector.",
        ]
    } else {
        ["GOAL: clear all 6 decode rounds (hex, base64, base32, base58, longer base64, longer hex). Type play to start."]
    }
}

prompt_message : U64, U64, U64, U64, U64 -> Str
prompt_message = |variant, level, score, lives, tries| {
    info = round_info(variant, level)
    "Round ${level.to_str()}/6, score ${score.to_str()}: decode this ${info.label}: ${info.encoded}. Type guess <word>.${danger_text(lives, tries)}"
}

## Total shown to the player: banked score from won cycles plus the
## current cycle's score. The grade judges the current cycle alone, so
## a banked score cannot dress up a poor cycle.
total_score : Model -> U64
total_score = |model| model.game_bank + model.game_score

grade_for : U64 -> Str
grade_for = |score| {
    if score >= 2100 { "A" } else if score >= 1900 { "B" } else if score >= 1700 { "C" } else if score >= 1000 { "D" } else { "F" }
}

## Later cycles are harder: each banked win costs a starting life.
lives_for_cycle : U64 -> U64
lives_for_cycle = |cycle| {
    if cycle == 0 { 3 } else if cycle == 1 { 2 } else { 1 }
}

sub_floor : U64, U64 -> U64
sub_floor = |value, amount| if value > amount { value - amount } else { 0 }

## Hint points owed this round, charged on quit or loss against the
## cycle score first and then the bank, so a hint taken at score 0 in
## a banked cycle is not free either.
score_after_hints : Model -> U64
score_after_hints = |model| sub_floor(model.game_score, 15 * model.game_hints)

bank_after_hints : Model -> U64
bank_after_hints = |model| sub_floor(model.game_bank, sub_floor(15 * model.game_hints, model.game_score))

win_message : U64, U64 -> Str
win_message = |score, total| "YOU WIN! Final score ${total.to_str()}. Grade ${grade_for(score)}. Type next to bank it and play a harder cycle, or use the inspector."

lost_message : U64, U64, U64, U64 -> Str
lost_message = |variant, level, score, total| "Out of lives. The word was ${round_info(variant, level).answer}. Final score ${total.to_str()}. Grade ${grade_for(score)}. Type next to retry (bank kept), or use the inspector."

quit_message : U64, U64 -> Str
quit_message = |level, total| "Game quit at round ${level.to_str()}/6 with score ${total.to_str()}. Type play to start again (bank kept), or use the inspector."

## The message a restored game shows, from its fields alone.
status_message : Model -> Str
status_message = |model| {
    if model.game_status == 1 {
        prompt_message(model.game_variant, model.game_level, total_score(model), model.game_lives, model.game_tries)
    } else if model.game_status == 2 {
        win_message(model.game_score, total_score(model))
    } else if model.game_status == 3 {
        lost_message(model.game_variant, model.game_level, model.game_score, total_score(model))
    } else {
        quit_message(model.game_level, total_score(model))
    }
}

start_game : Model -> Model
start_game = |model| {
    if model.game_status == 1 {
        Commands.fail(model, "A game is already running at round ${model.game_level.to_str()}/6: guess, hint, undo or quit first.")
    } else {
        variant = if model.game_level > 0 { (model.game_variant + 1) % 3 } else { model.game_variant }
        bank = if model.game_status == 2 { model.game_bank + model.game_score } else { model.game_bank }
        cycle = if model.game_status == 2 { model.game_cycle + 1 } else { model.game_cycle }
        lives = lives_for_cycle(cycle)
        {
            ..model,
            game_variant: variant,
            game_level: 1,
            game_score: 0,
            game_bank: bank,
            game_cycle: cycle,
            game_lives: lives,
            game_tries: 3,
            game_hints: 0,
            game_streak: 0,
            game_status: 1,
            prev_level: 0,
            prev_score: 0,
            prev_lives: 3,
            prev_tries: 3,
            prev_hints: 0,
            prev_streak: 0,
            prev_status: 0,
            has_prev: Bool.False,
            ok: Bool.True,
            message: prompt_message(variant, 1, bank, lives, 3),
        }
    }
}

## Remember the game state before a guess or hint, for undo.
save_prev : Model -> Model
save_prev = |model| {
    ..model,
    prev_level: model.game_level,
    prev_score: model.game_score,
    prev_lives: model.game_lives,
    prev_tries: model.game_tries,
    prev_hints: model.game_hints,
    prev_streak: model.game_streak,
    prev_status: model.game_status,
    has_prev: Bool.True,
}

## 100 a round, plus a streak bonus from the third straight correct
## guess on, less 25 for each try spent and 15 for each hint taken.
## A clean run scores 100, 200, 310, 420, 530 and 640.
award_for : Model -> U64
award_for = |model| award_values(model.game_level, model.game_streak, model.game_tries, model.game_hints)

award_values : U64, U64, U64, U64 -> U64
award_values = |level, streak, tries, hints| {
    streak_bonus = if streak >= 2 { 10 * (streak - 1) } else { 0 }
    try_penalty = if tries >= 3 { 0 } else { 25 * (3 - tries) }
    base = 100 * level + streak_bonus
    penalty = try_penalty + 15 * hints
    if base > penalty { base - penalty } else { 0 }
}

## The most a clean run can have scored before a round: 0, 100, 300,
## 610, 1030, 1560. Snapshot restore uses it to refuse invented scores.
max_score_before : U64 -> U64
max_score_before = |level| {
    if level <= 1 { 0 } else if level == 2 { 100 } else if level == 3 { 300 } else if level == 4 { 610 } else if level == 5 { 1030 } else { 1560 }
}

make_guess : Model, Str -> Model
make_guess = |model, raw_guess| {
    guess = lower_ascii(trim_spaces(raw_guess))
    if model.game_status != 1 {
        Commands.fail(model, "No game is running. Type play to start the decode challenge.")
    } else if guess == "" {
        Commands.fail(model, "Type guess <word>, or just the word you think it decodes to.")
    } else if Str.contains(guess, " ") or List.contains(Str.to_utf8(guess), 9) {
        Commands.fail(model, "Guess one word only: the decoded word has no spaces. No try was spent.")
    } else {
        info = current_round(model)
        saved = save_prev(model)
        answer_len = List.len(Str.to_utf8(info.answer))
        if guess == info.answer {
            new_score = model.game_score + award_for(model)
            if model.game_level >= 6 {
                { ..saved, game_score: new_score, game_streak: model.game_streak + 1, game_status: 2, ok: Bool.True, message: win_message(new_score, model.game_bank + new_score) }
            } else {
                { ..saved, game_level: model.game_level + 1, game_score: new_score, game_tries: 3, game_hints: 0, game_streak: model.game_streak + 1, game_status: 1, ok: Bool.True, message: prompt_message(model.game_variant, model.game_level + 1, model.game_bank + new_score, model.game_lives, 3) }
            }
        } else {
            tries_left = if model.game_tries > 0 { model.game_tries - 1 } else { 0 }
            if tries_left > 0 {
                danger = if tries_left == 1 {
                    " DANGER: last try this round."
                } else if model.game_lives == 1 {
                    " DANGER: last life."
                } else {
                    ""
                }
                { ..saved, game_tries: tries_left, game_streak: 0, ok: Bool.False, message: "Wrong. The word has ${answer_len.to_str()} letters. Tries left ${tries_left.to_str()}.${danger}" }
            } else {
                lives_left = if model.game_lives > 0 { model.game_lives - 1 } else { 0 }
                if lives_left == 0 {
                    deducted = score_after_hints(model)
                    { ..saved, game_score: deducted, game_bank: bank_after_hints(model), game_lives: 0, game_tries: 0, game_streak: 0, game_status: 3, ok: Bool.False, message: lost_message(model.game_variant, model.game_level, deducted, bank_after_hints(model) + deducted) }
                } else {
                    danger = if lives_left == 1 { " DANGER: last life." } else { "" }
                    { ..saved, game_lives: lives_left, game_tries: 3, game_streak: 0, ok: Bool.False, message: "Wrong - out of tries, so a life is lost. Lives left ${lives_left.to_str()}; tries reset to 3. The word has ${answer_len.to_str()} letters.${danger}" }
                }
            }
        }
    }
}

## The game's hint command; `hint` above is the codec pointer.
game_hint : Model -> Model
game_hint = |model| {
    if model.game_status != 1 {
        Commands.fail(model, "No game is running. Type play to start the decode challenge.")
    } else if model.game_hints >= 2 {
        Commands.fail(model, "No hints left this round: both hints are already showing. Guess, or undo.")
    } else {
        info = current_round(model)
        saved = save_prev(model)
        taken = model.game_hints + 1
        { ..saved, game_hints: taken, ok: Bool.True, message: "${hint_text(info, taken)} (-15 points from this round's award, or from the score if you quit or lose; hint ${taken.to_str()}/2.)" }
    }
}

## Undo takes back a correct guess only: the round advance, or the win.
## A wrong guess, a hint and a loss cannot be undone, so tries, hint
## points and lives already spent are never refunded and a lost game
## cannot be revived for another attempt at the same try.
undo_game : Model -> Model
undo_game = |model| {
    correct_step = model.prev_status == 1 and ((model.game_status == 1 and model.game_level == model.prev_level + 1) or (model.game_status == 2 and model.prev_level == 6 and model.game_level == 6))
    if !model.has_prev {
        Commands.fail(model, "Nothing to undo.")
    } else if !correct_step {
        Commands.fail(model, "Undo only takes back a correct guess: tries, hints and lives already spent cannot be refunded.")
    } else {
        restored = {
            ..model,
            game_level: model.prev_level,
            game_score: model.prev_score,
            game_lives: model.prev_lives,
            game_tries: model.prev_tries,
            game_hints: model.prev_hints,
            game_streak: model.prev_streak,
            game_status: model.prev_status,
            has_prev: Bool.False,
            ok: Bool.True,
            message: "",
        }
        { ..restored, message: status_message(restored) }
    }
}

quit_game : Model -> Model
quit_game = |model| {
    if model.game_status != 1 {
        Commands.fail(model, "No game is running. Type play to start the decode challenge.")
    } else {
        deducted = score_after_hints(model)
        { ..model, game_score: deducted, game_bank: bank_after_hints(model), game_status: 0, has_prev: Bool.False, ok: Bool.True, message: quit_message(model.game_level, bank_after_hints(model) + deducted) }
    }
}

score_game : Model -> Model
score_game = |model| {
    if model.game_status == 0 and model.game_level == 0 {
        { ..model, ok: Bool.True, message: "No game yet. Type play to start the decode challenge." }
    } else {
        danger = if model.game_status == 1 { danger_text(model.game_lives, model.game_tries) } else { "" }
        grade = if model.game_status == 2 or model.game_status == 3 { " Grade ${grade_for(model.game_score)}." } else { "" }
        { ..model, ok: Bool.True, message: "Score ${total_score(model).to_str()}; round ${model.game_level.to_str()}/6; bank ${model.game_bank.to_str()}; cycle ${(model.game_cycle + 1).to_str()}; lives ${model.game_lives.to_str()}; tries ${model.game_tries.to_str()}; streak ${model.game_streak.to_str()}; hints ${model.game_hints.to_str()}/2; status ${status_word(model.game_status)}.${grade}${danger}" }
    }
}

status_word : U64 -> Str
status_word = |status| {
    if status == 1 {
        "playing"
    } else if status == 2 {
        "won"
    } else if status == 3 {
        "lost"
    } else {
        "not playing"
    }
}

trim_spaces : Str -> Str
trim_spaces = |text| Str.from_utf8_lossy(drop_trailing_blanks(drop_leading_blanks(Str.to_utf8(text))))

drop_leading_blanks : List(U8) -> List(U8)
drop_leading_blanks = |bytes| match List.first(bytes) {
    Ok(32) => drop_leading_blanks(List.drop_first(bytes, 1))
    Ok(9) => drop_leading_blanks(List.drop_first(bytes, 1))
    _ => bytes
}

drop_trailing_blanks : List(U8) -> List(U8)
drop_trailing_blanks = |bytes| match List.last(bytes) {
    Ok(32) => drop_trailing_blanks(List.drop_last(bytes, 1))
    Ok(9) => drop_trailing_blanks(List.drop_last(bytes, 1))
    _ => bytes
}

lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## The raw line without its LF or CRLF terminator.
line_of : Str -> Str
line_of = |raw| {
    bytes = Str.to_utf8(raw)
    no_lf = if List.last(bytes) == Ok(10) { List.drop_last(bytes, 1) } else { bytes }
    Str.from_utf8_lossy(if List.last(no_lf) == Ok(13) { List.drop_last(no_lf, 1) } else { no_lf })
}

## The text after `count` space-separated words and the one space that
## follows the last of them; later spaces belong to the text.
after_words : Str, U64 -> Str
after_words = |line, count| Str.from_utf8_lossy(skip_words(Str.to_utf8(line), count))

skip_words : List(U8), U64 -> List(U8)
skip_words = |bytes, count| {
    if count == 0 {
        bytes
    } else {
        rest = drop_word(drop_spaces(bytes))
        if count == 1 {
            match List.first(rest) {
                Ok(32) => List.drop_first(rest, 1)
                _ => rest
            }
        } else {
            skip_words(rest, count - 1)
        }
    }
}

drop_spaces : List(U8) -> List(U8)
drop_spaces = |bytes| match List.first(bytes) {
    Ok(32) => drop_spaces(List.drop_first(bytes, 1))
    _ => bytes
}

drop_word : List(U8) -> List(U8)
drop_word = |bytes| match List.first(bytes) {
    Ok(32) => bytes
    Ok(_) => drop_word(List.drop_first(bytes, 1))
    Err(_) => bytes
}

game_is_default : Model -> Bool
game_is_default = |model| {
    model.game_variant == 0 and model.game_level == 0 and model.game_score == 0 and model.game_lives == 3
    and model.game_tries == 3 and model.game_hints == 0 and model.game_streak == 0
    and model.game_status == 0 and model.prev_level == 0 and model.prev_score == 0
    and model.prev_lives == 3 and model.prev_tries == 3 and model.prev_hints == 0
    and model.prev_streak == 0 and model.prev_status == 0 and !model.has_prev
    and model.game_bank == 0 and model.game_cycle == 0
}

## The old format is the inspector command alone, when no game state
## differs from the start, and that is still the whole snapshot then.
## A game appends its fields after " |game " (the variant as a 16th
## field, only when it is not 0, so variant-0 cores are byte-identical
## to the previous format; bank and cycle append as 17th and 18th
## fields, with the variant spelled out, only once a cycle has been
## banked, so every older core is byte-identical too), then
## " |msg <ok> <message>" so the panel
## message and its ok flag survive the round trip too: a hint, a wrong
## guess or a paused-tool refusal restores exactly, not as a fresh
## prompt. Snapshots without the |msg part still restore, with the
## message their fields imply.
snapshot_core : Model -> Str
snapshot_core = |model| {
    if game_is_default(model) {
        model.command
    } else {
        has_prev = if model.has_prev { "1" } else { "0" }
        variant_suffix = if model.game_bank == 0 and model.game_cycle == 0 {
            if model.game_variant == 0 { "" } else { " ${model.game_variant.to_str()}" }
        } else {
            " ${model.game_variant.to_str()} ${model.game_bank.to_str()} ${model.game_cycle.to_str()}"
        }
        "${model.command} |game ${model.game_level.to_str()} ${model.game_score.to_str()} ${model.game_lives.to_str()} ${model.game_tries.to_str()} ${model.game_hints.to_str()} ${model.game_streak.to_str()} ${model.game_status.to_str()} ${model.prev_level.to_str()} ${model.prev_score.to_str()} ${model.prev_lives.to_str()} ${model.prev_tries.to_str()} ${model.prev_hints.to_str()} ${model.prev_streak.to_str()} ${model.prev_status.to_str()} ${has_prev}${variant_suffix}"
    }
}

snapshot : Model -> Str
snapshot = |model| {
    if game_is_default(model) {
        model.command
    } else {
        ok_flag = if model.ok { "1" } else { "0" }
        "${snapshot_core(model)} |msg ${ok_flag} ${model.message}"
    }
}

## The message and ok flag a game state implies on its own, for
## restoring snapshots written before the |msg part existed.
restore_message : Model -> Str
restore_message = |model| {
    info = current_round(model)
    answer_len = List.len(Str.to_utf8(info.answer))
    if model.game_status == 1 and model.has_prev and model.game_level == model.prev_level and model.game_hints == model.prev_hints + 1 {
        "${hint_text(info, model.game_hints)} (-15 points from this round's award, or from the score if you quit or lose; hint ${model.game_hints.to_str()}/2.)"
    } else if model.game_status == 1 and model.has_prev and model.game_level == model.prev_level and model.game_lives < model.prev_lives {
        "Wrong - out of tries, so a life is lost. Lives left ${model.game_lives.to_str()}; tries reset to 3. The word has ${answer_len.to_str()} letters.${danger_text(model.game_lives, model.game_tries)}"
    } else if model.game_status == 1 and model.has_prev and model.game_level == model.prev_level and model.game_tries < model.prev_tries {
        "Wrong. The word has ${answer_len.to_str()} letters. Tries left ${model.game_tries.to_str()}.${danger_text(model.game_lives, model.game_tries)}"
    } else {
        status_message(model)
    }
}

restore_ok : Model -> Bool
restore_ok = |model| {
    wrong_step = model.game_status == 1 and model.has_prev and model.game_level == model.prev_level and (model.game_tries < model.prev_tries or model.game_lives < model.prev_lives)
    !(model.game_status == 3 or wrong_step)
}

restore : Str -> Model
restore = |text| match restore_game(text) {
    Ok(model) => model
    Err(_) => legacy_restore(text)
}

legacy_restore : Str -> Model
legacy_restore = |text| {
    restored = update(init(0), 1, text)
    if text != "" and restored.ok and snapshot(restored) == text { restored } else { init(0) }
}

## A game snapshot: replay the inspector command before the last
## " |game ", then set the game fields. The fields must describe a
## state real play can reach: scores no higher than a clean run earns,
## a streak the round allows, a prev_* state that was itself mid-game,
## and, when has_prev is set, exactly one legal step (hint, wrong
## guess, life lost, loss, advance or win, with the award that step
## pays) between prev_* and the current fields. That refuses invented
## scores and undo states no guess produced. Anything that does not
## round-trip is refused, so the caller can fall back to the legacy
## reading of the same text.
restore_game : Str -> Try(Model, [Bad])
restore_game = |text| {
    msg_parts = Str.split_on(text, " |msg ")
    has_msg = List.len(msg_parts) >= 2
    core_text = if has_msg { Str.join_with(List.drop_last(msg_parts, 1), " |msg ") } else { text }
    msg_fields = Str.split_on(List.last(msg_parts) ?? "", " ")
    msg_flag = List.first(msg_fields) ?? ""
    msg_text = Str.join_with(List.drop_first(msg_fields, 1), " ")
    msg_ok = !has_msg or ((msg_flag == "0" or msg_flag == "1") and List.len(msg_fields) >= 2 and msg_text != "")
    parts = Str.split_on(core_text, " |game ")
    if List.len(parts) < 2 {
        Err(Bad)
    } else {
        command = Str.join_with(List.drop_last(parts, 1), " |game ")
        fields = Str.split_on(List.last(parts) ?? "", " ")
        numbers_ok = (List.len(fields) == 15 or List.len(fields) == 16 or List.len(fields) == 18) and List.all(fields, |field| match parse_u64(field) {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        })
        level = num_at(fields, 0)
        score = num_at(fields, 1)
        lives = num_at(fields, 2)
        tries = num_at(fields, 3)
        hints = num_at(fields, 4)
        streak = num_at(fields, 5)
        status = num_at(fields, 6)
        prev_level = num_at(fields, 7)
        prev_score = num_at(fields, 8)
        prev_lives = num_at(fields, 9)
        prev_tries = num_at(fields, 10)
        prev_hints = num_at(fields, 11)
        prev_streak = num_at(fields, 12)
        prev_status = num_at(fields, 13)
        has_prev_num = num_at(fields, 14)
        variant = if List.len(fields) >= 16 { num_at(fields, 15) } else { 0 }
        bank = if List.len(fields) == 18 { num_at(fields, 16) } else { 0 }
        cycle = if List.len(fields) == 18 { num_at(fields, 17) } else { 0 }
        has_prev = has_prev_num == 1
        current_ok = level <= 6 and lives <= lives_for_cycle(cycle) and tries <= 3 and hints <= 2 and streak <= 6 and status <= 3 and has_prev_num <= 1 and variant <= 2 and bank <= 2200 * cycle
        score_ok = if status == 2 {
            score <= 2200
        } else if level == 0 {
            score == 0
        } else {
            score <= max_score_before(level)
        }
        streak_ok = if status == 2 {
            streak >= 1
        } else if status == 3 or level == 0 {
            streak == 0
        } else {
            streak < level
        }
        shape_ok = if status == 1 {
            level >= 1 and lives >= 1 and tries >= 1
        } else if status == 2 {
            level == 6 and lives >= 1 and tries >= 1 and has_prev
        } else if status == 3 {
            level >= 1 and lives == 0 and tries == 0 and has_prev
        } else if level == 0 {
            lives == 3 and tries == 3 and hints == 0 and !has_prev
        } else {
            lives >= 1 and tries >= 1 and !has_prev
        }
        prev_default = prev_level == 0 and prev_score == 0 and prev_lives == 3 and prev_tries == 3 and prev_hints == 0 and prev_streak == 0 and prev_status == 0
        prev_playing = prev_level >= 1 and prev_level <= 6 and prev_lives >= 1 and prev_lives <= lives_for_cycle(cycle) and prev_tries >= 1 and prev_tries <= 3 and prev_hints <= 2 and prev_streak < prev_level and prev_score <= max_score_before(prev_level) and prev_status == 1
        prev_ok = (prev_default or prev_playing) and (!has_prev or prev_playing)
        same_level = level == prev_level
        award = award_values(prev_level, prev_streak, prev_tries, prev_hints)
        hint_step = same_level and status == 1 and hints == prev_hints + 1 and tries == prev_tries and lives == prev_lives and streak == prev_streak and score == prev_score
        wrong_try_step = same_level and status == 1 and prev_tries > 1 and tries + 1 == prev_tries and lives == prev_lives and hints == prev_hints and streak == 0 and score == prev_score
        wrong_life_step = same_level and status == 1 and prev_tries == 1 and prev_lives > 1 and tries == 3 and lives + 1 == prev_lives and hints == prev_hints and streak == 0 and score == prev_score
        lose_step = same_level and status == 3 and prev_tries == 1 and prev_lives == 1 and lives == 0 and tries == 0 and hints == prev_hints and streak == 0 and score == sub_floor(prev_score, 15 * hints)
        advance_step = status == 1 and level == prev_level + 1 and tries == 3 and hints == 0 and lives == prev_lives and streak == prev_streak + 1 and score == prev_score + award
        win_step = same_level and status == 2 and level == 6 and tries == prev_tries and hints == prev_hints and lives == prev_lives and streak == prev_streak + 1 and score == prev_score + award
        transition_ok = !has_prev or hint_step or wrong_try_step or wrong_life_step or lose_step or advance_step or win_step
        base = if command == "" { init(0) } else { update(init(0), 1, command) }
        base_ok = command == "" or (base.ok and base.command == command)
        candidate = {
            ..base,
            game_variant: variant,
            game_level: level,
            game_score: score,
            game_lives: lives,
            game_tries: tries,
            game_hints: hints,
            game_streak: streak,
            game_status: status,
            game_bank: bank,
            game_cycle: cycle,
            prev_level,
            prev_score,
            prev_lives,
            prev_tries,
            prev_hints,
            prev_streak,
            prev_status,
            has_prev,
            ok: Bool.True,
            message: "",
        }
        restored = if has_msg {
            { ..candidate, ok: msg_flag == "1", message: msg_text }
        } else {
            { ..candidate, ok: restore_ok(candidate), message: restore_message(candidate) }
        }
        round_trip = if has_msg { snapshot(restored) == text } else { snapshot_core(restored) == text }
        if numbers_ok and msg_ok and current_ok and score_ok and streak_ok and shape_ok and prev_ok and transition_ok and base_ok and round_trip {
            Ok(restored)
        } else {
            Err(Bad)
        }
    }
}

num_at : List(Str), U64 -> U64
num_at = |fields, index| match List.get(fields, index) {
    Ok(field) => parse_u64(field) ?? 0
    Err(_) => 0
}

parse_u64 : Str -> Try(U64, [Bad])
parse_u64 = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) {
        Err(Bad)
    } else {
        List.fold(bytes, Ok(0), |acc, b| match acc {
            Err(problem) => Err(problem)
            Ok(value) => if b >= 48 and b <= 57 and value <= 99999999 {
                Ok(value * 10 + (b - 48).to_u64())
            } else {
                Err(Bad)
            }
        })
    }
}

hello_lines : List(Str)
hello_lines = ["5 bytes", "Text hello", "Hex 68656c6c6f", "Base32 NBSWY3DP", "Base58 Cn8eVZg", "Base64 aGVsbG8=", "Base64url aGVsbG8"]

# The issue's worked example: "hello" in base64 and base32 (RFC 4648), and
# in base58 (Bitcoin alphabet, checked with an independent Python encoder).
expect lines(update(init(0), 1, "encode hello")) == hello_lines
expect lines(update(init(0), 1, "example")) == hello_lines

# Every encoding decodes back to the same bytes.
expect List.all(["hex 68656C6C6F", "hex 68 65 6c 6c 6f", "base32 NBSWY3DP", "base32 nbswy3dp", "base58 Cn8eVZg", "base64 aGVsbG8=", "base64 aGVsbG8", "base64url aGVsbG8"], |command| lines(update(init(0), 1, command)) == hello_lines)

# The fixture's base58 value StV1DL6CwTryKyV is "hello world", with its space.
expect lines(update(init(0), 1, "base58 StV1DL6CwTryKyV")) == ["11 bytes", "Text hello world", "Hex 68656c6c6f20776f726c64", "Base32 NBSWY3DPEB3W64TMMQ======", "Base58 StV1DL6CwTryKyV", "Base64 aGVsbG8gd29ybGQ=", "Base64url aGVsbG8gd29ybGQ"]

# Text keeps its inner spaces exactly.
expect lines(update(init(0), 1, "encode a  b")) == ["4 bytes", "Text a  b", "Hex 61202062", "Base32 MEQCAYQ=", "Base58 3UzbDB", "Base64 YSAgYg==", "Base64url YSAgYg"]

expect lines(update(init(0), 1, "encode")) == ["Empty input, 0 bytes"]
expect lines(update(init(0), 1, "hex 00ff")) == ["2 bytes", "Text (not printable UTF-8)", "Hex 00ff", "Base32 AD7Q====", "Base58 15Q", "Base64 AP8=", "Base64url AP8"]

# Invalid input names the first bad character by position and keeps the
# previous result.
expect {
    shown_before = update(init(0), 1, "encode hello")
    after = update(shown_before, 1, "base64 aGV-bG8=")
    !after.ok and lines(after) == hello_lines and after.command == "encode hello"
    and after.message == "Base64 cannot contain '-' at position 4. It looks like base64url: try base64url."
}
expect update(init(0), 1, "base58 Cn0eVZg").message == "Base58 cannot contain '0' at position 3. Base58 leaves out 0, O, I and l so that no two characters look alike."
expect update(init(0), 1, "hex 6g").message == "Hex cannot contain 'g' at position 2. Hex uses only 0 to 9 and a to f."
expect update(init(0), 1, "hex abc").message == "3 Hex characters do not make whole bytes: one is missing or extra."
expect update(init(0), 1, "base64 Zg=").message == "The = padding does not fit: Base64 pads to a multiple of 4 characters."
expect update(init(0), 1, "base64 Zh==").message == "The last character holds bits that should be zero, so this is not the Base64 encoding of any bytes."
expect update(init(0), 1, "base32 MZXW1===").message == "Base32 cannot contain '1' at position 5."
expect update(init(0), 1, "base32 aé").message == "Base32 cannot contain a non-ASCII character at position 2."
expect update(init(0), 1, "base64 aGVs bG8=").message == "Give the Base64 text as one word, without spaces."
expect update(init(0), 1, "base64").message == "Enter base64 and the encoded text, like base64 aGVsbG8=."
expect !update(init(0), 1, "rot13 hello").ok

# Detect lists every encoding with its verdict.
expect {
    found = update(init(0), 1, "detect aGVsbG8=")
    found.message == "Base64 and Base64url accept this text."
    and lines(found) == [
        "Hex: no. Hex cannot contain 'G' at position 2. Hex uses only 0 to 9 and a to f.",
        "Base32: no. Base32 cannot contain '8' at position 7.",
        "Base58: no. Base58 cannot contain = padding at position 8.",
        "Base64: 5 bytes, text hello",
        "Base64url: 5 bytes, text hello",
    ]
}

# Snapshots restore the same state and view.
expect update(init(0), 1, "detect deadbeef").message == "Hex, Base32, Base58, Base64 and Base64url accept this text."
expect update(init(0), 1, "detect 0Ol!").message == "No encoding accepts this text."
expect List.all(["encode hello  world ", "base58 StV1DL6CwTryKyV", "detect deadbeef"], |command| {
    shown_before = update(init(0), 1, command)
    restore(snapshot(shown_before)) == shown_before
})
expect restore("") == init(0)
expect restore("hex zz") == init(0)

# The decode challenge: play shows round 1, and the button row is
# always the last panel line.
expect {
    started = update(init(0), 1, "play")
    started.game_status == 1 and started.game_level == 1 and started.game_lives == 3
    and Str.contains(view(started), "Decode this Hex: 636174")
    and Str.contains(view(started), "Round 1/6")
    and Str.contains(view(init(0)), button_row)
    and Str.contains(view(started), button_row)
}
expect {
    started = update(init(0), 1, "play")
    advanced = update(started, 1, "guess cat")
    advanced.game_level == 2 and advanced.game_score == 100 and advanced.game_status == 1
    and Str.contains(view(advanced), "Decode this Base64: ZG9n")
}
# Guesses are case-insensitive, and a bare word counts as a guess.
expect update(update(init(0), 1, "play"), 1, "guess CAT").game_level == 2
expect update(update(init(0), 1, "play"), 1, "cat").game_score == 100
# A clean run clears all 6 rounds for 100+200+310+420+530+640, and
# next after the win starts a fresh campaign on the next word set, so
# the answers just used do not repeat.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "guess cat")
    m3 = update(m2, 1, "guess dog")
    m4 = update(m3, 1, "guess foo")
    m5 = update(m4, 1, "guess hello")
    m6 = update(m5, 1, "guess arcade")
    m7 = update(m6, 1, "guess quarter")
    m8 = update(m7, 1, "next")
    m7.game_status == 2 and m7.game_score == 2200 and Str.contains(m7.message, "YOU WIN")
    and Str.contains(view(m7), "YOU WIN! Final score 2200. Grade A.")
    and m8.game_status == 1 and m8.game_level == 1 and m8.game_score == 0
    and m8.game_bank == 2200 and m8.game_cycle == 1 and m8.game_lives == 2
    and Str.contains(view(m8), "Decode this Hex: 706967")
}
# A wrong guess spends a try and breaks the streak.
expect {
    started = update(init(0), 1, "play")
    wrong = update(started, 1, "guess dog")
    !wrong.ok and wrong.game_tries == 2 and wrong.game_lives == 3 and wrong.game_level == 1
    and Str.contains(wrong.message, "3 letters")
}
# A hint costs 15 from the round's award, and only two are given.
expect {
    started = update(init(0), 1, "play")
    hinted = update(started, 1, "hint")
    hinted_twice = update(hinted, 1, "hint")
    third = update(hinted_twice, 1, "hint")
    solved = update(hinted, 1, "guess cat")
    hinted.game_hints == 1 and Str.contains(hinted.message, "Hint 1:")
    and Str.contains(view(hinted_twice), "Hint 1:")
    and Str.contains(view(hinted_twice), "starts with 'c'")
    and Str.contains(hinted_twice.message, "starts with 'c'")
    and !third.ok and third.game_hints == 2
    and solved.game_score == 85 and solved.game_level == 2 and solved.game_hints == 0
}
# Undo takes back a correct guess only. A wrong guess or a hint
# cannot be undone, so the try and the hint points stay spent.
expect {
    started = update(init(0), 1, "play")
    wrong = update(started, 1, "guess dog")
    undone_wrong = update(wrong, 1, "undo")
    hinted = update(started, 1, "hint")
    undone_hint = update(hinted, 1, "undo")
    solved = update(started, 1, "guess cat")
    unsolved = update(solved, 1, "undo")
    !undone_wrong.ok and undone_wrong.game_tries == 2 and undone_wrong.game_level == 1
    and !undone_hint.ok and undone_hint.game_hints == 1
    and unsolved.game_level == 1 and unsolved.game_score == 0 and unsolved.game_status == 1 and !unsolved.has_prev
}
# The inspector will not decode for the player mid-game.
expect {
    started = update(init(0), 1, "play")
    refused = update(started, 1, "hex 636174")
    refused_encode = update(started, 1, "encode cat")
    !refused.ok and refused.game_level == 1 and refused.game_status == 1
    and Str.contains(refused.message, "paused")
    and !refused_encode.ok and refused_encode.game_status == 1
}
# Quit hands the inspector back.
expect {
    started = update(init(0), 1, "play")
    quit = update(started, 1, "quit")
    decoded = update(quit, 1, "hex 636174")
    quit.game_status == 0 and decoded.ok and decoded.command == "hex 636174"
    and List.contains(lines(decoded), "Text cat")
}
# Play refuses while a game is running; score reports the state.
expect {
    started = update(init(0), 1, "play")
    again = update(started, 1, "play")
    scored = update(started, 1, "score")
    !again.ok and again.game_level == 1 and again.game_status == 1
    and Str.contains(scored.message, "Score 0; round 1/6")
}
# Nine wrong guesses spend three lives of three tries and lose. The
# loss cannot be undone back to life, and next starts the next word set.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "guess zz")
    m3 = update(m2, 1, "guess zz")
    m4 = update(m3, 1, "guess zz")
    m5 = update(m4, 1, "guess zz")
    m6 = update(m5, 1, "guess zz")
    m7 = update(m6, 1, "guess zz")
    m8 = update(m7, 1, "guess zz")
    m9 = update(m8, 1, "guess zz")
    m10 = update(m9, 1, "guess zz")
    revived = update(m10, 1, "undo")
    restarted = update(m10, 1, "next")
    m4.game_lives == 2 and m4.game_tries == 3
    and m10.game_status == 3 and m10.game_lives == 0 and m10.game_tries == 0
    and Str.contains(m10.message, "The word was cat.")
    and !revived.ok and revived.game_status == 3 and revived.game_lives == 0
    and restarted.game_status == 1 and restarted.game_level == 1 and restarted.game_score == 0
    and Str.contains(view(restarted), "Decode this Hex: 706967")
    and Str.contains(view(m9), "DANGER: last try")
}
# Game snapshots restore the same model, with or without a previous
# inspector result, and legacy snapshots still restore as before.
expect {
    started = update(init(0), 1, "play")
    shown_before = update(init(0), 1, "encode hello")
    started_after = update(shown_before, 1, "play")
    restore(snapshot(started)) == started
    and restore(snapshot(started_after)) == started_after
    and lines(started_after) == hello_lines
}
expect restore("encode hello") == update(init(0), 1, "encode hello")

# The seed picks the word set: seed 1 opens with pig, seed 2 with fox,
# and seed 3 wraps to the first set. Each set plays to a win.
expect {
    seeded = update(init(1), 1, "play")
    seeded2 = update(init(2), 1, "play")
    seeded3 = update(init(3), 1, "play")
    w1 = update(seeded, 1, "guess pig")
    w2 = update(w1, 1, "guess hen")
    w3 = update(w2, 1, "guess bar")
    w4 = update(w3, 1, "guess world")
    w5 = update(w4, 1, "guess planet")
    w6 = update(w5, 1, "guess journey")
    Str.contains(view(seeded), "Decode this Hex: 706967")
    and Str.contains(view(seeded2), "Decode this Hex: 666f78")
    and Str.contains(view(seeded3), "Decode this Hex: 636174")
    and w6.game_status == 2 and w6.game_score == 2200
    and restore(snapshot(init(1))) == init(1)
    and restore(snapshot(seeded)) == seeded
}
# Button labels and uppercase verbs work, in the game and the tool,
# and a bracketed or capitalised Reset cannot wipe a running game.
expect {
    started = update(init(0), 1, "[Play]")
    guessed = update(started, 1, "Guess CAT")
    hinted = update(guessed, 1, "[Hint]")
    reset_refused = update(hinted, 1, "[Reset]")
    upper_reset_refused = update(hinted, 1, "RESET")
    upper_started = update(init(0), 1, "PLAY")
    tool = update(init(0), 1, "ENCODE hello")
    cleared = update(update(init(0), 1, "encode hello"), 1, "Reset")
    started.game_status == 1 and guessed.game_level == 2 and hinted.game_hints == 1
    and !reset_refused.ok and reset_refused.game_status == 1 and reset_refused.game_hints == 1
    and !upper_reset_refused.ok and upper_reset_refused.game_status == 1
    and upper_started.game_status == 1
    and lines(tool) == hello_lines
    and cleared.game_status == 0 and lines(cleared) == hello_lines and Str.contains(cleared.message, "inspector result kept")
}
# Skip and reveal give nothing away and spend no try; restart and
# status are aliases; give up quits without revealing the word.
expect {
    started = update(init(0), 1, "play")
    skipped = update(started, 1, "skip")
    revealed = update(started, 1, "reveal")
    restarted = update(started, 1, "restart")
    status = update(started, 1, "status")
    given_up = update(started, 1, "give up")
    !skipped.ok and skipped.game_tries == 3 and skipped.game_status == 1
    and !revealed.ok and revealed.game_tries == 3
    and !restarted.ok and restarted.game_tries == 3 and restarted.game_status == 1
    and Str.contains(status.message, "Score 0; round 1/6")
    and given_up.game_status == 0 and !Str.contains(given_up.message, "cat")
}
# Invalid forms are refused with feedback and no state change: a
# multiword guess and trailing junk after a no-argument command.
expect {
    started = update(init(0), 1, "play")
    multiword = update(started, 1, "guess cat dog")
    bare_multiword = update(started, 1, "cat dog")
    hint_junk = update(started, 1, "hint please")
    play_junk = update(init(0), 1, "play now")
    play_again = update(init(0), 1, "play again")
    !multiword.ok and multiword.game_tries == 3
    and !bare_multiword.ok and bare_multiword.game_tries == 3
    and !hint_junk.ok and hint_junk.game_hints == 0
    and !play_junk.ok and play_junk.game_status == 0
    and play_again.game_status == 1
}
# Snapshots restore the exact model after a wrong guess, a hint, a
# score report, help and a paused tool command, message and ok flag
# included. A snapshot in the previous format (no |msg part) still
# restores, with the message its fields imply.
expect {
    started = update(init(0), 1, "play")
    wrong = update(started, 1, "guess dog")
    hinted = update(started, 1, "hint")
    scored = update(started, 1, "score")
    helped = update(started, 1, "help")
    paused = update(started, 1, "hex 636174")
    legacy = restore(" |game 1 0 3 2 0 0 1 1 0 3 3 0 0 1 1")
    restore(snapshot(wrong)) == wrong
    and restore(snapshot(hinted)) == hinted
    and restore(snapshot(scored)) == scored
    and restore(snapshot(helped)) == helped
    and restore(snapshot(paused)) == paused
    and legacy.game_status == 1 and legacy.game_tries == 2 and !legacy.ok
    and Str.contains(legacy.message, "Wrong.")
}
# Tampered snapshots are refused: invented scores, an undo state no
# guess produced, and a round no game can be in. A hand-written state
# that is fully consistent with real play cannot be told apart from
# one, since a snapshot carries no signature; it is accepted as-is.
expect {
    inflated = restore(" |game 1 999999 3 3 0 0 1 0 0 3 3 0 0 0 0")
    inflated_prev = restore(" |game 6 1560 3 3 0 5 1 5 999999 3 3 0 4 1 1")
    impossible = restore(" |game 0 0 3 3 0 0 1 0 0 3 3 0 0 0 0")
    fake_win = restore(" |game 6 2200 3 3 0 6 2 6 1560 3 3 0 5 1 1")
    inflated == init(0) and inflated_prev == init(0) and impossible == init(0)
    and fake_win.game_status == 2 and fake_win.game_score == 2200
}

# The declared button row is verbatim, its labels are exact commands,
# and the GOAL line shows before, during and after a game. [guess] with
# no word and [next] mid-game explain themselves and spend no try.
expect {
    started = update(init(0), 1, "[play]")
    guess_button = update(started, 1, "[guess]")
    next_button = update(started, 1, "[next]")
    Str.contains(view(init(0)), "Buttons: [play] [guess] [hint] [undo] [next] [quit] [reset]")
    and Str.contains(view(init(0)), "GOAL: clear all 6 decode rounds")
    and Str.contains(view(started), "GOAL: clear all 6 rounds")
    and !guess_button.ok and guess_button.game_tries == 3
    and !next_button.ok and next_button.game_status == 1 and next_button.game_tries == 3
}
# Grades judge the cycle score alone: a clean 2200 is an A, the
# minimum winning 1620 is a D, and a scoreless loss is an F.
expect grade_for(2200) == "A" and grade_for(2020) == "B" and grade_for(1620) == "D" and grade_for(0) == "F"
# Next after a win banks the score and starts a harder cycle (one
# fewer life, next word set); the banked total is the displayed score,
# and the banked state round-trips through its snapshot.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "guess cat")
    m3 = update(m2, 1, "guess dog")
    m4 = update(m3, 1, "guess foo")
    m5 = update(m4, 1, "guess hello")
    m6 = update(m5, 1, "guess arcade")
    m7 = update(m6, 1, "guess quarter")
    m8 = update(m7, 1, "next")
    m9 = update(m8, 1, "guess pig")
    hinted = update(m8, 1, "hint")
    quit_hinted = update(hinted, 1, "quit")
    m8.game_bank == 2200 and m8.game_cycle == 1 and m8.game_lives == 2 and m8.game_score == 0
    and Str.contains(view(m8), "Score 2200  Bank 2200  Cycle 2")
    and m9.game_score == 100 and Str.contains(m9.message, "score 2300")
    and quit_hinted.game_bank == 2185 and quit_hinted.game_score == 0
    and restore(snapshot(m8)) == m8 and restore(snapshot(m9)) == m9 and restore(snapshot(quit_hinted)) == quit_hinted
}
# A hint is never free: quitting or losing after taking one deducts
# its 15 points from the score already earned, and the loss is graded.
expect {
    started = update(init(0), 1, "play")
    advanced = update(started, 1, "guess cat")
    hinted = update(advanced, 1, "hint")
    quit = update(hinted, 1, "quit")
    l1 = update(hinted, 1, "guess zz")
    l2 = update(l1, 1, "guess zz")
    l3 = update(l2, 1, "guess zz")
    l4 = update(l3, 1, "guess zz")
    l5 = update(l4, 1, "guess zz")
    l6 = update(l5, 1, "guess zz")
    l7 = update(l6, 1, "guess zz")
    l8 = update(l7, 1, "guess zz")
    l9 = update(l8, 1, "guess zz")
    quit.game_score == 85 and Str.contains(quit.message, "score 85")
    and l9.game_status == 3 and l9.game_score == 85
    and Str.contains(l9.message, "Final score 85. Grade F.")
    and restore(snapshot(l9)) == l9
}
# The previous inspector result is hidden while a game runs, so it
# cannot show a round's word, and reappears when the game ends.
expect {
    shown_before = update(init(0), 1, "encode hello")
    started = update(shown_before, 1, "play")
    quit = update(started, 1, "quit")
    !Str.contains(view(started), "Text hello")
    and Str.contains(view(quit), "Text hello")
    and lines(started) == hello_lines
}
# Reset keeps the inspector setup but clears the game and the bank,
# so it cannot farm a banked score or replay the same word set.
expect {
    shown_before = update(init(0), 1, "encode hello")
    m1 = update(shown_before, 1, "play")
    m2 = update(m1, 1, "guess cat")
    m3 = update(m2, 1, "guess dog")
    m4 = update(m3, 1, "guess foo")
    m5 = update(m4, 1, "guess hello")
    m6 = update(m5, 1, "guess arcade")
    m7 = update(m6, 1, "guess quarter")
    cleared = update(m7, 1, "reset")
    cleared.game_status == 0 and cleared.game_bank == 0 and cleared.game_cycle == 0
    and cleared.game_variant == 1 and lines(cleared) == hello_lines
    and restore(snapshot(cleared)) == cleared
}
# A forged bank larger than the cycles won could have banked, or
# lives a harder cycle never starts with, are refused on restore.
expect {
    forged_bank = restore(" |game 1 0 2 3 0 0 1 0 0 3 3 0 0 0 0 0 9999 1")
    forged_lives = restore(" |game 1 0 3 3 0 0 1 0 0 3 3 0 0 0 0 0 2200 1")
    forged_bank == init(0) and forged_lives == init(0)
}
