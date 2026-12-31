import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocText
import primitives.OptionalCap

## Pure Multi-Platform Media Viewer (GIF / Video / Audio + WebVTT + MediaStream).
##
## Features:
## - Playback controls (`play`, `pause`, `seek <ms>`, `mute`, `unmute`)
## - Graceful audio degradation (`audio present` / `audio absent`) preserving WebVTT captions
## - Real pure-Roc WebVTT parser (`parse_vtt <text>`) with integer tick `timescale: 1000`
##   and active cue rendering at `position_ms`
## - MediaStream ceiling state machine (`stream_open`, `stream_push`, `stream_finish`, `stream_abort`):
##   - `MAX_MEDIA_BYTES = 268435456` (256 MiB)
##   - `MAX_FRAME = 65536` (64 KiB)
##   - `FrameTooLarge` (> 64 KiB) rejected with 0 buffer growth & credit unchanged
##   - Exact 256 MiB accepted; `+1B` rejected with `Oversize` before finish (0 growth, credit unchanged)
##   - `stream_abort` clears buffer to 0 with ZERO partial artifact persisted
## - Arcade challenge mode (`challenge` / `answer <n>` / `hint` / `next` /
##   `help` / `reset`, state-aware verbatim `Buttons:` row in the view):
##   5 escalating rounds per set whose answers are computed by the WebVTT
##   parser and the MediaStream ceiling math above, 3 tries per round,
##   streak scoring, hint for -25, 300-point goal with WIN/LOSE banner and
##   S/A/B/C/D grade. The init seed picks the starting set (seed 0 = set 1,
##   the legacy questions); sets past 3 are generated per set so `next`
##   keeps escalating instead of repeating set 3. Restart/reset never
##   refund a hint, score, or banked points, and the parser/stream tools
##   are locked mid-round so they cannot be used as an answer oracle.
##
## Wasm32 safety: never reuses a `Str` after `Str.to_utf8`, never uses `Str.split_on`.

max_media_bytes : U64
max_media_bytes = 268435456

max_frame_bytes : U64
max_frame_bytes = 65536

vtt_timescale : U64
vtt_timescale = 1000

VttCue : {
    start_ms : U64,
    end_ms : U64,
    text : Str,
    timescale : U64,
}

Artifact : {
    id : Str,
    size : U64,
    frames : U64,
}

Model : {
    title : Str,
    playing : Bool,
    position_ms : U64,
    duration_ms : U64,
    muted : Bool,
    audio_available : Bool,
    degraded_to_captions : Bool,
    webvtt : Str,
    stream_id : U64,
    stream_state : Str,
    stream_ceiling : U64,
    stream_credit : U64,
    stream_buffered : U64,
    stream_frames : U64,
    stream_error : Str,
    artifacts : List(Artifact),
    steps : U64,
    challenge_active : Bool,
    challenge_set : U64,
    challenge_round : U64,
    challenge_score : I64,
    challenge_banked : I64,
    challenge_tries : U64,
    challenge_streak : U64,
    challenge_hint_used : Bool,
    last_msg : Str,
}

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
    program = { init, update, view, layout, records, wants, snapshot, restore }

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

default_webvtt : Str
default_webvtt = Str.join_with(
    [
        "WEBVTT",
        "",
        "00:00:00.000 --> 00:00:02.000",
        "Welcome to the ID multiplatform media viewer.",
        "",
        "00:00:02.000 --> 00:00:05.000",
        "WebVTT captions remain synchronized at millisecond ticks.",
    ],
    "\n",
)

init : U64 -> Model
init = |seed| {
    title: "demo-clip.webm",
    playing: Bool.False,
    position_ms: 0,
    duration_ms: 10000,
    muted: Bool.False,
    audio_available: Bool.True,
    degraded_to_captions: Bool.False,
    webvtt: default_webvtt,
    stream_id: 0,
    stream_state: "idle",
    stream_ceiling: max_media_bytes,
    stream_credit: 5000,
    stream_buffered: 0,
    stream_frames: 0,
    stream_error: "",
    artifacts: [],
    steps: 0,
    challenge_active: Bool.False,
    challenge_set: mod_u64(seed, 3),
    challenge_round: 0,
    challenge_score: 0,
    challenge_banked: 0,
    challenge_tries: 3,
    challenge_streak: 0,
    challenge_hint_used: Bool.False,
    last_msg: "READY media-viewer pos=0ms cues=2 timescale=1000",
}

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    parsed_ev = split_raw_command(raw_ev)
    cmd = parsed_ev.cmd
    rest_bytes = parsed_ev.rest_bytes
    if cmd == "" {
        model
    } else if is_no_arg_cmd(cmd) and !List.is_empty(split_ws_tokens(rest_bytes)) {
        notice(model, "Junk after ${cmd} - nothing changed. Type help for commands.")
    } else if model.challenge_active and (cmd == "parse_vtt" or cmd == "stream_open" or cmd == "stream_push") {
        notice(model, "Tools locked during a challenge round - finish the round first. Nothing changed.")
    } else if cmd == "seek" and !valid_seek_args(rest_bytes) {
        notice(model, "Seek with one whole number, like seek <ms>. Nothing changed.")
    } else if cmd == "audio" and !valid_audio_args(rest_bytes) {
        notice(model, "Use audio present or audio absent. Nothing changed.")
    } else if cmd == "stream_open" and !valid_stream_open_args(rest_bytes) {
        notice(model, "Use stream_open [ceiling] [credit] with whole numbers. Nothing changed.")
    } else if cmd == "stream_push" and !valid_stream_push_args(rest_bytes) {
        notice(model, "Use stream_push <frame_bytes> [repeat] with whole numbers from 1 up. Nothing changed.")
    } else if is_digit_cmd(cmd) and !List.is_empty(split_ws_tokens(rest_bytes)) {
        notice(model, "Answer with one whole number, like answer <n>. No try used.")
    } else if cmd == "play" {
        {
            title: model.title,
            playing: Bool.True,
            position_ms: model.position_ms,
            duration_ms: model.duration_ms,
            muted: model.muted,
            audio_available: model.audio_available,
            degraded_to_captions: model.degraded_to_captions,
            webvtt: model.webvtt,
            stream_id: model.stream_id,
            stream_state: model.stream_state,
            stream_ceiling: model.stream_ceiling,
            stream_credit: model.stream_credit,
            stream_buffered: model.stream_buffered,
            stream_frames: model.stream_frames,
            stream_error: model.stream_error,
            artifacts: model.artifacts,
            steps: model.steps + 1,
            challenge_active: model.challenge_active,
            challenge_set: model.challenge_set,
            challenge_round: model.challenge_round,
            challenge_score: model.challenge_score,
            challenge_banked: model.challenge_banked,
            challenge_tries: model.challenge_tries,
            challenge_streak: model.challenge_streak,
            challenge_hint_used: model.challenge_hint_used,
            last_msg: "PLAY pos=${U64.to_str(model.position_ms)}ms",
        }
    } else if cmd == "pause" {
        {
            title: model.title,
            playing: Bool.False,
            position_ms: model.position_ms,
            duration_ms: model.duration_ms,
            muted: model.muted,
            audio_available: model.audio_available,
            degraded_to_captions: model.degraded_to_captions,
            webvtt: model.webvtt,
            stream_id: model.stream_id,
            stream_state: model.stream_state,
            stream_ceiling: model.stream_ceiling,
            stream_credit: model.stream_credit,
            stream_buffered: model.stream_buffered,
            stream_frames: model.stream_frames,
            stream_error: model.stream_error,
            artifacts: model.artifacts,
            steps: model.steps + 1,
            challenge_active: model.challenge_active,
            challenge_set: model.challenge_set,
            challenge_round: model.challenge_round,
            challenge_score: model.challenge_score,
            challenge_banked: model.challenge_banked,
            challenge_tries: model.challenge_tries,
            challenge_streak: model.challenge_streak,
            challenge_hint_used: model.challenge_hint_used,
            last_msg: "PAUSE pos=${U64.to_str(model.position_ms)}ms",
        }
    } else if cmd == "seek" {
        arg = Line.format_line(RocText.text_of(trim_ascii_ws(rest_bytes)))
        raw_ms = parse_u64_or(arg, model.position_ms)
        clamped = if raw_ms > model.duration_ms { model.duration_ms } else { raw_ms }
        cues = parse_webvtt(model.webvtt).cues
        cue = active_cue_at(cues, clamped)
        {
            title: model.title,
            playing: model.playing,
            position_ms: clamped,
            duration_ms: model.duration_ms,
            muted: model.muted,
            audio_available: model.audio_available,
            degraded_to_captions: model.degraded_to_captions,
            webvtt: model.webvtt,
            stream_id: model.stream_id,
            stream_state: model.stream_state,
            stream_ceiling: model.stream_ceiling,
            stream_credit: model.stream_credit,
            stream_buffered: model.stream_buffered,
            stream_frames: model.stream_frames,
            stream_error: model.stream_error,
            artifacts: model.artifacts,
            steps: model.steps + 1,
            challenge_active: model.challenge_active,
            challenge_set: model.challenge_set,
            challenge_round: model.challenge_round,
            challenge_score: model.challenge_score,
            challenge_banked: model.challenge_banked,
            challenge_tries: model.challenge_tries,
            challenge_streak: model.challenge_streak,
            challenge_hint_used: model.challenge_hint_used,
            last_msg: "SEEK pos=${U64.to_str(clamped)}ms cue=${cue}",
        }
    } else if cmd == "mute" {
        {
            title: model.title,
            playing: model.playing,
            position_ms: model.position_ms,
            duration_ms: model.duration_ms,
            muted: Bool.True,
            audio_available: model.audio_available,
            degraded_to_captions: model.degraded_to_captions,
            webvtt: model.webvtt,
            stream_id: model.stream_id,
            stream_state: model.stream_state,
            stream_ceiling: model.stream_ceiling,
            stream_credit: model.stream_credit,
            stream_buffered: model.stream_buffered,
            stream_frames: model.stream_frames,
            stream_error: model.stream_error,
            artifacts: model.artifacts,
            steps: model.steps + 1,
            challenge_active: model.challenge_active,
            challenge_set: model.challenge_set,
            challenge_round: model.challenge_round,
            challenge_score: model.challenge_score,
            challenge_banked: model.challenge_banked,
            challenge_tries: model.challenge_tries,
            challenge_streak: model.challenge_streak,
            challenge_hint_used: model.challenge_hint_used,
            last_msg: "MUTED",
        }
    } else if cmd == "unmute" {
        {
            title: model.title,
            playing: model.playing,
            position_ms: model.position_ms,
            duration_ms: model.duration_ms,
            muted: Bool.False,
            audio_available: model.audio_available,
            degraded_to_captions: model.degraded_to_captions,
            webvtt: model.webvtt,
            stream_id: model.stream_id,
            stream_state: model.stream_state,
            stream_ceiling: model.stream_ceiling,
            stream_credit: model.stream_credit,
            stream_buffered: model.stream_buffered,
            stream_frames: model.stream_frames,
            stream_error: model.stream_error,
            artifacts: model.artifacts,
            steps: model.steps + 1,
            challenge_active: model.challenge_active,
            challenge_set: model.challenge_set,
            challenge_round: model.challenge_round,
            challenge_score: model.challenge_score,
            challenge_banked: model.challenge_banked,
            challenge_tries: model.challenge_tries,
            challenge_streak: model.challenge_streak,
            challenge_hint_used: model.challenge_hint_used,
            last_msg: "UNMUTED",
        }
    } else if cmd == "audio" {
        arg = lowercase_ascii(Line.format_line(RocText.text_of(trim_ascii_ws(rest_bytes))))
        cues = parse_webvtt(model.webvtt).cues
        if arg == "absent" or arg == "off" or arg == "none" {
            {
                title: model.title,
                playing: model.playing,
                position_ms: model.position_ms,
                duration_ms: model.duration_ms,
                muted: model.muted,
                audio_available: Bool.False,
                degraded_to_captions: Bool.True,
                webvtt: model.webvtt,
                stream_id: model.stream_id,
                stream_state: model.stream_state,
                stream_ceiling: model.stream_ceiling,
                stream_credit: model.stream_credit,
                stream_buffered: model.stream_buffered,
                stream_frames: model.stream_frames,
                stream_error: model.stream_error,
                artifacts: model.artifacts,
                steps: model.steps + 1,
                challenge_active: model.challenge_active,
                challenge_set: model.challenge_set,
                challenge_round: model.challenge_round,
                challenge_score: model.challenge_score,
                challenge_banked: model.challenge_banked,
                challenge_tries: model.challenge_tries,
                challenge_streak: model.challenge_streak,
                challenge_hint_used: model.challenge_hint_used,
                last_msg: "AUDIO absent degraded_to_captions=true cues=${U64.to_str(List.len(cues))}",
            }
        } else {
            {
                title: model.title,
                playing: model.playing,
                position_ms: model.position_ms,
                duration_ms: model.duration_ms,
                muted: model.muted,
                audio_available: Bool.True,
                degraded_to_captions: Bool.False,
                webvtt: model.webvtt,
                stream_id: model.stream_id,
                stream_state: model.stream_state,
                stream_ceiling: model.stream_ceiling,
                stream_credit: model.stream_credit,
                stream_buffered: model.stream_buffered,
                stream_frames: model.stream_frames,
                stream_error: model.stream_error,
                artifacts: model.artifacts,
                steps: model.steps + 1,
                challenge_active: model.challenge_active,
                challenge_set: model.challenge_set,
                challenge_round: model.challenge_round,
                challenge_score: model.challenge_score,
                challenge_banked: model.challenge_banked,
                challenge_tries: model.challenge_tries,
                challenge_streak: model.challenge_streak,
                challenge_hint_used: model.challenge_hint_used,
                last_msg: "AUDIO present degraded_to_captions=false cues=${U64.to_str(List.len(cues))}",
            }
        }
    } else if cmd == "parse_vtt" {
        decoded = RocText.text_of(unescape_newlines_bytes(trim_end_crlf_bytes(rest_bytes)))
        parsed = parse_webvtt(decoded)
        if parsed.valid {
            {
                title: model.title,
                playing: model.playing,
                position_ms: model.position_ms,
                duration_ms: model.duration_ms,
                muted: model.muted,
                audio_available: model.audio_available,
                degraded_to_captions: model.degraded_to_captions,
                webvtt: decoded,
                stream_id: model.stream_id,
                stream_state: model.stream_state,
                stream_ceiling: model.stream_ceiling,
                stream_credit: model.stream_credit,
                stream_buffered: model.stream_buffered,
                stream_frames: model.stream_frames,
                stream_error: model.stream_error,
                artifacts: model.artifacts,
                steps: model.steps + 1,
                challenge_active: model.challenge_active,
                challenge_set: model.challenge_set,
                challenge_round: model.challenge_round,
                challenge_score: model.challenge_score,
                challenge_banked: model.challenge_banked,
                challenge_tries: model.challenge_tries,
                challenge_streak: model.challenge_streak,
                challenge_hint_used: model.challenge_hint_used,
                last_msg: "VTT ok cues=${U64.to_str(List.len(parsed.cues))} timescale=1000",
            }
        } else {
            {
                title: model.title,
                playing: model.playing,
                position_ms: model.position_ms,
                duration_ms: model.duration_ms,
                muted: model.muted,
                audio_available: model.audio_available,
                degraded_to_captions: model.degraded_to_captions,
                webvtt: model.webvtt,
                stream_id: model.stream_id,
                stream_state: model.stream_state,
                stream_ceiling: model.stream_ceiling,
                stream_credit: model.stream_credit,
                stream_buffered: model.stream_buffered,
                stream_frames: model.stream_frames,
                stream_error: model.stream_error,
                artifacts: model.artifacts,
                steps: model.steps + 1,
                challenge_active: model.challenge_active,
                challenge_set: model.challenge_set,
                challenge_round: model.challenge_round,
                challenge_score: model.challenge_score,
                challenge_banked: model.challenge_banked,
                challenge_tries: model.challenge_tries,
                challenge_streak: model.challenge_streak,
                challenge_hint_used: model.challenge_hint_used,
                last_msg: "ERROR invalid_vtt",
            }
        }
    } else if cmd == "stream_open" {
        args = split_ws_tokens(rest_bytes)
        req_ceiling = match List.get(args, 0) {
            Ok(b) => parse_u64_or(RocText.text_of(b), max_media_bytes)
            Err(_) => max_media_bytes
        }
        clamped_ceiling = if req_ceiling == 0 or req_ceiling > max_media_bytes {
            max_media_bytes
        } else {
            req_ceiling
        }
        req_credit = match List.get(args, 1) {
            Ok(b) => parse_u64_or(RocText.text_of(b), 5000)
            Err(_) => 5000
        }
        next_id = model.stream_id + 1
        {
            title: model.title,
            playing: model.playing,
            position_ms: model.position_ms,
            duration_ms: model.duration_ms,
            muted: model.muted,
            audio_available: model.audio_available,
            degraded_to_captions: model.degraded_to_captions,
            webvtt: model.webvtt,
            stream_id: next_id,
            stream_state: "open",
            stream_ceiling: clamped_ceiling,
            stream_credit: req_credit,
            stream_buffered: 0,
            stream_frames: 0,
            stream_error: "",
            artifacts: model.artifacts,
            steps: model.steps + 1,
            challenge_active: model.challenge_active,
            challenge_set: model.challenge_set,
            challenge_round: model.challenge_round,
            challenge_score: model.challenge_score,
            challenge_banked: model.challenge_banked,
            challenge_tries: model.challenge_tries,
            challenge_streak: model.challenge_streak,
            challenge_hint_used: model.challenge_hint_used,
            last_msg: "STREAM_OPEN id=${U64.to_str(next_id)} ceiling=${U64.to_str(clamped_ceiling)} credit=${U64.to_str(req_credit)}",
        }
    } else if cmd == "stream_push" {
        args = split_ws_tokens(rest_bytes)
        frame_bytes = match List.get(args, 0) {
            Ok(b) => parse_u64_or(RocText.text_of(b), 0)
            Err(_) => 0
        }
        repeat_count = match List.get(args, 1) {
            Ok(b) => parse_u64_or(RocText.text_of(b), 1)
            Err(_) => 1
        }
        apply_stream_push(model, frame_bytes, repeat_count)
    } else if cmd == "stream_abort" {
        {
            title: model.title,
            playing: model.playing,
            position_ms: model.position_ms,
            duration_ms: model.duration_ms,
            muted: model.muted,
            audio_available: model.audio_available,
            degraded_to_captions: model.degraded_to_captions,
            webvtt: model.webvtt,
            stream_id: model.stream_id,
            stream_state: "aborted",
            stream_ceiling: model.stream_ceiling,
            stream_credit: model.stream_credit,
            stream_buffered: 0,
            stream_frames: 0,
            stream_error: "",
            artifacts: model.artifacts,
            steps: model.steps + 1,
            challenge_active: model.challenge_active,
            challenge_set: model.challenge_set,
            challenge_round: model.challenge_round,
            challenge_score: model.challenge_score,
            challenge_banked: model.challenge_banked,
            challenge_tries: model.challenge_tries,
            challenge_streak: model.challenge_streak,
            challenge_hint_used: model.challenge_hint_used,
            last_msg: "STREAM_ABORT discarded=true buffered=0 artifacts=${U64.to_str(List.len(model.artifacts))}",
        }
    } else if cmd == "stream_finish" {
        if model.stream_state != "open" {
            set_stream_err(model, "StreamNotOpen")
        } else {
            art_id = "artifact_${U64.to_str(model.stream_id)}"
            art = { id: art_id, size: model.stream_buffered, frames: model.stream_frames }
            {
                title: model.title,
                playing: model.playing,
                position_ms: model.position_ms,
                duration_ms: model.duration_ms,
                muted: model.muted,
                audio_available: model.audio_available,
                degraded_to_captions: model.degraded_to_captions,
                webvtt: model.webvtt,
                stream_id: model.stream_id,
                stream_state: "finished",
                stream_ceiling: model.stream_ceiling,
                stream_credit: model.stream_credit,
                stream_buffered: model.stream_buffered,
                stream_frames: model.stream_frames,
                stream_error: "",
                artifacts: List.append(model.artifacts, art),
                steps: model.steps + 1,
                challenge_active: model.challenge_active,
                challenge_set: model.challenge_set,
                challenge_round: model.challenge_round,
                challenge_score: model.challenge_score,
                challenge_banked: model.challenge_banked,
                challenge_tries: model.challenge_tries,
                challenge_streak: model.challenge_streak,
                challenge_hint_used: model.challenge_hint_used,
                last_msg: "STREAM_FINISH ok id=${art_id} size=${U64.to_str(model.stream_buffered)}",
            }
        }
    } else if cmd == "challenge" {
        handle_challenge(model)
    } else if cmd == "answer" {
        handle_answer(model, rest_bytes)
    } else if cmd == "hint" {
        handle_hint(model)
    } else if cmd == "next" {
        handle_next(model)
    } else if cmd == "again" {
        if challenge_finished(model) {
            handle_next(model)
        } else if model.challenge_active {
            notice(model, "Challenge already in progress - round ${U64.to_str(model.challenge_round)}/5. No restart, score and hints stand.")
        } else {
            start_challenge(model)
        }
    } else if cmd == "help" {
        { ..model, steps: model.steps + 1, last_msg: help_text }
    } else if cmd == "reset" {
        reset_model(model)
    } else if is_digit_cmd(cmd) {
        handle_answer(model, Str.to_utf8(cmd))
    } else if cmd == "quit" {
        {
            title: model.title,
            playing: model.playing,
            position_ms: model.position_ms,
            duration_ms: model.duration_ms,
            muted: model.muted,
            audio_available: model.audio_available,
            degraded_to_captions: model.degraded_to_captions,
            webvtt: model.webvtt,
            stream_id: model.stream_id,
            stream_state: model.stream_state,
            stream_ceiling: model.stream_ceiling,
            stream_credit: model.stream_credit,
            stream_buffered: model.stream_buffered,
            stream_frames: model.stream_frames,
            stream_error: model.stream_error,
            artifacts: model.artifacts,
            steps: model.steps + 1,
            challenge_active: model.challenge_active,
            challenge_set: model.challenge_set,
            challenge_round: model.challenge_round,
            challenge_score: model.challenge_score,
            challenge_banked: model.challenge_banked,
            challenge_tries: model.challenge_tries,
            challenge_streak: model.challenge_streak,
            challenge_hint_used: model.challenge_hint_used,
            last_msg: "BYE",
        }
    } else if cmd == "status" {
        {
            title: model.title,
            playing: model.playing,
            position_ms: model.position_ms,
            duration_ms: model.duration_ms,
            muted: model.muted,
            audio_available: model.audio_available,
            degraded_to_captions: model.degraded_to_captions,
            webvtt: model.webvtt,
            stream_id: model.stream_id,
            stream_state: model.stream_state,
            stream_ceiling: model.stream_ceiling,
            stream_credit: model.stream_credit,
            stream_buffered: model.stream_buffered,
            stream_frames: model.stream_frames,
            stream_error: model.stream_error,
            artifacts: model.artifacts,
            steps: model.steps + 1,
            challenge_active: model.challenge_active,
            challenge_set: model.challenge_set,
            challenge_round: model.challenge_round,
            challenge_score: model.challenge_score,
            challenge_banked: model.challenge_banked,
            challenge_tries: model.challenge_tries,
            challenge_streak: model.challenge_streak,
            challenge_hint_used: model.challenge_hint_used,
            last_msg: "STATUS playing=${bool_str(model.playing)} pos=${U64.to_str(model.position_ms)}ms stream=${model.stream_state} buffered=${U64.to_str(model.stream_buffered)}",
        }
    } else {
        notice(model, "Unknown command - nothing changed. Type help for commands.")
    }
}

# A notice changes only the message: no step, score, try, or tool state.
notice : Model, Str -> Model
notice = |model, msg| { ..model, last_msg: msg }

is_no_arg_cmd : Str -> Bool
is_no_arg_cmd = |cmd|
    cmd == "play" or cmd == "pause" or cmd == "mute" or cmd == "unmute"
    or cmd == "stream_finish" or cmd == "stream_abort" or cmd == "challenge"
    or cmd == "hint" or cmd == "next" or cmd == "again" or cmd == "help"
    or cmd == "reset" or cmd == "quit" or cmd == "status"

valid_seek_args : List(U8) -> Bool
valid_seek_args = |rest| {
    tokens = split_ws_tokens(rest)
    match parse_digits_strict(List.get(tokens, 0) ?? []) {
        Ok(_) => List.len(tokens) == 1
        Err(_) => Bool.False
    }
}

valid_audio_args : List(U8) -> Bool
valid_audio_args = |rest| {
    tokens = split_ws_tokens(rest)
    arg = lowercase_ascii(RocText.text_of(List.get(tokens, 0) ?? []))
    List.len(tokens) == 1 and (arg == "present" or arg == "absent" or arg == "off" or arg == "none")
}

all_digit_tokens : List(List(U8)) -> Bool
all_digit_tokens = |tokens| List.fold(tokens, Bool.True, |ok, tok| match parse_digits_strict(tok) {
    Ok(_) => ok
    Err(_) => Bool.False
})

valid_stream_open_args : List(U8) -> Bool
valid_stream_open_args = |rest| {
    tokens = split_ws_tokens(rest)
    List.len(tokens) <= 2 and all_digit_tokens(tokens)
}

valid_stream_push_args : List(U8) -> Bool
valid_stream_push_args = |rest| {
    tokens = split_ws_tokens(rest)
    frame = parse_u64_or(RocText.text_of(List.get(tokens, 0) ?? []), 0)
    repeat = parse_u64_or(RocText.text_of(List.get(tokens, 1) ?? [49]), 0)
    (List.len(tokens) == 1 or List.len(tokens) == 2)
    and all_digit_tokens(tokens) and frame >= 1 and repeat >= 1
}

# Reset only rewinds playback. Captions, stream, artifacts, and every
# challenge field (score, banked, tries, hint debt) survive, so reset
# cannot refund a hint or wipe a banked total / loaded setup.
reset_model : Model -> Model
reset_model = |model| { ..model, steps: model.steps + 1, playing: Bool.False, position_ms: 0, muted: Bool.False, last_msg: "READY media-viewer pos=0ms (setup, stream and challenge score kept)" }

# =========================================================================
# MediaStream Ceiling Enforcement (64 KiB Frame / 256 MiB Total)
# =========================================================================

apply_stream_push : Model, U64, U64 -> Model
apply_stream_push = |model, frame_bytes, repeat_count| {
    if model.stream_state != "open" {
        set_stream_err(model, "StreamNotOpen")
    } else if frame_bytes > max_frame_bytes {
        # Exact FrameTooLarge error BEFORE credit decrement and with ZERO buffer growth
        set_stream_err(model, "FrameTooLarge")
    } else if repeat_count == 0 {
        model
    } else if model.stream_credit < repeat_count {
        set_stream_err(model, "NoCredit")
    } else {
        remaining = if model.stream_ceiling >= model.stream_buffered {
            model.stream_ceiling - model.stream_buffered
        } else {
            0
        }
        exceeds = frame_bytes > 0 and repeat_count > remaining / frame_bytes
        if exceeds {
            # Exact Oversize error BEFORE finish, credit UNCHANGED, ZERO buffer growth
            set_stream_err(model, "Oversize")
        } else {
            added = frame_bytes * repeat_count
            new_buffered = model.stream_buffered + added
            new_credit = model.stream_credit - repeat_count
            new_frames = model.stream_frames + repeat_count
            {
                title: model.title,
                playing: model.playing,
                position_ms: model.position_ms,
                duration_ms: model.duration_ms,
                muted: model.muted,
                audio_available: model.audio_available,
                degraded_to_captions: model.degraded_to_captions,
                webvtt: model.webvtt,
                stream_id: model.stream_id,
                stream_state: model.stream_state,
                stream_ceiling: model.stream_ceiling,
                stream_credit: new_credit,
                stream_buffered: new_buffered,
                stream_frames: new_frames,
                stream_error: "",
                artifacts: model.artifacts,
                steps: model.steps + 1,
                challenge_active: model.challenge_active,
                challenge_set: model.challenge_set,
                challenge_round: model.challenge_round,
                challenge_score: model.challenge_score,
                challenge_banked: model.challenge_banked,
                challenge_tries: model.challenge_tries,
                challenge_streak: model.challenge_streak,
                challenge_hint_used: model.challenge_hint_used,
                last_msg: "STREAM_PUSH ok buffered=${U64.to_str(new_buffered)} credit=${U64.to_str(new_credit)}",
            }
        }
    }
}

set_stream_err : Model, Str -> Model
set_stream_err = |model, err_code| {
    title: model.title,
    playing: model.playing,
    position_ms: model.position_ms,
    duration_ms: model.duration_ms,
    muted: model.muted,
    audio_available: model.audio_available,
    degraded_to_captions: model.degraded_to_captions,
    webvtt: model.webvtt,
    stream_id: model.stream_id,
    stream_state: model.stream_state,
    stream_ceiling: model.stream_ceiling,
    stream_credit: model.stream_credit,
    stream_buffered: model.stream_buffered,
    stream_frames: model.stream_frames,
    stream_error: err_code,
    artifacts: model.artifacts,
    steps: model.steps + 1,
    challenge_active: model.challenge_active,
    challenge_set: model.challenge_set,
    challenge_round: model.challenge_round,
    challenge_score: model.challenge_score,
    challenge_banked: model.challenge_banked,
    challenge_tries: model.challenge_tries,
    challenge_streak: model.challenge_streak,
    challenge_hint_used: model.challenge_hint_used,
    last_msg: "ERROR ${err_code} credit=${U64.to_str(model.stream_credit)} buffered=${U64.to_str(model.stream_buffered)}",
}

# =========================================================================
# Real Pure-Roc WebVTT Parser & Active Cue Sync (timescale: 1000)
# =========================================================================

parse_webvtt : Str -> { valid : Bool, cues : List(VttCue) }
parse_webvtt = |raw| {
    bytes = Str.to_utf8(raw)
    # Remove only a file-leading UTF-8 BOM; it is not caption text.
    body = if bytes_match_prefix(bytes, [239, 187, 191]) { List.drop_first(bytes, 3) } else { bytes }
    lines = Line.split_newlines_bytes(body)
    first_idx = find_first_nonempty_line(lines, 0, List.len(lines))
    if first_idx >= List.len(lines) {
        { valid: Bool.False, cues: [] }
    } else {
        first_line = trim_ascii_ws(List.get(lines, first_idx) ?? [])
        # A header suffix must begin after a space or tab, not be part
        # of the signature token (W3C WebVTT file structure, §4.1).
        next = List.get(first_line, 6) ?? 0
        signature_ok = bytes_match_prefix(first_line, [87, 69, 66, 86, 84, 84])
            and (List.len(first_line) == 6 or next == 32 or next == 9)
        if !signature_ok {
            { valid: Bool.False, cues: [] }
        } else {
            rest = List.sublist(lines, { start: first_idx + 1, len: List.len(lines) - first_idx - 1 })
            cues = parse_vtt_lines(rest, 0, List.len(rest), Bool.False, 0, 0, [], [])
            { valid: Bool.True, cues: cues }
        }
    }
}

find_first_nonempty_line : List(List(U8)), U64, U64 -> U64
find_first_nonempty_line = |lines, idx, len| {
    if idx >= len {
        len
    } else if List.is_empty(trim_ascii_ws(List.get(lines, idx) ?? [])) {
        find_first_nonempty_line(lines, idx + 1, len)
    } else {
        idx
    }
}

parse_vtt_lines : List(List(U8)), U64, U64, Bool, U64, U64, List(Str), List(VttCue) -> List(VttCue)
parse_vtt_lines = |lines, idx, len, in_cue, start_ms, end_ms, text_acc, cues| {
    if idx >= len {
        if in_cue and !List.is_empty(text_acc) {
            List.append(cues, {
                start_ms: start_ms,
                end_ms: end_ms,
                text: Str.join_with(text_acc, " "),
                timescale: vtt_timescale,
            })
        } else {
            cues
        }
    } else {
        raw_line = List.get(lines, idx) ?? []
        trimmed = trim_ascii_ws(raw_line)
        if List.is_empty(trimmed) {
            next_cues = if in_cue and !List.is_empty(text_acc) {
                List.append(cues, {
                    start_ms: start_ms,
                    end_ms: end_ms,
                    text: Str.join_with(text_acc, " "),
                    timescale: vtt_timescale,
                })
            } else {
                cues
            }
            parse_vtt_lines(lines, idx + 1, len, Bool.False, 0, 0, [], next_cues)
        } else if !in_cue and is_vtt_note_header(raw_line) and
            (idx == 0 or List.is_empty(trim_ascii_ws(List.get(lines, idx - 1) ?? []))) {
            next = skip_vtt_note(lines, idx + 1, len)
            parse_vtt_lines(lines, next, len, Bool.False, 0, 0, [], cues)
        } else {
            match parse_cue_timing_line(trimmed) {
                Ok(span) => {
                    next_cues = if in_cue and !List.is_empty(text_acc) {
                        List.append(cues, {
                            start_ms: start_ms,
                            end_ms: end_ms,
                            text: Str.join_with(text_acc, " "),
                            timescale: vtt_timescale,
                        })
                    } else {
                        cues
                    }
                    parse_vtt_lines(lines, idx + 1, len, Bool.True, span.start_ms, span.end_ms, [], next_cues)
                }
                Err(_) => {
                    if in_cue {
                        line_txt = Line.format_line(RocText.text_of(trimmed))
                        parse_vtt_lines(lines, idx + 1, len, Bool.True, start_ms, end_ms, List.append(text_acc, line_txt), cues)
                    } else {
                        # Optional cue identifier before a timing line
                        parse_vtt_lines(lines, idx + 1, len, Bool.False, 0, 0, [], cues)
                    }
                }
            }
        }
    }
}

# WebVTT §4.1: NOTE must be the block token, not an identifier prefix.
is_vtt_note_header : List(U8) -> Bool
is_vtt_note_header = |line| {
    after = List.get(line, 4) ?? 0
    bytes_match_prefix(line, [78, 79, 84, 69]) and (List.len(line) == 4 or after == 32 or after == 9)
}

skip_vtt_note : List(List(U8)), U64, U64 -> U64
skip_vtt_note = |lines, idx, len|
    if idx >= len or List.is_empty(List.get(lines, idx) ?? []) {
        idx
    } else {
        skip_vtt_note(lines, idx + 1, len)
    }

parse_cue_timing_line : List(U8) -> Try({ start_ms : U64, end_ms : U64 }, [NotTiming])
parse_cue_timing_line = |line| {
    # Locate `-->` ([45, 45, 62])
    match find_bytes_from(line, [45, 45, 62], 0) {
        Err(_) => Err(NotTiming)
        Ok(arrow_pos) => {
            left = trim_ascii_ws(List.sublist(line, { start: 0, len: arrow_pos }))
            after_arrow = trim_ascii_ws(List.sublist(line, { start: arrow_pos + 3, len: List.len(line) - arrow_pos - 3 }))
            # End timestamp stops at first space (ignores optional cue settings)
            end_tok_len = find_ascii_ws(after_arrow, 0, List.len(after_arrow))
            right = List.sublist(after_arrow, { start: 0, len: end_tok_len })
            match (parse_vtt_timestamp_ms(left), parse_vtt_timestamp_ms(right)) {
                (Ok(s_ms), Ok(e_ms)) => if e_ms > s_ms { Ok({ start_ms: s_ms, end_ms: e_ms }) } else { Err(NotTiming) }
                _ => Err(NotTiming)
            }
        }
    }
}

## Parse `HH:MM:SS.mmm` or `MM:SS.mmm` into exact integer milliseconds (`timescale: 1000`).
parse_vtt_timestamp_ms : List(U8) -> Try(U64, [BadTime])
parse_vtt_timestamp_ms = |bytes| {
    dot_pos = find_byte_pos(bytes, 46, 0, List.len(bytes))
    len = List.len(bytes)
    if dot_pos >= len or dot_pos == 0 {
        Err(BadTime)
    } else {
        hms_part = List.sublist(bytes, { start: 0, len: dot_pos })
        ms_part = List.sublist(bytes, { start: dot_pos + 1, len: len - dot_pos - 1 })
        if List.len(ms_part) != 3 {
            Err(BadTime)
        } else {
            match parse_digits_strict(ms_part) {
                Err(_) => Err(BadTime)
                Ok(ms) => {
                    parts = split_char_bytes(hms_part, 58)
                    pcount = List.len(parts)
                    if pcount == 3 {
                        hours = List.get(parts, 0) ?? []
                        mm_part = List.get(parts, 1) ?? []
                        ss_part = List.get(parts, 2) ?? []
                        match (parse_digits_strict(hours), parse_vtt_clock_part(mm_part), parse_vtt_clock_part(ss_part)) {
                            (Ok(hh), Ok(mm), Ok(ss)) => {
                                rest = ((mm * 60) + ss) * 1000 + ms
                                if List.len(hours) >= 2 and hh <= (18446744073709551615.U64 - rest) / 3600000 {
                                    Ok(hh * 3600000 + rest)
                                } else {
                                    Err(BadTime)
                                }
                            }
                            _ => Err(BadTime)
                        }
                    } else if pcount == 2 {
                        mm_part = List.get(parts, 0) ?? []
                        ss_part = List.get(parts, 1) ?? []
                        match (parse_vtt_clock_part(mm_part), parse_vtt_clock_part(ss_part)) {
                            (Ok(mm), Ok(ss)) => Ok(((mm * 60) + ss) * 1000 + ms)
                            _ => Err(BadTime)
                        }
                    } else {
                        Err(BadTime)
                    }
                }
            }
        }
    }
}

parse_vtt_clock_part : List(U8) -> Try(U64, [BadTime])
parse_vtt_clock_part = |bytes|
    if List.len(bytes) != 2 {
        Err(BadTime)
    } else match parse_digits_strict(bytes) {
        Ok(n) => if n <= 59 { Ok(n) } else { Err(BadTime) }
        Err(_) => Err(BadTime)
    }

active_cue_at : List(VttCue), U64 -> Str
active_cue_at = |cues, pos_ms| {
    List.fold(cues, "", |found, c| {
        if found != "" {
            found
        } else if pos_ms >= c.start_ms and pos_ms < c.end_ms {
            c.text
        } else {
            ""
        }
    })
}

# =========================================================================
# Arcade Challenge Mode: Cue Quest (WebVTT timing + MediaStream ceilings)
# =========================================================================
#
# 5 escalating rounds per set, 3 tries per round. Every answer is computed
# by the real machinery above -- parse_webvtt/active-cue timing for caption
# rounds, ceiling/buffered/frame/credit arithmetic for stream rounds -- and
# is never stored. Scoring is 100/60/30 by try plus a streak bonus of 10
# per consecutive correct round already banked in the streak; hint costs
# 25 once per round. Reaching the 300-point goal by the end of round 5
# wins. Playback/stream tool state is untouched by the game, and the game
# state rides the snapshot as additive keys (legacy snapshots restore idle).

# Verbatim commands the game accepts, only the ones live in this state:
# no dead Hint before a round, no dead Next/Challenge mid-round, and no
# repeat Hint button once the hint is already on screen.
button_row : Model -> Str
button_row = |model| {
    if model.challenge_active {
        if model.challenge_hint_used {
            "Buttons: [help] [reset]"
        } else {
            "Buttons: [hint] [help] [reset]"
        }
    } else if challenge_finished(model) {
        "Buttons: [next] [help] [reset]"
    } else {
        "Buttons: [challenge] [help] [reset]"
    }
}

challenge_finished : Model -> Bool
challenge_finished = |model| !model.challenge_active and model.challenge_round == 5 and model.challenge_set >= 1

challenge_goal : I64
challenge_goal = 300

help_text : Str
help_text = "Commands: play pause seek <ms> mute unmute | audio present|absent | parse_vtt <webvtt> | stream_open [ceiling] [credit] stream_push <frame_bytes> [repeat] stream_finish stream_abort | status quit reset (rewinds playback, keeps setup and score). Arcade Cue Quest: challenge starts 5 rounds, answer <n> (or a bare number) guesses, hint costs 25, next banks a finished set and starts a harder one. No restart mid-set: score and hints stand. Reach 300 points to win."

hud_line : Model -> Str
hud_line = |model| "Goal: ${challenge_goal.to_str()} | Score: ${model.challenge_score.to_str()} | Banked: ${model.challenge_banked.to_str()} | Round: ${U64.to_str(model.challenge_round)}/5 | Tries: ${U64.to_str(model.challenge_tries)} | Streak: ${U64.to_str(model.challenge_streak)}"

ChallengeQ : {
    prompt_lines : List(Str),
    step : Str,
    answer : U64,
}

cue_count_of : Str -> U64
cue_count_of = |track| List.len(parse_webvtt(track).cues)

nth_cue : List(VttCue), U64 -> VttCue
nth_cue = |cues, idx| List.get(cues, idx) ?? { start_ms: 0, end_ms: 0, text: "", timescale: vtt_timescale }

cue_at_or : List(VttCue), U64 -> VttCue
cue_at_or = |cues, pos_ms| List.fold(cues, { start_ms: 0, end_ms: 0, text: "", timescale: vtt_timescale }, |found, c| {
    if found.end_ms > 0 {
        found
    } else if pos_ms >= c.start_ms and pos_ms < c.end_ms {
        c
    } else {
        found
    }
})

frames_fit : U64, U64, U64 -> U64
frames_fit = |ceiling, buffered, frame| {
    if frame == 0 or buffered >= ceiling {
        0
    } else {
        (ceiling - buffered) / frame
    }
}

challenge_question : U64, U64 -> ChallengeQ
challenge_question = |set, round| {
    if set == 1 and round == 1 {
        track = ["WEBVTT", "", "00:00.000 --> 00:02.000", "Alpha", "", "00:02.000 --> 00:05.000", "Bravo", "", "00:05.000 --> 00:06.500", "Charlie"]
        {
            prompt_lines: List.concat(["How many captions (cues) are in this WebVTT track?"], track),
            step: "count each timing line (the ones with -->) once; the WEBVTT header, blank lines and caption text are not cues",
            answer: cue_count_of(Str.join_with(track, "\n")),
        }
    } else if set == 1 and round == 2 {
        track = ["WEBVTT", "", "00:00.000 --> 00:02.000", "Alpha", "", "00:02.000 --> 00:05.000", "Bravo", "", "00:05.000 --> 00:06.500", "Charlie"]
        cues = parse_webvtt(Str.join_with(track, "\n")).cues
        {
            prompt_lines: List.concat(["You seek to 3500ms in this track. The caption on screen then ends how many ms later?"], track),
            step: "find the cue whose start is at or before 3500 and whose end is after it, convert its end to ms, then subtract 3500",
            answer: cue_at_or(cues, 3500).end_ms - 3500,
        }
    } else if set == 1 and round == 3 {
        ceiling = 1048576
        buffered = 65536
        frame = 65536
        {
            prompt_lines: [
                "A MediaStream has ceiling ${U64.to_str(ceiling)} bytes with ${U64.to_str(buffered)} bytes already buffered.",
                "Each new frame is ${U64.to_str(frame)} bytes (the max frame). How many more whole frames fit before Oversize?",
            ],
            step: "subtract buffered from the ceiling, divide by the frame size, and drop any remainder",
            answer: frames_fit(ceiling, buffered, frame),
        }
    } else if set == 1 and round == 4 {
        track = ["WEBVTT", "", "00:00.000 --> 00:02.000", "Alpha", "", "00:04.250 --> 00:06.000", "Bravo"]
        cues = parse_webvtt(Str.join_with(track, "\n")).cues
        {
            prompt_lines: List.concat(["How many ms of silence sit between the first caption ending and the second caption starting?"], track),
            step: "convert the first cue end and the second cue start to ms, then subtract",
            answer: nth_cue(cues, 1).start_ms - nth_cue(cues, 0).end_ms,
        }
    } else if set == 1 {
        track = ["WEBVTT", "", "00:00.000 --> 00:03.000", "Alpha", "", "00:03.000 --> 00:07.500", "Bravo", "", "00:07.500 --> 00:12.500", "Charlie"]
        cues = parse_webvtt(Str.join_with(track, "\n")).cues
        {
            prompt_lines: List.concat(["At what ms does the final caption in this track disappear?"], track),
            step: "take the last timing line and convert its end timestamp (MM:SS.mmm) to ms",
            answer: nth_cue(cues, List.len(cues) - 1).end_ms,
        }
    } else if set == 2 and round == 1 {
        track = ["WEBVTT", "", "NOTE production notes", "still a note, not a caption", "", "intro-id", "00:00.000 --> 00:01.500", "One", "", "00:01.500 --> 00:03.000", "Two", "", "00:03.000 --> 00:04.500", "Three", "", "00:04.500 --> 00:06.000", "Four"]
        {
            prompt_lines: List.concat(["How many captions (cues) survive parsing this track? NOTE blocks and cue identifiers are not captions."], track),
            step: "skip the NOTE block and the identifier line, then count the timing lines",
            answer: cue_count_of(Str.join_with(track, "\n")),
        }
    } else if set == 2 and round == 2 {
        track = ["WEBVTT", "", "01:30.000 --> 01:45.250", "Late show"]
        cues = parse_webvtt(Str.join_with(track, "\n")).cues
        {
            prompt_lines: List.concat(["You seek to 100000ms in this track. The caption on screen then ends how many ms later?"], track),
            step: "convert the cue end 01:45.250 to ms (minutes times 60000, plus seconds and millis), then subtract 100000",
            answer: cue_at_or(cues, 100000).end_ms - 100000,
        }
    } else if set == 2 and round == 3 {
        ceiling = 268435456
        buffered = 200000000
        frame = 65536
        {
            prompt_lines: [
                "A MediaStream has ceiling ${U64.to_str(ceiling)} bytes (the 256 MiB max) with ${U64.to_str(buffered)} bytes already buffered.",
                "Each new frame is ${U64.to_str(frame)} bytes. How many more whole frames fit before Oversize?",
            ],
            step: "subtract buffered from the ceiling, divide by the frame size, and drop any remainder",
            answer: frames_fit(ceiling, buffered, frame),
        }
    } else if set == 2 and round == 4 {
        track = ["WEBVTT", "", "00:59:58.000 --> 01:00:02.000", "Before midnight", "", "01:00:05.500 --> 01:00:09.000", "After midnight"]
        cues = parse_webvtt(Str.join_with(track, "\n")).cues
        {
            prompt_lines: List.concat(["How many ms of silence sit between the first caption ending and the second caption starting? Mind the hour rollover."], track),
            step: "convert both timestamps (HH:MM:SS.mmm) to ms -- the hour adds 3600000 -- then subtract",
            answer: nth_cue(cues, 1).start_ms - nth_cue(cues, 0).end_ms,
        }
    } else if set == 2 {
        ceiling = 1048576
        buffered = 0
        frame = 65536
        credit = 10
        fit = frames_fit(ceiling, buffered, frame)
        allowed = if credit < fit { credit } else { fit }
        {
            prompt_lines: [
                "A MediaStream has ceiling ${U64.to_str(ceiling)} bytes, ${U64.to_str(buffered)} buffered, frame size ${U64.to_str(frame)} bytes, and credit ${U64.to_str(credit)}.",
                "Each frame costs 1 credit. What is the most bytes you can still push in whole frames?",
            ],
            step: "work out how many frames fit under the ceiling, cap that at the credit, then multiply by the frame size",
            answer: allowed * frame,
        }
    } else if set == 3 and round == 1 {
        track = ["WEBVTT", "", "00:60.000 --> 01:02.000", "Bad seconds", "", "00:03.000 --> 00:02.000", "Bad order", "", "00:01.000 --> 00:02.000", "First kept", "", "00:02.000 --> 00:04.000", "Second kept", "", "00:04.000 --> 00:06.000", "Third kept"]
        {
            prompt_lines: List.concat(["How many captions (cues) survive parsing this track? Invalid timing lines are dropped."], track),
            step: "a timing line only counts when both timestamps are valid clock times and the end is after the start",
            answer: cue_count_of(Str.join_with(track, "\n")),
        }
    } else if set == 3 and round == 2 {
        track = ["WEBVTT", "", "00:12.345 --> 00:20.000", "Blink and miss it"]
        cues = parse_webvtt(Str.join_with(track, "\n")).cues
        {
            prompt_lines: List.concat(["You seek to 17777ms in this track. The caption on screen then ends how many ms later?"], track),
            step: "convert the cue end to ms, then subtract 17777 exactly -- no rounding",
            answer: cue_at_or(cues, 17777).end_ms - 17777,
        }
    } else if set == 3 and round == 3 {
        ceiling = 5000000
        buffered = 123456
        frame = 32768
        {
            prompt_lines: [
                "A MediaStream has ceiling ${U64.to_str(ceiling)} bytes with ${U64.to_str(buffered)} bytes already buffered.",
                "Each new frame is ${U64.to_str(frame)} bytes. How many more whole frames fit before Oversize?",
            ],
            step: "subtract buffered from the ceiling, divide by the frame size, and drop any remainder",
            answer: frames_fit(ceiling, buffered, frame),
        }
    } else if set == 3 and round == 4 {
        track = ["WEBVTT", "", "00:05.000 --> 00:07.777", "Alpha", "", "00:09.001 --> 00:11.000", "Bravo"]
        cues = parse_webvtt(Str.join_with(track, "\n")).cues
        {
            prompt_lines: List.concat(["How many ms of silence sit between the first caption ending and the second caption starting?"], track),
            step: "convert the first cue end and the second cue start to ms, then subtract exactly",
            answer: nth_cue(cues, 1).start_ms - nth_cue(cues, 0).end_ms,
        }
    } else if set == 3 {
        ceiling = 268435456
        buffered = 268335456
        frame = 65536
        credit = 5000
        fit = frames_fit(ceiling, buffered, frame)
        allowed = if credit < fit { credit } else { fit }
        {
            prompt_lines: [
                "A MediaStream has ceiling ${U64.to_str(ceiling)} bytes, ${U64.to_str(buffered)} buffered, frame size ${U64.to_str(frame)} bytes, and credit ${U64.to_str(credit)}.",
                "Each frame costs 1 credit. What is the most bytes you can still push in whole frames?",
            ],
            step: "the remaining headroom is small: work out whole frames that fit, cap at the credit, then multiply by the frame size",
            answer: allowed * frame,
        }
    } else {
        generated_question(set, round)
    }
}

mod_u64 : U64, U64 -> U64
mod_u64 = |n, d| if d == 0 { 0 } else { n - (n / d) * d }

pad2 : U64 -> Str
pad2 = |n| if n < 10 { "0${U64.to_str(n)}" } else { U64.to_str(n) }

pad3 : U64 -> Str
pad3 = |n| if n < 10 { "00${U64.to_str(n)}" } else if n < 100 { "0${U64.to_str(n)}" } else { U64.to_str(n) }

fmt_ts : U64 -> Str
fmt_ts = |ms| "${pad2(ms / 60000)}:${pad2(mod_u64(ms / 1000, 60))}.${pad3(mod_u64(ms, 1000))}"

cue_block : U64, U64, Str -> List(Str)
cue_block = |start_ms, end_ms, text| ["${fmt_ts(start_ms)} --> ${fmt_ts(end_ms)}", text, ""]

build_cue_lines : U64, U64, List(Str) -> List(Str)
build_cue_lines = |idx, count, acc| {
    if idx >= count {
        acc
    } else {
        build_cue_lines(idx + 1, count, List.concat(acc, cue_block(idx * 2000, idx * 2000 + 1500, "Cue ${U64.to_str(idx + 1)}")))
    }
}

# Sets past 3 are generated from the set number: same five skills, fresh
# numbers every set, so next keeps escalating and memorised set-3 answers
# stop working. Every answer is still computed by the parser/ceiling math.
generated_question : U64, U64 -> ChallengeQ
generated_question = |set, round| {
    if round == 1 {
        count = 3 + mod_u64(set, 4)
        track = List.concat(
            ["WEBVTT", "", "NOTE generated set notes", "still a note, not a caption", "", "00:60.000 --> 01:02.000", "Bad seconds", ""],
            build_cue_lines(0, count, []),
        )
        {
            prompt_lines: List.concat(["How many captions (cues) survive parsing this track? NOTE blocks and invalid timing lines are not captions."], track),
            step: "skip the NOTE block and the invalid timing line, then count the valid timing lines",
            answer: cue_count_of(Str.join_with(track, "\n")),
        }
    } else if round == 2 {
        start_ms = 10000 + mod_u64(set, 50) * 1000
        end_ms = start_ms + 4000 + mod_u64(set, 7) * 500
        seek_ms = start_ms + 1234 + mod_u64(set, 100) * 10
        track = List.concat(["WEBVTT", ""], cue_block(start_ms, end_ms, "Generated cue"))
        cues = parse_webvtt(Str.join_with(track, "\n")).cues
        {
            prompt_lines: List.concat(["You seek to ${U64.to_str(seek_ms)}ms in this track. The caption on screen then ends how many ms later?"], track),
            step: "convert the cue end to ms, then subtract the seek position exactly",
            answer: cue_at_or(cues, seek_ms).end_ms - seek_ms,
        }
    } else if round == 3 {
        ceiling = 1048576 + set * 1024
        buffered = mod_u64(set, 13) * 50000 + 12345
        frame = if mod_u64(set, 2) == 0 { 65536 } else { 32768 }
        {
            prompt_lines: [
                "A MediaStream has ceiling ${U64.to_str(ceiling)} bytes with ${U64.to_str(buffered)} bytes already buffered.",
                "Each new frame is ${U64.to_str(frame)} bytes. How many more whole frames fit before Oversize?",
            ],
            step: "subtract buffered from the ceiling, divide by the frame size, and drop any remainder",
            answer: frames_fit(ceiling, buffered, frame),
        }
    } else if round == 4 {
        first_end = 5000 + mod_u64(set, 20) * 250
        gap = 750 + mod_u64(set, 17) * 137
        second_start = first_end + gap
        track = List.concat(
            List.concat(["WEBVTT", ""], cue_block(0, first_end, "Alpha")),
            cue_block(second_start, second_start + 2000, "Bravo"),
        )
        cues = parse_webvtt(Str.join_with(track, "\n")).cues
        {
            prompt_lines: List.concat(["How many ms of silence sit between the first caption ending and the second caption starting?"], track),
            step: "convert the first cue end and the second cue start to ms, then subtract exactly",
            answer: nth_cue(cues, 1).start_ms - nth_cue(cues, 0).end_ms,
        }
    } else {
        ceiling = 524288 + mod_u64(set, 8) * 131072
        buffered = mod_u64(set, 5) * 65536
        frame = 65536
        credit = 2 + mod_u64(set, 9)
        fit = frames_fit(ceiling, buffered, frame)
        allowed = if credit < fit { credit } else { fit }
        {
            prompt_lines: [
                "A MediaStream has ceiling ${U64.to_str(ceiling)} bytes, ${U64.to_str(buffered)} buffered, frame size ${U64.to_str(frame)} bytes, and credit ${U64.to_str(credit)}.",
                "Each frame costs 1 credit. What is the most bytes you can still push in whole frames?",
            ],
            step: "work out how many frames fit under the ceiling, cap that at the credit, then multiply by the frame size",
            answer: allowed * frame,
        }
    }
}

challenge_hint_text : Model -> Str
challenge_hint_text = |model| {
    question = challenge_question(model.challenge_set, model.challenge_round)
    margin = question.answer / 3 + 2
    low = if question.answer > margin { question.answer - margin } else { 0 }
    high = question.answer + margin
    "the answer is between ${U64.to_str(low)} and ${U64.to_str(high)}; first step: ${question.step}."
}

try_points : U64 -> I64
try_points = |tries| match tries {
    3 => 100
    2 => 60
    _ => 30
}

streak_bonus : U64 -> I64
streak_bonus = |streak| match streak {
    0 => 0
    1 => 10
    2 => 20
    3 => 30
    _ => 40
}

challenge_grade : I64 -> Str
challenge_grade = |score| if score >= 500 { "S" } else if score >= 400 { "A" } else if score >= 300 { "B" } else if score >= 200 { "C" } else { "D" }

finish_banner : I64 -> Str
finish_banner = |score| if score >= challenge_goal { "WIN! You reached the ${challenge_goal.to_str()}-point goal!" } else { "LOSE - round 5 finished below the ${challenge_goal.to_str()}-point goal." }

# challenge_set holds the seed's pending offset (0/1/2) while round is 0,
# so the starting set is pending + 1 and banked points are never wiped.
start_challenge : Model -> Model
start_challenge = |model| {
    set = model.challenge_set + 1
    { ..model, steps: model.steps + 1, challenge_active: Bool.True, challenge_set: set, challenge_round: 1, challenge_score: 0, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False, last_msg: "Challenge started! Set ${U64.to_str(set)}: reach ${challenge_goal.to_str()} points in 5 rounds. Round 1/5 is below; answer with answer <n>." }
}

handle_challenge : Model -> Model
handle_challenge = |model| {
    if model.challenge_active {
        notice(model, "Challenge already in progress - round ${U64.to_str(model.challenge_round)}/5. No restart, score and hints stand.")
    } else if challenge_finished(model) {
        handle_next(model)
    } else {
        start_challenge(model)
    }
}

correct_answer : Model -> Model
correct_answer = |model| {
    points = try_points(model.challenge_tries) + streak_bonus(model.challenge_streak)
    score = model.challenge_score + points
    streak = model.challenge_streak + 1
    if model.challenge_round < 5 {
        { ..model, steps: model.steps + 1, challenge_score: score, challenge_streak: streak, challenge_round: model.challenge_round + 1, challenge_tries: 3, challenge_hint_used: Bool.False, last_msg: "Correct! +${points.to_str()} points (score ${score.to_str()}). Round ${U64.to_str(model.challenge_round + 1)}/5 is below." }
    } else {
        { ..model, steps: model.steps + 1, challenge_active: Bool.False, challenge_score: score, challenge_streak: streak, last_msg: "Correct! +${points.to_str()} points. ${finish_banner(score)} Final score ${score.to_str()}, grade ${challenge_grade(score)}. Type next to bank it and start a harder set." }
    }
}

wrong_answer : Model -> Model
wrong_answer = |model| {
    tries = model.challenge_tries - 1
    ans = challenge_question(model.challenge_set, model.challenge_round).answer
    if tries > 0 {
        msg = if tries == 1 { "Wrong. DANGER: last try! One try left in round ${U64.to_str(model.challenge_round)}/5." } else { "Wrong. ${U64.to_str(tries)} tries left in round ${U64.to_str(model.challenge_round)}/5." }
        { ..model, steps: model.steps + 1, challenge_tries: tries, last_msg: msg }
    } else if model.challenge_round < 5 {
        { ..model, steps: model.steps + 1, challenge_round: model.challenge_round + 1, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False, last_msg: "Wrong. Out of tries - the answer was ${U64.to_str(ans)}. Round ${U64.to_str(model.challenge_round + 1)}/5 is below." }
    } else {
        { ..model, steps: model.steps + 1, challenge_active: Bool.False, challenge_tries: 0, challenge_streak: 0, last_msg: "Wrong. Out of tries - the answer was ${U64.to_str(ans)}. ${finish_banner(model.challenge_score)} Final score ${model.challenge_score.to_str()}, grade ${challenge_grade(model.challenge_score)}. Type next to bank it and start a harder set." }
    }
}

is_digit_cmd : Str -> Bool
is_digit_cmd = |cmd| match parse_digits_strict(Str.to_utf8(cmd)) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

handle_answer : Model, List(U8) -> Model
handle_answer = |model, rest_bytes| {
    tokens = split_ws_tokens(rest_bytes)
    parsed = match List.get(tokens, 0) {
        Ok(b) => parse_digits_strict(b)
        Err(_) => Err(BadNum)
    }
    if !model.challenge_active {
        { ..model, steps: model.steps + 1, last_msg: "No challenge round is active. Type challenge to start." }
    } else {
        match parsed {
            Ok(value) => if List.len(tokens) == 1 {
                if value == challenge_question(model.challenge_set, model.challenge_round).answer {
                    correct_answer(model)
                } else {
                    wrong_answer(model)
                }
            } else {
                { ..model, steps: model.steps + 1, last_msg: "Answer with one whole number, like answer <n>. No try used." }
            }
            Err(_) => { ..model, steps: model.steps + 1, last_msg: "Answer with one whole number, like answer <n>. No try used." }
        }
    }
}

handle_hint : Model -> Model
handle_hint = |model| {
    if !model.challenge_active {
        { ..model, steps: model.steps + 1, last_msg: "No hint available - no challenge round is active. Type challenge to start." }
    } else if model.challenge_hint_used {
        { ..model, steps: model.steps + 1, last_msg: "Hint already used this round: ${challenge_hint_text(model)}" }
    } else {
        score = model.challenge_score - 25
        { ..model, steps: model.steps + 1, challenge_score: score, challenge_hint_used: Bool.True, last_msg: "Hint (-25 points, score ${score.to_str()}): ${challenge_hint_text(model)}" }
    }
}

handle_next : Model -> Model
handle_next = |model| {
    if model.challenge_active {
        { ..model, steps: model.steps + 1, last_msg: "Finish this set first - round ${U64.to_str(model.challenge_round)}/5 is still in play." }
    } else if !challenge_finished(model) {
        { ..model, steps: model.steps + 1, last_msg: "No finished challenge to bank. Type challenge to start." }
    } else {
        # A negative set score (hint debt) is settled in the set's grade;
        # banking never takes previously banked points away.
        banked = model.challenge_banked + (if model.challenge_score > 0 { model.challenge_score } else { 0 })
        set = model.challenge_set + 1
        { ..model, steps: model.steps + 1, challenge_active: Bool.True, challenge_set: set, challenge_round: 1, challenge_score: 0, challenge_banked: banked, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False, last_msg: "Banked ${model.challenge_score.to_str()} points (banked total ${banked.to_str()}). Harder set ${U64.to_str(set)}: round 1/5, goal ${challenge_goal.to_str()}." }
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if model.challenge_round == 0 {
        ["Arcade Cue Quest: type challenge for 5 rounds of caption timing and stream-ceiling maths. Goal ${challenge_goal.to_str()} points."]
    } else if model.challenge_active {
        question = challenge_question(model.challenge_set, model.challenge_round)
        base = List.concat(
            ["Challenge set ${U64.to_str(model.challenge_set)} - round ${U64.to_str(model.challenge_round)}/5 - goal ${challenge_goal.to_str()}"],
            question.prompt_lines,
        )
        scored = List.append(base, "Score: ${model.challenge_score.to_str()} | Banked: ${model.challenge_banked.to_str()} | Tries left: ${U64.to_str(model.challenge_tries)} | Streak: ${U64.to_str(model.challenge_streak)}")
        with_danger = if model.challenge_tries == 1 { List.append(scored, "DANGER: last try!") } else { scored }
        with_final = if model.challenge_round == 5 and model.challenge_score < challenge_goal { List.append(with_danger, "DANGER: final round - you need ${(challenge_goal - model.challenge_score).to_str()} more points to win!") } else { with_danger }
        if model.challenge_hint_used { List.append(with_final, "Hint: ${challenge_hint_text(model)}") } else { with_final }
    } else {
        [
            finish_banner(model.challenge_score),
            "Final score: ${model.challenge_score.to_str()} | Banked: ${model.challenge_banked.to_str()} | Grade: ${challenge_grade(model.challenge_score)}",
            "Type next to bank this set and start a harder set.",
        ]
    }
}

# =========================================================================
# Semantic JSON v1 (`view` / `layout`), `stdio_view`, `records`, `snapshot`/`restore`
# =========================================================================

view : Model -> Str
view = |model| render_semantic(model, 120, 40)

layout : Model, U64, U64 -> Str
layout = |model, w, h| render_semantic(model, w, h)

render_semantic : Model, U64, U64 -> Str
render_semantic = |model, _w, _h| {
    cues = parse_webvtt(model.webvtt).cues
    cur_cue = active_cue_at(cues, model.position_ms)

    challenge_buttons = if model.challenge_active {
        if model.challenge_hint_used {
            [Ui.button("help", "Help"), Ui.button("reset", "Reset")]
        } else {
            [Ui.button("hint", "Hint"), Ui.button("help", "Help"), Ui.button("reset", "Reset")]
        }
    } else if challenge_finished(model) {
        [Ui.button("next", "Next"), Ui.button("help", "Help"), Ui.button("reset", "Reset")]
    } else {
        [Ui.button("challenge", "Challenge"), Ui.button("help", "Help"), Ui.button("reset", "Reset")]
    }
    stream_open_buttons = if model.challenge_active { [] } else { [Ui.button("stream_open", "Open Stream")] }
    toolbar = Ui.toolbar(
        "Media Controls",
        List.concat(
            List.concat(
                [
                    Ui.button("play", "Play"),
                    Ui.button("pause", "Pause"),
                    Ui.button(if model.muted { "unmute" } else { "mute" }, if model.muted { "Unmute" } else { "Mute" }),
                    Ui.button(if model.audio_available { "audio absent" } else { "audio present" }, if model.audio_available { "Simulate Audio Absent" } else { "Restore Audio" }),
                ],
                List.concat(stream_open_buttons, [Ui.button("stream_finish", "Finish Stream"), Ui.button("stream_abort", "Abort Stream")]),
            ),
            challenge_buttons,
        ),
    )

    degrade_alerts = if model.degraded_to_captions {
        [Ui.alert("warning", "Audio device absent: degraded cleanly to synchronized WebVTT captions")]
    } else {
        []
    }

    cue_rows = List.map(cues, |c| {
        Ui.row([
            Ui.data_cell("${U64.to_str(c.start_ms)}ms"),
            Ui.data_cell("${U64.to_str(c.end_ms)}ms"),
            Ui.data_cell(U64.to_str(c.timescale)),
            Ui.data_cell(c.text),
        ])
    })
    cue_table = Ui.table_with_caps(
        "WebVTT Captions (text/vtt, timescale=1000)", Ui.default_table_caps,
        List.concat(
            [Ui.row([Ui.header_cell("Start"), Ui.header_cell("End"), Ui.header_cell("Timescale"), Ui.header_cell("Cue Text")])],
            cue_rows,
        ),
    )

    playback_card = Ui.card(
        "Playback - ${model.title}",
        List.concat(
            [
                Ui.text("State: ${if model.playing { "playing" } else { "paused" }} | Position: ${U64.to_str(model.position_ms)}/${U64.to_str(model.duration_ms)}ms | Muted: ${bool_str(model.muted)} | Audio: ${bool_str(model.audio_available)}"),
                Ui.note(if cur_cue == "" { "(no active caption at ${U64.to_str(model.position_ms)}ms)" } else { "Caption: ${cur_cue}" }),
            ],
            List.concat(degrade_alerts, [cue_table]),
        ),
    )

    stream_alerts = if model.stream_error != "" {
        [Ui.alert("error", "MediaStream error: ${model.stream_error}")]
    } else {
        []
    }

    artifact_rows = List.map(model.artifacts, |a| {
        Ui.row([Ui.data_cell(a.id), Ui.data_cell("${U64.to_str(a.size)} B"), Ui.data_cell(U64.to_str(a.frames))])
    })
    artifact_table = Ui.table_with_caps(
        "Persisted Media Artifacts (${U64.to_str(List.len(model.artifacts))})", Ui.default_table_caps,
        List.concat(
            [Ui.row([Ui.header_cell("Artifact ID"), Ui.header_cell("Size"), Ui.header_cell("Frames")])],
            artifact_rows,
        ),
    )

    stream_card = Ui.card(
        "MediaStream Ceiling Guard (max 256 MiB / 64 KiB frame)",
        List.concat(
            [
                Ui.text("Stream #${U64.to_str(model.stream_id)} [${model.stream_state}] | Buffered: ${U64.to_str(model.stream_buffered)} / ${U64.to_str(model.stream_ceiling)} B | Credit: ${U64.to_str(model.stream_credit)} | Frames: ${U64.to_str(model.stream_frames)}"),
            ],
            List.concat(stream_alerts, [artifact_table]),
        ),
    )

    challenge_card = Ui.card(
        "Arcade Cue Quest",
        List.concat(
            [Ui.text(button_row(model)), Ui.text(hud_line(model))],
            List.map(challenge_lines(model), |line| Ui.text(line)),
        ),
    )

    status = Ui.status_bar_text("Media Status", model.last_msg)

    root = Ui.document([
        Ui.page("Media Viewer - ${model.title}", [toolbar, playback_card, stream_card, challenge_card, status]),
    ])

    challenge_actions = if model.challenge_active {
        if model.challenge_hint_used {
            [Ui.action("help", "help", "Help"), Ui.action("reset", "reset", "Reset")]
        } else {
            [Ui.action("hint", "hint", "Challenge Hint (-25)"), Ui.action("help", "help", "Help"), Ui.action("reset", "reset", "Reset")]
        }
    } else if challenge_finished(model) {
        [Ui.action("next", "next", "Bank Score, Harder Set"), Ui.action("help", "help", "Help"), Ui.action("reset", "reset", "Reset")]
    } else {
        [Ui.action("challenge", "challenge", "Start Cue Quest Challenge"), Ui.action("help", "help", "Help"), Ui.action("reset", "reset", "Reset")]
    }
    stream_open_actions = if model.challenge_active { [] } else { [Ui.action("stream_open", "stream_open", "Open Media Stream")] }
    actions = List.concat(
        List.concat(
            [
                Ui.action("play", "play", "Play"),
                Ui.action("pause", "pause", "Pause"),
            ],
            List.concat(stream_open_actions, [Ui.action("audio_absent", "audio absent", "Degrade to Captions")]),
        ),
        challenge_actions,
    )

    Ui.render_json(Ui.doc("Media Viewer - ${model.title}", root, actions))
}

stdio_view : Model -> Str
stdio_view = |model| {
    cues = parse_webvtt(model.webvtt).cues
    cur_cue = active_cue_at(cues, model.position_ms)
    lines = List.concat(
        [
            button_row(model),
            hud_line(model),
            "MEDIA_VIEWER title=${model.title} playing=${bool_str(model.playing)} pos=${U64.to_str(model.position_ms)}/${U64.to_str(model.duration_ms)}ms muted=${bool_str(model.muted)}",
            "AUDIO available=${bool_str(model.audio_available)} degraded_to_captions=${bool_str(model.degraded_to_captions)} cues=${U64.to_str(List.len(cues))} timescale=1000",
            "CAPTION: ${if cur_cue == "" { "(none)" } else { cur_cue }}",
            "STREAM id=${U64.to_str(model.stream_id)} state=${model.stream_state} buffered=${U64.to_str(model.stream_buffered)}/${U64.to_str(model.stream_ceiling)} credit=${U64.to_str(model.stream_credit)} err=${if model.stream_error == "" { "none" } else { model.stream_error }} artifacts=${U64.to_str(List.len(model.artifacts))}",
        ],
        List.append(challenge_lines(model), model.last_msg),
    )
    Line.format_lines(lines)
}

records : Model -> Str
records = |model| {
    cues = parse_webvtt(model.webvtt).cues
    cur_cue = active_cue_at(cues, model.position_ms)

    cues_json = List.map(cues, |c| {
        RocJson.Object([
            { key: "start_ms", value: RocJson.Number(U64.to_str(c.start_ms)) },
            { key: "end_ms", value: RocJson.Number(U64.to_str(c.end_ms)) },
            { key: "timescale", value: RocJson.Number(U64.to_str(c.timescale)) },
            { key: "text", value: RocJson.String(c.text) },
        ])
    })

    arts_json = List.map(model.artifacts, |a| {
        RocJson.Object([
            { key: "id", value: RocJson.String(a.id) },
            { key: "size", value: RocJson.Number(U64.to_str(a.size)) },
            { key: "frames", value: RocJson.Number(U64.to_str(a.frames)) },
        ])
    })

    challenge_obj = RocJson.Object([
        { key: "active", value: RocJson.Bool(model.challenge_active) },
        { key: "set", value: RocJson.Number(U64.to_str(model.challenge_set)) },
        { key: "round", value: RocJson.Number(U64.to_str(model.challenge_round)) },
        { key: "score", value: RocJson.Number(model.challenge_score.to_str()) },
        { key: "banked", value: RocJson.Number(model.challenge_banked.to_str()) },
        { key: "tries", value: RocJson.Number(U64.to_str(model.challenge_tries)) },
        { key: "streak", value: RocJson.Number(U64.to_str(model.challenge_streak)) },
        { key: "hint_used", value: RocJson.Bool(model.challenge_hint_used) },
        { key: "goal", value: RocJson.Number(challenge_goal.to_str()) },
    ])

    stream_obj = RocJson.Object([
        { key: "id", value: RocJson.Number(U64.to_str(model.stream_id)) },
        { key: "state", value: RocJson.String(model.stream_state) },
        { key: "ceiling_bytes", value: RocJson.Number(U64.to_str(model.stream_ceiling)) },
        { key: "max_frame_bytes", value: RocJson.Number(U64.to_str(max_frame_bytes)) },
        { key: "credit", value: RocJson.Number(U64.to_str(model.stream_credit)) },
        { key: "buffered_bytes", value: RocJson.Number(U64.to_str(model.stream_buffered)) },
        { key: "frames", value: RocJson.Number(U64.to_str(model.stream_frames)) },
        { key: "error", value: RocJson.String(model.stream_error) },
    ])

    RocJson.encode_or(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("media-viewer") },
            { key: "title", value: RocJson.String(model.title) },
            { key: "playing", value: RocJson.Bool(model.playing) },
            { key: "position_ms", value: RocJson.Number(U64.to_str(model.position_ms)) },
            { key: "duration_ms", value: RocJson.Number(U64.to_str(model.duration_ms)) },
            { key: "muted", value: RocJson.Bool(model.muted) },
            { key: "audio_available", value: RocJson.Bool(model.audio_available) },
            { key: "degraded_to_captions", value: RocJson.Bool(model.degraded_to_captions) },
            { key: "captions_format", value: RocJson.String("text/vtt") },
            { key: "active_cue", value: RocJson.String(cur_cue) },
            { key: "cue_count", value: RocJson.Number(U64.to_str(List.len(cues))) },
            { key: "cues", value: RocJson.Array(cues_json) },
            { key: "stream", value: stream_obj },
            { key: "artifact_count", value: RocJson.Number(U64.to_str(List.len(model.artifacts))) },
            { key: "artifacts", value: RocJson.Array(arts_json) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "challenge", value: challenge_obj },
        ]),
    "{}")
}

snapshot : Model -> Str
snapshot = |model| {
    arts_json = List.map(model.artifacts, |a| {
        RocJson.Object([
            { key: "id", value: RocJson.String(a.id) },
            { key: "size", value: RocJson.Number(U64.to_str(a.size)) },
            { key: "frames", value: RocJson.Number(U64.to_str(a.frames)) },
        ])
    })

    RocJson.encode_or(
        RocJson.Object([
            { key: "v", value: RocJson.Number("1") },
            { key: "title", value: RocJson.String(model.title) },
            { key: "playing", value: RocJson.Bool(model.playing) },
            { key: "position_ms", value: RocJson.Number(U64.to_str(model.position_ms)) },
            { key: "duration_ms", value: RocJson.Number(U64.to_str(model.duration_ms)) },
            { key: "muted", value: RocJson.Bool(model.muted) },
            { key: "audio_available", value: RocJson.Bool(model.audio_available) },
            { key: "degraded_to_captions", value: RocJson.Bool(model.degraded_to_captions) },
            { key: "webvtt", value: RocJson.String(model.webvtt) },
            { key: "stream_id", value: RocJson.Number(U64.to_str(model.stream_id)) },
            { key: "stream_state", value: RocJson.String(model.stream_state) },
            { key: "stream_ceiling", value: RocJson.Number(U64.to_str(model.stream_ceiling)) },
            { key: "stream_credit", value: RocJson.Number(U64.to_str(model.stream_credit)) },
            { key: "stream_buffered", value: RocJson.Number(U64.to_str(model.stream_buffered)) },
            { key: "stream_frames", value: RocJson.Number(U64.to_str(model.stream_frames)) },
            { key: "stream_error", value: RocJson.String(model.stream_error) },
            { key: "artifacts", value: RocJson.Array(arts_json) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "challenge_active", value: RocJson.Bool(model.challenge_active) },
            { key: "challenge_set", value: RocJson.Number(U64.to_str(model.challenge_set)) },
            { key: "challenge_round", value: RocJson.Number(U64.to_str(model.challenge_round)) },
            { key: "challenge_score", value: RocJson.Number(model.challenge_score.to_str()) },
            { key: "challenge_banked", value: RocJson.Number(model.challenge_banked.to_str()) },
            { key: "challenge_tries", value: RocJson.Number(U64.to_str(model.challenge_tries)) },
            { key: "challenge_streak", value: RocJson.Number(U64.to_str(model.challenge_streak)) },
            { key: "challenge_hint_used", value: RocJson.Bool(model.challenge_hint_used) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
        ]),
    "{}")
}

# Reachable-state validation: a snapshot is only honoured in shapes the
# game/tool can actually reach. Forged scores/banked totals, impossible
# round/tries/streak combinations, buffered past the ceiling, and
# oversize artifacts are dropped back to idle/sanitised state instead of
# minting a WIN, grade S, or banked points. Legacy v1 snapshots without
# the additive challenge keys still restore with the game idle, and the
# snapshot byte format is unchanged.
max_score_for_completed : U64 -> I64
max_score_for_completed = |completed| match completed {
    0 => 0
    1 => 100
    2 => 210
    3 => 330
    4 => 460
    _ => 600
}

challenge_state_sane : U64, U64, Bool, U64, U64, Bool, I64, I64 -> Bool
challenge_state_sane = |set, round, active, tries, streak, hint_used, score, banked| {
    if round == 0 {
        # Not started: challenge_set is the seed pending offset.
        !active and set <= 2 and score == 0 and banked == 0 and tries == 3 and streak == 0 and !hint_used
    } else if set >= 1 and set <= 9999 and round <= 5 {
        completed = if active { round - 1 } else { 5 }
        completed_i = parse_i64_or(U64.to_str(completed), 0)
        prior_sets_i = parse_i64_or(U64.to_str(set - 1), 0)
        min_score = if active {
            0 - 25 * completed_i - (if hint_used { 25 } else { 0 })
        } else {
            -125
        }
        shape_ok = if active {
            tries >= 1 and tries <= 3
        } else {
            round == 5 and ((tries == 0 and streak == 0) or (tries >= 1 and streak >= 1))
        }
        shape_ok
        and streak <= completed
        and score >= min_score
        and score <= max_score_for_completed(completed)
        and banked >= 0 - 125 * prior_sets_i
        and banked <= 600 * prior_sets_i
    } else {
        Bool.False
    }
}

stream_state_sane : Str, U64, U64, U64, List(Artifact) -> Bool
stream_state_sane = |state, ceiling, buffered, frames, artifacts| {
    state_ok = state == "idle" or state == "open" or state == "finished" or state == "aborted"
    artifacts_ok = List.fold(artifacts, Bool.True, |ok, a| ok and a.size <= max_media_bytes and (if a.size == 0 { a.frames == 0 } else { a.frames >= 1 and a.frames <= a.size }))
    state_ok
    and ceiling >= 1 and ceiling <= max_media_bytes
    and buffered <= ceiling
    and (if buffered == 0 { frames == 0 } else { frames >= 1 and frames <= buffered })
    and artifacts_ok
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(obj) => {
            ver = json_u64_or(obj, "v", 0)
            vtt = RocJson.get_string_or(obj, "webvtt", "")
            if ver != 1 or vtt == "" or !parse_webvtt(vtt).valid {
                init(0)
            } else {
                # Duration never changes in the tool; a forged one is
                # normalised rather than honoured.
                dur = 10000
                raw_pos = json_u64_or(obj, "position_ms", 0)
                pos = if raw_pos > dur { dur } else { raw_pos }
                raw_ceil = json_u64_or(obj, "stream_ceiling", max_media_bytes)
                ceil = if raw_ceil == 0 or raw_ceil > max_media_bytes { max_media_bytes } else { raw_ceil }
                audio = RocJson.get_bool_or(obj, "audio_available", Bool.True)
                raw_state = RocJson.get_string_or(obj, "stream_state", "idle")
                raw_buffered = json_u64_or(obj, "stream_buffered", 0)
                raw_frames = json_u64_or(obj, "stream_frames", 0)
                raw_artifacts = decode_artifacts(obj)
                stream_sane = stream_state_sane(raw_state, ceil, raw_buffered, raw_frames, raw_artifacts)
                raw_error = RocJson.get_string_or(obj, "stream_error", "")
                error_ok = raw_error == "" or raw_error == "FrameTooLarge" or raw_error == "Oversize" or raw_error == "NoCredit" or raw_error == "StreamNotOpen"
                # Additive arcade keys: legacy v1 snapshots have none of
                # these and restore with the challenge idle (set 0).
                ch_set = json_u64_or(obj, "challenge_set", 0)
                ch_round = json_u64_or(obj, "challenge_round", 0)
                ch_tries = json_u64_or(obj, "challenge_tries", 3)
                ch_streak = json_u64_or(obj, "challenge_streak", 0)
                ch_active = RocJson.get_bool_or(obj, "challenge_active", Bool.False)
                ch_hint = RocJson.get_bool_or(obj, "challenge_hint_used", Bool.False)
                ch_score = json_i64_or(obj, "challenge_score", 0)
                ch_banked = json_i64_or(obj, "challenge_banked", 0)
                ch_sane = challenge_state_sane(ch_set, ch_round, ch_active, ch_tries, ch_streak, ch_hint, ch_score, ch_banked)
                {
                    title: RocJson.get_string_or(obj, "title", "demo-clip.webm"),
                    playing: RocJson.get_bool_or(obj, "playing", Bool.False),
                    position_ms: pos,
                    duration_ms: dur,
                    muted: RocJson.get_bool_or(obj, "muted", Bool.False),
                    audio_available: audio,
                    degraded_to_captions: !audio,
                    webvtt: vtt,
                    stream_id: json_u64_or(obj, "stream_id", 0),
                    stream_state: if stream_sane { raw_state } else { "idle" },
                    stream_ceiling: ceil,
                    stream_credit: json_u64_or(obj, "stream_credit", 5000),
                    stream_buffered: if stream_sane { raw_buffered } else { 0 },
                    stream_frames: if stream_sane { raw_frames } else { 0 },
                    stream_error: if error_ok { raw_error } else { "" },
                    artifacts: if stream_sane { raw_artifacts } else { [] },
                    steps: json_u64_or(obj, "steps", 0),
                    challenge_active: ch_sane and ch_active,
                    challenge_set: if ch_sane { ch_set } else { 0 },
                    challenge_round: if ch_sane { ch_round } else { 0 },
                    challenge_score: if ch_sane { ch_score } else { 0 },
                    challenge_banked: if ch_sane { ch_banked } else { 0 },
                    challenge_tries: if ch_sane { ch_tries } else { 3 },
                    challenge_streak: if ch_sane { ch_streak } else { 0 },
                    challenge_hint_used: ch_sane and ch_hint,
                    last_msg: RocJson.get_string_or(obj, "last_msg", "RESTORED"),
                }
            }
        }
    }
}

decode_artifacts : RocJson -> List(Artifact)
decode_artifacts = |obj| match RocJson.get(obj, "artifacts") {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => List.map(items, |it| {
            id: RocJson.get_string_or(it, "id", "artifact_0"),
            size: json_u64_or(it, "size", 0),
            frames: json_u64_or(it, "frames", 0),
        })
        Err(_) => []
    }
    Err(_) => []
}

# =========================================================================
# Wasm32-Safe Byte, Parsing & JSON Helpers
# =========================================================================

bool_str : Bool -> Str
bool_str = |b| if b { "true" } else { "false" }

split_raw_command : Str -> { cmd : Str, rest_bytes : List(U8) }
split_raw_command = |raw| {
    bytes = Str.to_utf8(raw)
    len = List.len(bytes)
    start = skip_ascii_ws(bytes, 0, len)
    if start >= len {
        { cmd: "", rest_bytes: [] }
    } else {
        end_cmd = find_ascii_ws(bytes, start, len)
        cmd_raw = List.sublist(bytes, { start: start, len: end_cmd - start })
        cmd_clean = if List.len(cmd_raw) > 0 and byte_at(cmd_raw, 0) == 47 {
            List.sublist(cmd_raw, { start: 1, len: List.len(cmd_raw) - 1 })
        } else {
            cmd_raw
        }
        cmd = RocText.text_of(RocText.lowercase_bytes(cmd_clean))
        rest_start = if end_cmd < len and (byte_at(bytes, end_cmd) == 32 or byte_at(bytes, end_cmd) == 9) {
            end_cmd + 1
        } else {
            end_cmd
        }
        rest = if rest_start >= len {
            []
        } else {
            List.sublist(bytes, { start: rest_start, len: len - rest_start })
        }
        { cmd: cmd, rest_bytes: rest }
    }
}

split_ws_tokens : List(U8) -> List(List(U8))
split_ws_tokens = |bytes| split_ws_loop(bytes, 0, List.len(bytes), [])

split_ws_loop : List(U8), U64, U64, List(List(U8)) -> List(List(U8))
split_ws_loop = |bytes, idx, len, acc| {
    start = skip_ascii_ws(bytes, idx, len)
    if start >= len {
        acc
    } else {
        end = find_ascii_ws(bytes, start, len)
        tok = List.sublist(bytes, { start: start, len: end - start })
        split_ws_loop(bytes, end, len, List.append(acc, tok))
    }
}

split_char_bytes : List(U8), U8 -> List(List(U8))
split_char_bytes = |bytes, delim| split_char_loop(bytes, delim, 0, List.len(bytes), [], [])

split_char_loop : List(U8), U8, U64, U64, List(U8), List(List(U8)) -> List(List(U8))
split_char_loop = |bytes, delim, idx, len, cur, acc| {
    if idx >= len {
        List.append(acc, cur)
    } else {
        b = byte_at(bytes, idx)
        if b == delim {
            split_char_loop(bytes, delim, idx + 1, len, [], List.append(acc, cur))
        } else {
            split_char_loop(bytes, delim, idx + 1, len, List.append(cur, b), acc)
        }
    }
}

unescape_newlines_bytes : List(U8) -> List(U8)
unescape_newlines_bytes = |bytes| unescape_nl_loop(bytes, 0, List.len(bytes), [])

unescape_nl_loop : List(U8), U64, U64, List(U8) -> List(U8)
unescape_nl_loop = |bytes, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        b = byte_at(bytes, idx)
        if b == 92 and idx + 1 < len and byte_at(bytes, idx + 1) == 110 {
            unescape_nl_loop(bytes, idx + 2, len, List.append(acc, 10.U8))
        } else {
            unescape_nl_loop(bytes, idx + 1, len, List.append(acc, b))
        }
    }
}

bytes_match_prefix : List(U8), List(U8) -> Bool
bytes_match_prefix = |hay, prefix| {
    plen = List.len(prefix)
    List.len(hay) >= plen and bytes_match_at(hay, prefix, 0, 0, plen)
}

find_bytes_from : List(U8), List(U8), U64 -> Try(U64, [NotFound])
find_bytes_from = |hay, needle, pos| {
    hlen = List.len(hay)
    nlen = List.len(needle)
    if nlen == 0 or pos + nlen > hlen {
        Err(NotFound)
    } else if bytes_match_at(hay, needle, pos, 0, nlen) {
        Ok(pos)
    } else {
        find_bytes_from(hay, needle, pos + 1)
    }
}

bytes_match_at : List(U8), List(U8), U64, U64, U64 -> Bool
bytes_match_at = |hay, needle, pos, i, nlen| {
    if i >= nlen {
        Bool.True
    } else if byte_at(hay, pos + i) == byte_at(needle, i) {
        bytes_match_at(hay, needle, pos, i + 1, nlen)
    } else {
        Bool.False
    }
}

find_byte_pos : List(U8), U8, U64, U64 -> U64
find_byte_pos = |bytes, needle, idx, len| {
    if idx >= len {
        len
    } else if byte_at(bytes, idx) == needle {
        idx
    } else {
        find_byte_pos(bytes, needle, idx + 1, len)
    }
}

skip_ascii_ws : List(U8), U64, U64 -> U64
skip_ascii_ws = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 {
            skip_ascii_ws(bytes, idx + 1, len)
        } else {
            idx
        }
    }
}

find_ascii_ws : List(U8), U64, U64 -> U64
find_ascii_ws = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 {
            idx
        } else {
            find_ascii_ws(bytes, idx + 1, len)
        }
    }
}

trim_ascii_ws : List(U8) -> List(U8)
trim_ascii_ws = |bytes| {
    len = List.len(bytes)
    start = skip_ascii_ws(bytes, 0, len)
    end = trim_end_ws(bytes, len)
    if start >= end {
        []
    } else {
        List.sublist(bytes, { start: start, len: end - start })
    }
}

trim_end_ws : List(U8), U64 -> U64
trim_end_ws = |bytes, end| {
    if end == 0 {
        0
    } else {
        b = byte_at(bytes, end - 1)
        if b == 32 or b == 9 or b == 10 or b == 13 {
            trim_end_ws(bytes, end - 1)
        } else {
            end
        }
    }
}

trim_end_crlf_bytes : List(U8) -> List(U8)
trim_end_crlf_bytes = |bytes| {
    end = trim_end_crlf(bytes, List.len(bytes))
    List.sublist(bytes, { start: 0, len: end })
}

trim_end_crlf : List(U8), U64 -> U64
trim_end_crlf = |bytes, end| {
    if end == 0 {
        0
    } else {
        b = byte_at(bytes, end - 1)
        if b == 10 or b == 13 {
            trim_end_crlf(bytes, end - 1)
        } else {
            end
        }
    }
}

lowercase_ascii : Str -> Str
lowercase_ascii = |s| RocText.text_of(RocText.lowercase_bytes(Str.to_utf8(s)))

parse_digits_strict : List(U8) -> Try(U64, [BadNum])
parse_digits_strict = |bytes| {
    len = List.len(bytes)
    if len == 0 {
        Err(BadNum)
    } else {
        parse_digits_loop(bytes, 0, len, 0)
    }
}

parse_digits_loop : List(U8), U64, U64, U64 -> Try(U64, [BadNum])
parse_digits_loop = |bytes, idx, len, acc| {
    if idx >= len {
        Ok(acc)
    } else {
        b = byte_at(bytes, idx)
        if b >= 48 and b <= 57 {
            if acc > 1000000000000000000 {
                Err(BadNum)
            } else {
                parse_digits_loop(bytes, idx + 1, len, acc * 10 + (b - 48).to_u64())
            }
        } else {
            Err(BadNum)
        }
    }
}

parse_u64_or : Str, U64 -> U64
parse_u64_or = |s, fallback| {
    match parse_digits_strict(Str.to_utf8(s)) {
        Ok(n) => n
        Err(_) => fallback
    }
}

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => parse_u64_or(s, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
}

digit_i64 : U8 -> I64
digit_i64 = |b| match b {
    48 => 0
    49 => 1
    50 => 2
    51 => 3
    52 => 4
    53 => 5
    54 => 6
    55 => 7
    56 => 8
    _ => 9
}

parse_i64_or : Str, I64 -> I64
parse_i64_or = |text, fallback| {
    bytes = Str.to_utf8(text)
    negative = List.len(bytes) > 0 and byte_at(bytes, 0) == 45
    digits = if negative { List.drop_first(bytes, 1) } else { bytes }
    parsed = List.fold(digits, { value: 0, ok: Bool.True }, |acc, b| if b >= 48 and b <= 57 { if acc.value > 999999999 { acc } else { { value: acc.value * 10 + digit_i64(b), ok: acc.ok } } } else { { value: acc.value, ok: Bool.False } })
    if parsed.ok and !List.is_empty(digits) {
        if negative { 0 - parsed.value } else { parsed.value }
    } else {
        fallback
    }
}

json_i64_or : RocJson, Str, I64 -> I64
json_i64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(text) => parse_i64_or(text, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
}

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0.U8

# =========================================================================
# Inline Expect Tests
# =========================================================================

# Default playback state, Semantic JSON v1, WebVTT default cues, zero ESC in stdio
expect {
    m0 = init(0)
    parsed = parse_webvtt(m0.webvtt)
    v = view(m0)
    sv = stdio_view(m0)
    parsed.valid
    and List.len(parsed.cues) == 2
    and Str.contains(v, "\"kind\":\"semantic\"")
    and !Line.has_escape(sv)
    and wants(m0) == "{}"
}

# Play, pause, seek, mute, unmute, and WebVTT active cue lookup at timescale 1000
expect {
    m0 = init(0)
    m1 = update(m0, 1, "play")
    m2 = update(m1, 1, "seek 2500")
    m3 = update(m2, 1, "mute")
    m4 = update(m3, 1, "unmute")
    m5 = update(m4, 1, "pause")
    cues = parse_webvtt(m0.webvtt).cues
    c0 = active_cue_at(cues, 500)
    c1 = active_cue_at(cues, 2500)
    c_none = active_cue_at(cues, 8000)
    m1.playing
    and !m5.playing
    and m2.position_ms == 2500
    and m3.muted
    and !m4.muted
    and c0 == "Welcome to the ID multiplatform media viewer."
    and c1 == "WebVTT captions remain synchronized at millisecond ticks."
    and c_none == ""
    and Str.contains(records(m2), "\"timescale\":1000")
}

# Custom WebVTT parsing (including MM:SS.mmm and escaped newlines)
expect {
    m0 = init(0)
    m1 = update(m0, 1, "parse_vtt WEBVTT\\n\\n00:01.500 --> 00:03.250\\nCustom caption cue")
    m2 = update(m1, 1, "seek 2000")
    parsed = parse_webvtt(m1.webvtt)
    parsed.valid
    and List.len(parsed.cues) == 1
    and active_cue_at(parsed.cues, 2000) == "Custom caption cue"
    and Str.contains(records(m2), "\"active_cue\":\"Custom caption cue\"")
}

# Audio absent degrades cleanly to captions while preserving WebVTT cues
expect {
    m0 = init(0)
    m_abs = update(m0, 1, "audio absent")
    m_pres = update(m_abs, 1, "audio present")
    !m_abs.audio_available
    and m_abs.degraded_to_captions
    and List.len(parse_webvtt(m_abs.webvtt).cues) == 2
    and Str.contains(records(m_abs), "\"audio_available\":false")
    and Str.contains(records(m_abs), "\"degraded_to_captions\":true")
    and m_pres.audio_available
    and !m_pres.degraded_to_captions
}

# MediaStream Edge Case #9: FrameTooLarge (>64 KiB), exact 256 MiB ceiling, +1B Oversize, abort zero partial artifact
expect {
    m0 = update(init(0), 1, "stream_open 268435456 5000")

    # 1. Frame > 65536 rejected with FrameTooLarge, credit unchanged (5000), 0 growth
    m_ftl = update(m0, 1, "stream_push 65537")

    # 2. Fill to exact 268435456 bytes (4095 * 65536 + 65536)
    m_fill = update(m_ftl, 1, "stream_push 65536 4095")
    m_exact = update(m_fill, 1, "stream_push 65536")

    # 3. Push +1 byte past 256 MiB -> Oversize BEFORE finish, credit unchanged, 0 growth
    m_over = update(m_exact, 1, "stream_push 1")

    # 4. Abort stream -> clears buffer to 0, ZERO partial artifact persisted
    m_abort = update(m_over, 1, "stream_abort")

    m_ftl.stream_error == "FrameTooLarge"
    and m_ftl.stream_credit == 5000
    and m_ftl.stream_buffered == 0
    and m_exact.stream_error == ""
    and m_exact.stream_buffered == 268435456
    and m_exact.stream_credit == 904
    and m_over.stream_error == "Oversize"
    and m_over.stream_buffered == 268435456
    and m_over.stream_credit == 904
    and m_abort.stream_buffered == 0
    and List.is_empty(m_abort.artifacts)
}

# MediaStream finish persists finalized artifact record with exact size
expect {
    m0 = update(init(0), 1, "stream_open 268435456 10")
    m1 = update(m0, 1, "stream_push 1024")
    m2 = update(m1, 1, "stream_push 2048")
    m3 = update(m2, 1, "stream_finish")
    List.len(m3.artifacts) == 1
    and (List.get(m3.artifacts, 0) ?? { id: "", size: 0, frames: 0 }).size == 3072
    and Str.contains(records(m3), "\"size\":3072")
}

# Snapshot / restore round-trip and total malformed restore
expect {
    m1 = update(update(update(update(init(0), 1, "play"), 1, "seek 2500"), 1, "audio absent"), 1, "stream_open 1048576 20")
    m2 = update(update(m1, 1, "stream_push 4096"), 1, "stream_finish")
    rt = restore(snapshot(m2))
    bad = restore("<<<malformed-not-json-\u(00)-snapshot>>>")
    snapshot(rt) == snapshot(m2)
    and view(rt) == view(m2)
    and records(rt) == records(m2)
    and !bad.playing
    and bad.position_ms == 0
    and List.is_empty(bad.artifacts)
}

expect {
    imported = update(init(0), 1, "parse_vtt \u(feff)WEBVTT caption export\\n\\n00:01.000 --> 00:03.000\\nBOM caption")
    rejected = update(imported, 1, "parse_vtt WEBVTTjunk\\n\\n00:01.000 --> 00:03.000\\nWrong track")
    sought = update(rejected, 1, "seek 2000")
    List.len(parse_webvtt(imported.webvtt).cues) == 1
    and rejected.last_msg == "ERROR invalid_vtt"
    and rejected.webvtt == imported.webvtt
    and Str.contains(records(sought), "\"active_cue\":\"BOM caption\"")
}

expect {
    mixed = update(init(0), 1, "parse_vtt WEBVTT\\n\\n00:60.000 --> 01:02.000\\nBad seconds\\n\\n0:01.000 --> 00:02.000\\nBad width\\n\\n00:03.000 --> 00:02.000\\nBad order\\n\\n00:01.000 --> 00:02.000\\nFirst kept cue\\n\\n01:00:01.000 --> 01:00:03.000\\nHour kept cue")
    cues = parse_webvtt(mixed.webvtt).cues
    sought = update(mixed, 1, "seek 1000")
    List.len(cues) == 2
    and Str.contains(records(sought), "\"active_cue\":\"First kept cue\"")
    and active_cue_at(cues, 3602000) == "Hour kept cue"
    and active_cue_at(cues, 3603000) == ""
}

expect {
    imported = update(init(0), 1, "parse_vtt WEBVTT\\n\\nNOTE reviewer text\\n   \\n00:01.000 --> 00:03.000\\nNot a caption\\n\\nNOTE-identifier\\n00:04.000 --> 00:06.000\\nNOTE is caption text here\\n\\nNOTE\\n00:07.000 --> 00:09.000\\nTrailing comment")
    cues = parse_webvtt(imported.webvtt).cues
    comment_time = update(imported, 1, "seek 2000")
    real_time = update(imported, 1, "seek 5000")
    trailing_time = update(imported, 1, "seek 8000")
    List.len(cues) == 1
    and Str.contains(records(comment_time), "\"active_cue\":\"\"")
    and Str.contains(records(real_time), "\"active_cue\":\"NOTE is caption text here\"")
    and Str.contains(records(trailing_time), "\"active_cue\":\"\"")
    and records(restore(snapshot(real_time))) == records(real_time)
}

# Challenge oracle: every set's answers, worked by hand from the tracks and
# stream numbers in the prompts (cue counts, ms-to-cue-end, frames that
# fit, cue gaps, credit-capped bytes). Sets 1-3 are the legacy tracks;
# set 4+ are generated from the set number (set 4: 3 cues, cue ending
# 20000 sought at 15274, (1052672-212345)/65536 = 12 frames, 1298ms gap,
# credit 6 x 65536 bytes), so later sets never repeat set 3.
expect {
    challenge_question(1, 1).answer == 3
    and challenge_question(1, 2).answer == 1500
    and challenge_question(1, 3).answer == 15
    and challenge_question(1, 4).answer == 2250
    and challenge_question(1, 5).answer == 12500
    and challenge_question(2, 1).answer == 4
    and challenge_question(2, 2).answer == 5250
    and challenge_question(2, 3).answer == 1044
    and challenge_question(2, 4).answer == 3500
    and challenge_question(2, 5).answer == 655360
    and challenge_question(3, 1).answer == 3
    and challenge_question(3, 2).answer == 2223
    and challenge_question(3, 3).answer == 148
    and challenge_question(3, 4).answer == 1224
    and challenge_question(3, 5).answer == 65536
    and challenge_question(4, 1).answer == 3
    and challenge_question(4, 2).answer == 4726
    and challenge_question(4, 3).answer == 12
    and challenge_question(4, 4).answer == 1298
    and challenge_question(4, 5).answer == 393216
    and challenge_question(5, 1).answer == 4
    and challenge_question(9, 1).answer == 4
}

# Challenge oracle: state-aware verbatim Buttons row and goal/score/round
# HUD are in the semantic view and stdio; help lists the arcade commands;
# reset rewinds playback but keeps the live challenge; a bare number
# answers a live round; again banks a finished set like next.
expect {
    m0 = init(0)
    c1 = update(m0, 1, "challenge")
    bare = update(c1, 1, "3")
    helped = update(c1, 1, "help")
    idle_answer = update(m0, 1, "answer 3")
    busy_next = update(c1, 1, "next")
    Str.contains(view(m0), "Buttons: [challenge] [help] [reset]")
    and Str.contains(stdio_view(m0), "Buttons: [challenge] [help] [reset]")
    and Str.contains(stdio_view(c1), "Buttons: [hint] [help] [reset]")
    and !Str.contains(stdio_view(c1), "[next]")
    and !Str.contains(stdio_view(c1), "[challenge]")
    and Str.contains(stdio_view(m0), "Goal: 300")
    and Str.contains(stdio_view(c1), "Round: 1/5")
    and Str.contains(helped.last_msg, "challenge starts 5 rounds")
    and update(c1, 1, "reset").challenge_active and update(c1, 1, "reset").challenge_round == 1
    and bare.challenge_round == 2 and bare.challenge_score == 100
    and Str.contains(idle_answer.last_msg, "No challenge round is active")
    and Str.contains(busy_next.last_msg, "Finish this set first")
    and !Line.has_escape(stdio_view(c1))
}

# Challenge oracle: set 1 played perfectly (3 cues, 1500ms, 15 frames,
# 2250ms gap, 12500ms) scores 100+110+120+130+140 = 600 with the streak
# bonus, WIN banner, grade S; next banks 600 and starts harder set 2.
# Playback tool state survives the whole game untouched.
expect {
    m0 = update(update(init(0), 1, "play"), 1, "seek 2500")
    c1 = update(m0, 1, "challenge")
    c2 = update(c1, 1, "answer 3")
    c3 = update(c2, 1, "answer 1500")
    c4 = update(c3, 1, "answer 15")
    c5 = update(c4, 1, "answer 2250")
    c6 = update(c5, 1, "answer 12500")
    n1 = update(c6, 1, "next")
    c1.challenge_active and c1.challenge_round == 1
    and c2.challenge_score == 100 and c3.challenge_score == 210
    and c4.challenge_score == 330 and c5.challenge_score == 460
    and c6.challenge_score == 600 and !c6.challenge_active
    and c6.playing and c6.position_ms == 2500
    and Str.contains(stdio_view(c6), "WIN")
    and Str.contains(stdio_view(c6), "Grade: S")
    and Str.contains(records(c6), "\"score\":600")
    and restore(snapshot(c6)) == c6
    and n1.challenge_active and n1.challenge_set == 2 and n1.challenge_round == 1
    and n1.challenge_score == 0 and n1.challenge_banked == 600
}

# Challenge oracle: second-try scores 60, third-try scores 30 plus the
# 10-point streak bonus, and the last try raises DANGER in message + view.
expect {
    c1 = update(init(0), 1, "challenge")
    w1 = update(c1, 1, "answer 999999")
    a1 = update(w1, 1, "answer 3")
    w2 = update(a1, 1, "answer 999999")
    w3 = update(w2, 1, "answer 999999")
    a2 = update(w3, 1, "answer 1500")
    malformed = update(c1, 1, "answer soon")
    w1.challenge_tries == 2 and a1.challenge_score == 60 and a1.challenge_streak == 1
    and w3.challenge_tries == 1
    and Str.contains(w3.last_msg, "DANGER")
    and Str.contains(stdio_view(w3), "DANGER: last try!")
    and a2.challenge_score == 100 and a2.challenge_round == 3
    and malformed.challenge_tries == 3 and Str.contains(malformed.last_msg, "No try used")
}

# Challenge oracle: hint costs 25 once per round (even from zero), gives a
# range and a first step rather than the answer, uses no try, and repeats
# for free; no hint exists outside a round.
expect {
    s1 = update(init(0), 1, "challenge")
    s2 = update(s1, 1, "hint")
    s3 = update(s2, 1, "hint")
    a1 = update(s3, 1, "answer 3")
    idle_hint = update(init(0), 1, "hint")
    s2.challenge_score == -25 and s2.challenge_hint_used and s2.challenge_tries == 3
    and Str.contains(s2.last_msg, "between 0 and 6")
    and s3.challenge_score == -25
    and Str.contains(stdio_view(s2), "Hint: the answer is between 0 and 6")
    and a1.challenge_score == 75 and a1.challenge_round == 2 and !a1.challenge_hint_used
    and Str.contains(idle_hint.last_msg, "No hint available")
}

# Challenge oracle: losing every round (3 wrong answers each) raises the
# final-round DANGER, ends below the goal after round 5 with the LOSE
# banner and grade D; again still banks the score and starts set 2.
expect {
    c1 = update(init(0), 1, "challenge")
    w1 = update(c1, 1, "answer 999999")
    w2 = update(w1, 1, "answer 999999")
    w3 = update(w2, 1, "answer 999999")
    w4 = update(w3, 1, "answer 999999")
    w5 = update(w4, 1, "answer 999999")
    w6 = update(w5, 1, "answer 999999")
    w7 = update(w6, 1, "answer 999999")
    w8 = update(w7, 1, "answer 999999")
    w9 = update(w8, 1, "answer 999999")
    w10 = update(w9, 1, "answer 999999")
    w11 = update(w10, 1, "answer 999999")
    w12 = update(w11, 1, "answer 999999")
    w13 = update(w12, 1, "answer 999999")
    w14 = update(w13, 1, "answer 999999")
    w15 = update(w14, 1, "answer 999999")
    n1 = update(w15, 1, "again")
    Str.contains(stdio_view(w2), "DANGER: last try!")
    and w3.challenge_round == 2 and w3.challenge_tries == 3
    and Str.contains(w3.last_msg, "the answer was 3")
    and w12.challenge_round == 5
    and Str.contains(stdio_view(w12), "DANGER: final round")
    and !w15.challenge_active and w15.challenge_round == 5 and w15.challenge_score == 0
    and Str.contains(stdio_view(w15), "LOSE")
    and Str.contains(stdio_view(w15), "Grade: D")
    and n1.challenge_active and n1.challenge_set == 2 and n1.challenge_banked == 0
}

# Challenge oracle: a mid-challenge snapshot (negative score included)
# round-trips exactly, and a legacy v1 snapshot without the additive
# challenge keys restores its tool state unchanged with the game idle.
expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "hint")
    c3 = update(c2, 1, "answer 999999")
    legacy = restore("{\"v\":1,\"title\":\"old.webm\",\"playing\":true,\"position_ms\":2500,\"duration_ms\":10000,\"muted\":false,\"audio_available\":false,\"degraded_to_captions\":true,\"webvtt\":\"WEBVTT\\n\\n00:00.000 --> 00:02.000\\nOld cue\",\"stream_id\":2,\"stream_state\":\"finished\",\"stream_ceiling\":1048576,\"stream_credit\":9,\"stream_buffered\":4096,\"stream_frames\":1,\"stream_error\":\"\",\"artifacts\":[{\"id\":\"artifact_2\",\"size\":4096,\"frames\":1}],\"steps\":7,\"last_msg\":\"STREAM_FINISH ok\"}")
    restore(snapshot(c3)) == c3
    and snapshot(restore(snapshot(c3))) == snapshot(c3)
    and c3.challenge_score == -25 and c3.challenge_tries == 2
    and legacy.title == "old.webm" and legacy.playing and legacy.position_ms == 2500
    and !legacy.audio_available and legacy.degraded_to_captions
    and legacy.stream_state == "finished" and legacy.stream_buffered == 4096
    and List.len(legacy.artifacts) == 1 and legacy.steps == 7
    and legacy.challenge_set == 0 and !legacy.challenge_active and legacy.challenge_score == 0
    and update(legacy, 1, "challenge").challenge_active
    and restore(snapshot(init(0))) == init(0)
}

# Second pass: the seed picks the starting set (0 = legacy set 1), the
# pending offset round-trips through snapshots, and an unstarted seeded
# game shows no WIN/LOSE banner.
expect {
    update(init(0), 1, "challenge").challenge_set == 1
    and update(init(1), 1, "challenge").challenge_set == 2
    and update(init(2), 1, "challenge").challenge_set == 3
    and update(init(3), 1, "challenge").challenge_set == 1
    and restore(snapshot(init(1))) == init(1)
    and !Str.contains(stdio_view(init(1)), "WIN")
    and !Str.contains(stdio_view(init(1)), "LOSE")
    and Str.contains(stdio_view(init(1)), "Buttons: [challenge] [help] [reset]")
}

# Second pass: no restart/reset/hint farming. challenge/again mid-set are
# refused, reset keeps score/tries/hint/setup while rewinding playback,
# and the parser/stream calculator tools are locked mid-round.
expect {
    m0 = update(update(update(init(0), 1, "stream_open 1048576 20"), 1, "stream_push 4096"), 1, "seek 2500")
    c1 = update(m0, 1, "challenge")
    h1 = update(c1, 1, "hint")
    w1 = update(h1, 1, "answer 999999")
    restarted = update(w1, 1, "challenge")
    agained = update(w1, 1, "again")
    reset = update(update(w1, 1, "play"), 1, "reset")
    locked_vtt = update(w1, 1, "parse_vtt WEBVTT\\n\\n00:00.000 --> 00:02.000\\nAlpha")
    locked_push = update(w1, 1, "stream_push 4096")
    locked_open = update(w1, 1, "stream_open 1048576 20")
    restarted.challenge_score == -25 and restarted.challenge_tries == 2 and restarted.challenge_round == 1
    and agained.challenge_score == -25 and agained.challenge_hint_used
    and reset.challenge_score == -25 and reset.challenge_tries == 2 and reset.challenge_hint_used
    and reset.position_ms == 0 and !reset.playing and reset.stream_buffered == 4096
    and locked_vtt.webvtt == w1.webvtt and locked_vtt.steps == w1.steps
    and locked_push.stream_buffered == 4096 and locked_push.steps == w1.steps
    and locked_open.stream_id == w1.stream_id and locked_open.steps == w1.steps
    and !Str.contains(stdio_view(h1), "[hint]")
}

# Second pass: junk and extra arguments change nothing but the message --
# no step, try, charge, quit, or tool mutation.
expect {
    c1 = update(init(0), 1, "challenge")
    hint_junk = update(c1, 1, "hint junk")
    quit_junk = update(c1, 1, "quit junk")
    reset_junk = update(c1, 1, "reset junk")
    bare_junk = update(c1, 1, "3 junk")
    unknown = update(c1, 1, "frobnicate")
    tool = update(init(0), 1, "stream_open 1048576 20")
    push_none = update(tool, 1, "stream_push")
    push_zero = update(tool, 1, "stream_push 0")
    push_junk = update(tool, 1, "stream_push 100 junk")
    audio_junk = update(tool, 1, "audio junk")
    audio_extra = update(tool, 1, "audio absent junk")
    seek_junk = update(tool, 1, "seek soon")
    seek_extra = update(tool, 1, "seek 100 200")
    hint_junk.challenge_score == 0 and hint_junk.steps == c1.steps and !hint_junk.challenge_hint_used
    and quit_junk.steps == c1.steps and quit_junk.last_msg != "BYE"
    and reset_junk.challenge_active and reset_junk.steps == c1.steps
    and bare_junk.challenge_round == 1 and bare_junk.challenge_tries == 3 and bare_junk.steps == c1.steps
    and unknown.steps == c1.steps and Str.contains(unknown.last_msg, "Unknown command")
    and push_none.stream_credit == 20 and push_none.stream_frames == 0 and push_none.steps == tool.steps
    and push_zero.stream_credit == 20 and push_zero.steps == tool.steps
    and push_junk.stream_buffered == 0 and push_junk.steps == tool.steps
    and audio_junk.audio_available and audio_junk.steps == tool.steps
    and audio_extra.audio_available and !audio_extra.degraded_to_captions
    and seek_junk.position_ms == 0 and seek_junk.steps == tool.steps
    and seek_extra.position_ms == 0 and seek_extra.steps == tool.steps
}

# Second pass: generated set 4 played to a WIN (button next from a
# finished set 3, typed answers, button next again into set 5), and a
# negative finished set banks nothing instead of raiding banked points.
expect {
    finished3 = restore("{\"v\":1,\"title\":\"demo-clip.webm\",\"playing\":false,\"position_ms\":0,\"duration_ms\":10000,\"muted\":false,\"audio_available\":true,\"degraded_to_captions\":false,\"webvtt\":\"WEBVTT\\n\\n00:00.000 --> 00:02.000\\nOld cue\",\"stream_id\":0,\"stream_state\":\"idle\",\"stream_ceiling\":268435456,\"stream_credit\":5000,\"stream_buffered\":0,\"stream_frames\":0,\"stream_error\":\"\",\"artifacts\":[],\"steps\":20,\"challenge_active\":false,\"challenge_set\":3,\"challenge_round\":5,\"challenge_score\":600,\"challenge_banked\":1200,\"challenge_tries\":3,\"challenge_streak\":5,\"challenge_hint_used\":false,\"last_msg\":\"WIN\"}")
    s4 = update(finished3, 1, "next")
    a1 = update(s4, 1, "answer 3")
    a2 = update(a1, 1, "answer 4726")
    a3 = update(a2, 1, "answer 12")
    a4 = update(a3, 1, "answer 1298")
    a5 = update(a4, 1, "answer 393216")
    s5 = update(a5, 1, "next")
    negative = restore("{\"v\":1,\"title\":\"demo-clip.webm\",\"playing\":false,\"position_ms\":0,\"duration_ms\":10000,\"muted\":false,\"audio_available\":true,\"degraded_to_captions\":false,\"webvtt\":\"WEBVTT\\n\\n00:00.000 --> 00:02.000\\nOld cue\",\"stream_id\":0,\"stream_state\":\"idle\",\"stream_ceiling\":268435456,\"stream_credit\":5000,\"stream_buffered\":0,\"stream_frames\":0,\"stream_error\":\"\",\"artifacts\":[],\"steps\":20,\"challenge_active\":false,\"challenge_set\":1,\"challenge_round\":5,\"challenge_score\":-25,\"challenge_banked\":0,\"challenge_tries\":0,\"challenge_streak\":0,\"challenge_hint_used\":true,\"last_msg\":\"LOSE\"}")
    after_negative = update(negative, 1, "next")
    s4.challenge_set == 4 and s4.challenge_banked == 1800
    and Str.contains(stdio_view(s4), "Buttons: [hint] [help] [reset]")
    and a5.challenge_score == 600 and !a5.challenge_active
    and Str.contains(stdio_view(a5), "WIN") and Str.contains(stdio_view(a5), "Grade: S")
    and Str.contains(stdio_view(a5), "Buttons: [next] [help] [reset]")
    and s5.challenge_set == 5 and s5.challenge_banked == 2400
    and after_negative.challenge_set == 2 and after_negative.challenge_banked == 0
}

# Second pass: forged snapshots cannot mint a win, banked points, or an
# impossible stream; the challenge drops to idle and the stream sanitises.
expect {
    forged_score = restore("{\"v\":1,\"title\":\"demo-clip.webm\",\"playing\":false,\"position_ms\":0,\"duration_ms\":10000,\"muted\":false,\"audio_available\":true,\"degraded_to_captions\":false,\"webvtt\":\"WEBVTT\\n\\n00:00.000 --> 00:02.000\\nOld cue\",\"stream_id\":0,\"stream_state\":\"idle\",\"stream_ceiling\":268435456,\"stream_credit\":5000,\"stream_buffered\":0,\"stream_frames\":0,\"stream_error\":\"\",\"artifacts\":[],\"steps\":1,\"challenge_active\":false,\"challenge_set\":1,\"challenge_round\":5,\"challenge_score\":999999,\"challenge_banked\":999999,\"challenge_tries\":3,\"challenge_streak\":5,\"challenge_hint_used\":false,\"last_msg\":\"WIN\"}")
    forged_mid = restore("{\"v\":1,\"title\":\"demo-clip.webm\",\"playing\":false,\"position_ms\":0,\"duration_ms\":10000,\"muted\":false,\"audio_available\":true,\"degraded_to_captions\":false,\"webvtt\":\"WEBVTT\\n\\n00:00.000 --> 00:02.000\\nOld cue\",\"stream_id\":0,\"stream_state\":\"idle\",\"stream_ceiling\":268435456,\"stream_credit\":5000,\"stream_buffered\":0,\"stream_frames\":0,\"stream_error\":\"\",\"artifacts\":[],\"steps\":1,\"challenge_active\":true,\"challenge_set\":1,\"challenge_round\":1,\"challenge_score\":600,\"challenge_banked\":0,\"challenge_tries\":0,\"challenge_streak\":5,\"challenge_hint_used\":false,\"last_msg\":\"x\"}")
    forged_stream = restore("{\"v\":1,\"title\":\"demo-clip.webm\",\"playing\":false,\"position_ms\":999999,\"duration_ms\":999999,\"muted\":false,\"audio_available\":true,\"degraded_to_captions\":true,\"webvtt\":\"WEBVTT\\n\\n00:00.000 --> 00:02.000\\nOld cue\",\"stream_id\":1,\"stream_state\":\"open\",\"stream_ceiling\":1000,\"stream_credit\":5,\"stream_buffered\":999999,\"stream_frames\":1,\"stream_error\":\"Bogus\",\"artifacts\":[{\"id\":\"artifact_1\",\"size\":999999999,\"frames\":1}],\"steps\":1,\"last_msg\":\"x\"}")
    forged_score.challenge_set == 0 and forged_score.challenge_score == 0 and forged_score.challenge_banked == 0
    and !Str.contains(stdio_view(forged_score), "Grade: S")
    and forged_mid.challenge_set == 0 and !forged_mid.challenge_active and forged_mid.challenge_score == 0
    and forged_stream.stream_state == "idle" and forged_stream.stream_buffered == 0
    and List.is_empty(forged_stream.artifacts) and forged_stream.duration_ms == 10000
    and forged_stream.position_ms == 10000 and !forged_stream.degraded_to_captions
    and forged_stream.stream_error == ""
}
