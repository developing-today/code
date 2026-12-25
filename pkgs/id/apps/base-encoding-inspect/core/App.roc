import kit.Commands
import kit.Panel
import encoding.Base16
import encoding.Base32
import encoding.Base58
import encoding.Base64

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
## 2 won, 3 lost. The prev_* fields mirror the game state from before the
## last guess or hint, for one-step undo.
Model : {
    lines : List(Str),
    command : Str,
    message : Str,
    ok : Bool,
    game_level : U64,
    game_score : U64,
    game_lives : U64,
    game_tries : U64,
    game_hints : U64,
    game_streak : U64,
    game_status : U64,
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
help = "Decode challenge: type play to start 6 rounds of encoded words, then guess <word> (or just the word) to decode each one. hint gives up to 2 hints a round at 15 points each; undo takes back one guess or hint; score, quit and next also work. The inspector is paused while a game is running, so it cannot decode for you. Inspector: enter encode and some text, like encode hello, to see it as hex, base32, base58, base64 and base64url. Enter hex, base32, base58, base64 or base64url and encoded text to decode it, or detect and the text to see which encodings accept it."
button_row = "[Play] [Guess] [Hint] [Undo] [Next] [Quit] [Reset]"

limit : U64
limit = 1024

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: List.concat(game_lines(model), List.concat(model.lines, [button_row])), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

lines : Model -> List(Str)
lines = |model| model.lines

init : U64 -> Model
init = |_seed| {
    lines: [],
    command: "",
    message: help,
    ok: Bool.True,
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_hints: 0,
    game_streak: 0,
    game_status: 0,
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
update = |model, _pid, raw| match Commands.read(raw, limit) {
    TooLong => Commands.fail(model, "Use at most 1024 UTF-8 bytes. Enter help for an example.")
    Multiline => Commands.fail(model, "Enter one line at a time: the text cannot hold a line break.")
    Help => { ..model, ok: Bool.True, message: "Encode treats the text as UTF-8, exactly as typed after encode and one space. ${help}" }
    Reset => init(0)
    Example => apply(model, "encode hello", ["encode", "hello"])
    Submit(words) => apply(model, line_of(raw), words)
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
    verb = Commands.arg(words, 0)
    if model.game_status == 1 and is_tool_verb(verb) {
        Commands.fail(model, "Inspector paused during round ${model.game_level.to_str()}/6: guess, hint, undo or quit first. The tool will not decode for you.")
    } else {
        match verb {
            "play" => start_game(model)
            "start" => start_game(model)
            "begin" => start_game(model)
            "next" => start_game(model)
            "again" => start_game(model)
            "guess" => make_guess(model, after_words(line, 1))
            "hint" => game_hint(model)
            "clue" => game_hint(model)
            "undo" => undo_game(model)
            "quit" => quit_game(model)
            "score" => score_game(model)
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
## word up to a longer one. Encodings checked against the inspector's
## own codecs: 636174 is cat in hex, ZG9n is dog in base64, MZXW6===
## is foo in base32, Cn8eVZg is hello in base58, YXJjYWRl is arcade
## in base64 and 71756172746572 is quarter in hex.
Round : { label : Str, encoded : Str, answer : Str, hint1 : Str }

round_info : U64 -> Round
round_info = |level| {
    if level == 1 {
        { label: "Hex", encoded: "636174", answer: "cat", hint1: "hex writes each byte as two digits; lowercase letters run from 61 for a upwards." }
    } else if level == 2 {
        { label: "Base64", encoded: "ZG9n", answer: "dog", hint1: "base64 writes three bytes as four characters from A-Z, a-z, 0-9, + and /; four characters with no padding is three letters." }
    } else if level == 3 {
        { label: "Base32", encoded: "MZXW6===", answer: "foo", hint1: "base32 uses A-Z and 2-7, padded with = to a multiple of 8 characters; three = signs mean three bytes." }
    } else if level == 4 {
        { label: "Base58", encoded: "Cn8eVZg", answer: "hello", hint1: "base58 is the Bitcoin alphabet with no padding, and it leaves out 0, O, I and l so nothing looks alike." }
    } else if level == 5 {
        { label: "Base64", encoded: "YXJjYWRl", answer: "arcade", hint1: "split it into two base64 groups of four characters: each group is three letters." }
    } else {
        { label: "Hex", encoded: "71756172746572", answer: "quarter", hint1: "read the hex in pairs, one byte a pair; lowercase letters run from 61 for a to 7a for z." }
    }
}

game_lines : Model -> List(Str)
game_lines = |model| {
    if model.game_status == 1 {
        info = round_info(model.game_level)
        [
            "Round ${model.game_level.to_str()}/6  Score ${model.game_score.to_str()}  Lives ${model.game_lives.to_str()}  Tries ${model.game_tries.to_str()}  Streak ${model.game_streak.to_str()}  Hints ${model.game_hints.to_str()}/2",
            "Decode this ${info.label}: ${info.encoded}",
            "Goal: clear 6 rounds. Type guess <word>; hint costs 15.",
        ]
    } else if model.game_status == 2 {
        [
            "YOU WIN! Final score ${model.game_score.to_str()}.",
            "Cleared all 6 rounds with ${model.game_lives.to_str()} lives left. Type next to play again, or use the inspector.",
        ]
    } else if model.game_status == 3 {
        info = round_info(model.game_level)
        [
            "Game over. Final score ${model.game_score.to_str()}.",
            "The word was ${info.answer}. Type next to play again, or use the inspector.",
        ]
    } else if model.game_level > 0 {
        [
            "Decode challenge quit at round ${model.game_level.to_str()}/6. Score ${model.game_score.to_str()}.",
            "Type play to start again, or use the inspector.",
        ]
    } else {
        ["Decode challenge: type play to clear 6 decode rounds."]
    }
}

prompt_message : U64, U64 -> Str
prompt_message = |level, score| {
    info = round_info(level)
    "Round ${level.to_str()}/6, score ${score.to_str()}: decode this ${info.label}: ${info.encoded}. Type guess <word>."
}

win_message : U64 -> Str
win_message = |score| "YOU WIN! Final score ${score.to_str()}. Type next to play again, or use the inspector."

lost_message : U64, U64 -> Str
lost_message = |level, score| "Out of lives. The word was ${round_info(level).answer}. Final score ${score.to_str()}. Type next to play again, or use the inspector."

quit_message : U64, U64 -> Str
quit_message = |level, score| "Game quit at round ${level.to_str()}/6 with score ${score.to_str()}. Type play to start again, or use the inspector."

## The message a restored game shows, from its fields alone.
status_message : Model -> Str
status_message = |model| {
    if model.game_status == 1 {
        prompt_message(model.game_level, model.game_score)
    } else if model.game_status == 2 {
        win_message(model.game_score)
    } else if model.game_status == 3 {
        lost_message(model.game_level, model.game_score)
    } else {
        quit_message(model.game_level, model.game_score)
    }
}

start_game : Model -> Model
start_game = |model| {
    if model.game_status == 1 {
        Commands.fail(model, "A game is already running at round ${model.game_level.to_str()}/6: guess, hint, undo or quit first.")
    } else {
        {
            ..model,
            game_level: 1,
            game_score: 0,
            game_lives: 3,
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
            message: prompt_message(1, 0),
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
award_for = |model| {
    streak_bonus = if model.game_streak >= 2 { 10 * (model.game_streak - 1) } else { 0 }
    try_penalty = if model.game_tries >= 3 { 0 } else { 25 * (3 - model.game_tries) }
    base = 100 * model.game_level + streak_bonus
    penalty = try_penalty + 15 * model.game_hints
    if base > penalty { base - penalty } else { 0 }
}

make_guess : Model, Str -> Model
make_guess = |model, raw_guess| {
    guess = lower_ascii(trim_spaces(raw_guess))
    if model.game_status != 1 {
        Commands.fail(model, "No game is running. Type play to start the decode challenge.")
    } else if guess == "" {
        Commands.fail(model, "Type guess <word>, or just the word you think it decodes to.")
    } else {
        info = round_info(model.game_level)
        saved = save_prev(model)
        answer_len = List.len(Str.to_utf8(info.answer))
        if guess == info.answer {
            new_score = model.game_score + award_for(model)
            if model.game_level >= 6 {
                { ..saved, game_score: new_score, game_streak: model.game_streak + 1, game_status: 2, ok: Bool.True, message: win_message(new_score) }
            } else {
                { ..saved, game_level: model.game_level + 1, game_score: new_score, game_tries: 3, game_hints: 0, game_streak: model.game_streak + 1, game_status: 1, ok: Bool.True, message: prompt_message(model.game_level + 1, new_score) }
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
                    { ..saved, game_lives: 0, game_tries: 0, game_streak: 0, game_status: 3, ok: Bool.False, message: lost_message(model.game_level, model.game_score) }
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
        info = round_info(model.game_level)
        saved = save_prev(model)
        taken = model.game_hints + 1
        text = if model.game_hints == 0 {
            "Hint 1: ${info.hint1}"
        } else {
            first = Str.from_utf8_lossy([List.get(Str.to_utf8(info.answer), 0) ?? 63])
            "Hint 2: the word starts with '${first}' and has ${List.len(Str.to_utf8(info.answer)).to_str()} letters."
        }
        { ..saved, game_hints: taken, ok: Bool.True, message: "${text} (-15 points from this round's award; hint ${taken.to_str()}/2.)" }
    }
}

undo_game : Model -> Model
undo_game = |model| {
    if !model.has_prev {
        Commands.fail(model, "Nothing to undo.")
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
        { ..model, game_status: 0, has_prev: Bool.False, ok: Bool.True, message: quit_message(model.game_level, model.game_score) }
    }
}

score_game : Model -> Model
score_game = |model| {
    if model.game_status == 0 and model.game_level == 0 {
        { ..model, ok: Bool.True, message: "No game yet. Type play to start the decode challenge." }
    } else {
        { ..model, ok: Bool.True, message: "Score ${model.game_score.to_str()}; round ${model.game_level.to_str()}/6; lives ${model.game_lives.to_str()}; tries ${model.game_tries.to_str()}; streak ${model.game_streak.to_str()}; hints ${model.game_hints.to_str()}/2; status ${status_word(model.game_status)}." }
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
    model.game_level == 0 and model.game_score == 0 and model.game_lives == 3
    and model.game_tries == 3 and model.game_hints == 0 and model.game_streak == 0
    and model.game_status == 0 and model.prev_level == 0 and model.prev_score == 0
    and model.prev_lives == 3 and model.prev_tries == 3 and model.prev_hints == 0
    and model.prev_streak == 0 and model.prev_status == 0 and !model.has_prev
}

## The old format is the inspector command alone, when no game state
## differs from the start. A game appends its fields after " |game ".
snapshot : Model -> Str
snapshot = |model| {
    if game_is_default(model) {
        model.command
    } else {
        has_prev = if model.has_prev { "1" } else { "0" }
        "${model.command} |game ${model.game_level.to_str()} ${model.game_score.to_str()} ${model.game_lives.to_str()} ${model.game_tries.to_str()} ${model.game_hints.to_str()} ${model.game_streak.to_str()} ${model.game_status.to_str()} ${model.prev_level.to_str()} ${model.prev_score.to_str()} ${model.prev_lives.to_str()} ${model.prev_tries.to_str()} ${model.prev_hints.to_str()} ${model.prev_streak.to_str()} ${model.prev_status.to_str()} ${has_prev}"
    }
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
## " |game ", then set the game fields and the message they imply.
## Anything that does not round-trip is refused, so the caller can
## fall back to the legacy reading of the same text.
restore_game : Str -> Try(Model, [Bad])
restore_game = |text| {
    parts = Str.split_on(text, " |game ")
    if List.len(parts) < 2 {
        Err(Bad)
    } else {
        command = Str.join_with(List.drop_last(parts, 1), " |game ")
        fields = Str.split_on(List.last(parts) ?? "", " ")
        numbers_ok = List.len(fields) == 15 and List.all(fields, |field| match parse_u64(field) {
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
        current_ok = level <= 6 and lives <= 3 and tries <= 3 and hints <= 2 and streak <= 6 and status <= 3 and has_prev_num <= 1
        prev_ok = prev_level <= 6 and prev_lives <= 3 and prev_tries <= 3 and prev_hints <= 2 and prev_streak <= 6 and prev_status <= 3
        shape_ok = if status == 1 {
            level >= 1 and lives >= 1 and tries >= 1
        } else if status == 2 {
            level == 6
        } else if status == 3 {
            level >= 1 and lives == 0 and tries == 0
        } else {
            Bool.True
        }
        base = if command == "" { init(0) } else { update(init(0), 1, command) }
        base_ok = command == "" or (base.ok and base.command == command)
        candidate = {
            ..base,
            game_level: level,
            game_score: score,
            game_lives: lives,
            game_tries: tries,
            game_hints: hints,
            game_streak: streak,
            game_status: status,
            prev_level,
            prev_score,
            prev_lives,
            prev_tries,
            prev_hints,
            prev_streak,
            prev_status,
            has_prev: has_prev_num == 1,
            ok: Bool.True,
            message: "",
        }
        restored = { ..candidate, message: status_message(candidate) }
        if numbers_ok and current_ok and prev_ok and shape_ok and base_ok and snapshot(restored) == text {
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
# next after the win starts a fresh campaign.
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
    and Str.contains(view(m7), "YOU WIN! Final score 2200.")
    and m8.game_status == 1 and m8.game_level == 1 and m8.game_score == 0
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
    and Str.contains(hinted_twice.message, "starts with 'c'")
    and !third.ok and third.game_hints == 2
    and solved.game_score == 85 and solved.game_level == 2 and solved.game_hints == 0
}
# Undo takes back one guess or hint.
expect {
    started = update(init(0), 1, "play")
    wrong = update(started, 1, "guess dog")
    undone = update(wrong, 1, "undo")
    solved = update(started, 1, "guess cat")
    unsolved = update(solved, 1, "undo")
    undone.game_tries == 3 and undone.game_level == 1 and !undone.has_prev
    and unsolved.game_level == 1 and unsolved.game_score == 0 and unsolved.game_status == 1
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
# Nine wrong guesses spend three lives of three tries and lose.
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
    m4.game_lives == 2 and m4.game_tries == 3
    and m10.game_status == 3 and m10.game_lives == 0 and m10.game_tries == 0
    and Str.contains(m10.message, "The word was cat.")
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
