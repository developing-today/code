import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocText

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
## - Arcade challenge (`challenge`): 3 escalating levels (seek into the second
##   caption, degrade to captions, finish a >=1024 B stream) against a per-level
##   move budget; `hint` costs score, `next` advances after a clear, `help`
##   explains, `reset` restarts. While inactive, records/snapshot/stdio carry
##   no challenge data (byte-identical to the pre-challenge form); the only
##   always-on change is the [Challenge] [Hint] [Next] [Help] [Reset] button row.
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
    challenge_status : Str,
    challenge_level : U64,
    challenge_score : U64,
    challenge_moves : U64,
    challenge_hints : U64,
    steps : U64,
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
init = |_seed| {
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
    challenge_status: "",
    challenge_level: 1,
    challenge_score: 0,
    challenge_moves: 0,
    challenge_hints: 0,
    steps: 0,
    last_msg: "READY media-viewer pos=0ms cues=2 timescale=1000",
}

wants : Model -> Str
wants = |_model| "{}"

update : Model, U64, Str -> Model
update = |model, pid, raw_ev| {
    parsed = split_raw_command(raw_ev)
    cmd = parsed.cmd
    if cmd == "challenge" {
        arg = lowercase_ascii(Line.format_line(RocText.text_of(trim_ascii_ws(parsed.rest_bytes))))
        if model.challenge_status == "playing" or model.challenge_status == "cleared" {
            if arg == "restart" {
                start_challenge(model, "CHALLENGE")
            } else {
                { ..model, steps: model.steps + 1, last_msg: challenge_line(model) }
            }
        } else {
            start_challenge(model, "CHALLENGE")
        }
    } else if cmd == "hint" {
        handle_hint(model)
    } else if cmd == "next" {
        handle_next(model)
    } else if cmd == "help" {
        { ..model, steps: model.steps + 1, last_msg: "HELP challenge: start/restart | hint: buy a hint | next: advance after a clear | reset: restart challenge | play pause seek <ms> mute unmute | audio absent/present | parse_vtt <text> | stream_open stream_push <bytes> stream_finish stream_abort | status quit" }
    } else if cmd == "reset" {
        if model.challenge_status == "" {
            { ..model, steps: model.steps + 1, last_msg: "RESET no challenge active: start with challenge" }
        } else {
            start_challenge(model, "RESET CHALLENGE")
        }
    } else {
        apply_challenge_move(model, update_base(model, pid, raw_ev), cmd)
    }
}

update_base : Model, U64, Str -> Model
update_base = |model, _pid, raw_ev| {
    parsed_ev = split_raw_command(raw_ev)
    cmd = parsed_ev.cmd
    rest_bytes = parsed_ev.rest_bytes
    if cmd == "" {
        model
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
            challenge_status: model.challenge_status,
            challenge_level: model.challenge_level,
            challenge_score: model.challenge_score,
            challenge_moves: model.challenge_moves,
            challenge_hints: model.challenge_hints,
            steps: model.steps + 1,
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
            challenge_status: model.challenge_status,
            challenge_level: model.challenge_level,
            challenge_score: model.challenge_score,
            challenge_moves: model.challenge_moves,
            challenge_hints: model.challenge_hints,
            steps: model.steps + 1,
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
            challenge_status: model.challenge_status,
            challenge_level: model.challenge_level,
            challenge_score: model.challenge_score,
            challenge_moves: model.challenge_moves,
            challenge_hints: model.challenge_hints,
            steps: model.steps + 1,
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
            challenge_status: model.challenge_status,
            challenge_level: model.challenge_level,
            challenge_score: model.challenge_score,
            challenge_moves: model.challenge_moves,
            challenge_hints: model.challenge_hints,
            steps: model.steps + 1,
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
            challenge_status: model.challenge_status,
            challenge_level: model.challenge_level,
            challenge_score: model.challenge_score,
            challenge_moves: model.challenge_moves,
            challenge_hints: model.challenge_hints,
            steps: model.steps + 1,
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
                challenge_status: model.challenge_status,
                challenge_level: model.challenge_level,
                challenge_score: model.challenge_score,
                challenge_moves: model.challenge_moves,
                challenge_hints: model.challenge_hints,
                steps: model.steps + 1,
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
                challenge_status: model.challenge_status,
                challenge_level: model.challenge_level,
                challenge_score: model.challenge_score,
                challenge_moves: model.challenge_moves,
                challenge_hints: model.challenge_hints,
                steps: model.steps + 1,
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
                challenge_status: model.challenge_status,
                challenge_level: model.challenge_level,
                challenge_score: model.challenge_score,
                challenge_moves: model.challenge_moves,
                challenge_hints: model.challenge_hints,
                steps: model.steps + 1,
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
                challenge_status: model.challenge_status,
                challenge_level: model.challenge_level,
                challenge_score: model.challenge_score,
                challenge_moves: model.challenge_moves,
                challenge_hints: model.challenge_hints,
                steps: model.steps + 1,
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
            challenge_status: model.challenge_status,
            challenge_level: model.challenge_level,
            challenge_score: model.challenge_score,
            challenge_moves: model.challenge_moves,
            challenge_hints: model.challenge_hints,
            steps: model.steps + 1,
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
            challenge_status: model.challenge_status,
            challenge_level: model.challenge_level,
            challenge_score: model.challenge_score,
            challenge_moves: model.challenge_moves,
            challenge_hints: model.challenge_hints,
            steps: model.steps + 1,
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
                challenge_status: model.challenge_status,
                challenge_level: model.challenge_level,
                challenge_score: model.challenge_score,
                challenge_moves: model.challenge_moves,
                challenge_hints: model.challenge_hints,
                steps: model.steps + 1,
                last_msg: "STREAM_FINISH ok id=${art_id} size=${U64.to_str(model.stream_buffered)}",
            }
        }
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
            challenge_status: model.challenge_status,
            challenge_level: model.challenge_level,
            challenge_score: model.challenge_score,
            challenge_moves: model.challenge_moves,
            challenge_hints: model.challenge_hints,
            steps: model.steps + 1,
            last_msg: "BYE",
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
            challenge_status: model.challenge_status,
            challenge_level: model.challenge_level,
            challenge_score: model.challenge_score,
            challenge_moves: model.challenge_moves,
            challenge_hints: model.challenge_hints,
            steps: model.steps + 1,
            last_msg: "STATUS playing=${bool_str(model.playing)} pos=${U64.to_str(model.position_ms)}ms stream=${model.stream_state} buffered=${U64.to_str(model.stream_buffered)}",
        }
    }
}

# =========================================================================
# Arcade Challenge (goal / escalation / scoring / win-lose / hint / next)
# =========================================================================
# Level 1 (3 moves): seek into the second caption (2000-4999ms).
# Level 2 (3 moves): degrade to captions (`audio absent`).
# Level 3 (5 moves): open a stream, push >=1024 B, and `stream_finish` it.
# Clearing a level awards 100*level + 10 per unused move; `hint` costs
# 10*level score (floored at 0, no move spent); running out of moves loses.
# `next` advances only from a cleared level (clearing level 3 then `next`
# wins); `challenge`/`reset` (re)start, `challenge restart` restarts mid-run.

challenge_moves_for : U64 -> U64
challenge_moves_for = |level| if level >= 3 { 5 } else { 3 }

challenge_goal : U64 -> Str
challenge_goal = |level|
    if level == 1 {
        "seek into the second caption (2000-4999ms)"
    } else if level == 2 {
        "degrade to captions with: audio absent"
    } else {
        "stream_open, stream_push at least 1024 bytes, then stream_finish"
    }

challenge_hint_text : U64 -> Str
challenge_hint_text = |level|
    if level == 1 {
        "try: seek 2500"
    } else if level == 2 {
        "try: audio absent (captions stay synchronized)"
    } else {
        "try: stream_open, then stream_push 1024, then stream_finish"
    }

challenge_line : Model -> Str
challenge_line = |model|
    if model.challenge_status == "won" {
        "CHALLENGE status=won score=${U64.to_str(model.challenge_score)} hints=${U64.to_str(model.challenge_hints)} restart with: challenge or reset"
    } else if model.challenge_status == "lost" {
        "CHALLENGE status=lost level=${U64.to_str(model.challenge_level)}/3 score=${U64.to_str(model.challenge_score)} restart with: challenge or reset"
    } else {
        "CHALLENGE status=${model.challenge_status} level=${U64.to_str(model.challenge_level)}/3 score=${U64.to_str(model.challenge_score)} moves_left=${U64.to_str(model.challenge_moves)} hints=${U64.to_str(model.challenge_hints)} goal=${challenge_goal(model.challenge_level)}"
    }

start_challenge : Model, Str -> Model
start_challenge = |model, verb| {
    ..model,
    playing: Bool.False,
    position_ms: 0,
    muted: Bool.False,
    audio_available: Bool.True,
    degraded_to_captions: Bool.False,
    stream_state: "idle",
    stream_buffered: 0,
    stream_frames: 0,
    stream_error: "",
    challenge_status: "playing",
    challenge_level: 1,
    challenge_score: 0,
    challenge_moves: challenge_moves_for(1),
    challenge_hints: 0,
    steps: model.steps + 1,
    last_msg: "${verb} level=1/3 score=0 moves_left=${U64.to_str(challenge_moves_for(1))} goal=${challenge_goal(1)}",
}

handle_hint : Model -> Model
handle_hint = |model|
    if model.challenge_status == "playing" {
        cost = 10 * model.challenge_level
        new_score = if model.challenge_score > cost { model.challenge_score - cost } else { 0 }
        {
            ..model,
            challenge_score: new_score,
            challenge_hints: model.challenge_hints + 1,
            steps: model.steps + 1,
            last_msg: "HINT level=${U64.to_str(model.challenge_level)} cost=${U64.to_str(cost)} score=${U64.to_str(new_score)} ${challenge_hint_text(model.challenge_level)}",
        }
    } else {
        { ..model, steps: model.steps + 1, last_msg: "HINT unavailable: start with challenge" }
    }

handle_next : Model -> Model
handle_next = |model|
    if model.challenge_status == "cleared" and model.challenge_level >= 3 {
        { ..model, challenge_status: "won", steps: model.steps + 1, last_msg: "CHALLENGE WON score=${U64.to_str(model.challenge_score)} hints=${U64.to_str(model.challenge_hints)} restart with: challenge or reset" }
    } else if model.challenge_status == "cleared" {
        next_level = model.challenge_level + 1
        {
            ..model,
            audio_available: Bool.True,
            degraded_to_captions: Bool.False,
            stream_state: "idle",
            stream_buffered: 0,
            stream_frames: 0,
            stream_error: "",
            challenge_status: "playing",
            challenge_level: next_level,
            challenge_moves: challenge_moves_for(next_level),
            steps: model.steps + 1,
            last_msg: "CHALLENGE level=${U64.to_str(next_level)}/3 score=${U64.to_str(model.challenge_score)} moves_left=${U64.to_str(challenge_moves_for(next_level))} goal=${challenge_goal(next_level)}",
        }
    } else if model.challenge_status == "playing" {
        { ..model, steps: model.steps + 1, last_msg: "NEXT not cleared yet: ${challenge_line(model)}" }
    } else {
        { ..model, steps: model.steps + 1, last_msg: "NEXT no cleared level: start with challenge" }
    }

challenge_goal_met : Model, Str -> Bool
challenge_goal_met = |model, cmd|
    if model.challenge_level == 1 {
        cmd == "seek" and model.position_ms >= 2000 and model.position_ms < 5000
    } else if model.challenge_level == 2 {
        cmd == "audio" and model.degraded_to_captions
    } else {
        cmd == "stream_finish" and model.stream_state == "finished" and model.stream_buffered >= 1024
    }

apply_challenge_move : Model, Model, Str -> Model
apply_challenge_move = |before, after, cmd| {
    gameplay = cmd == "play" or cmd == "pause" or cmd == "seek" or cmd == "mute" or cmd == "unmute" or cmd == "audio" or cmd == "parse_vtt" or cmd == "stream_open" or cmd == "stream_push" or cmd == "stream_finish" or cmd == "stream_abort"
    if before.challenge_status != "playing" or !gameplay {
        after
    } else {
        moves_left = if before.challenge_moves > 0 { before.challenge_moves - 1 } else { 0 }
        if challenge_goal_met(after, cmd) {
            award = 100 * before.challenge_level + 10 * moves_left
            new_score = before.challenge_score + award
            {
                ..after,
                challenge_status: "cleared",
                challenge_score: new_score,
                challenge_moves: moves_left,
                last_msg: "CHALLENGE CLEARED level=${U64.to_str(before.challenge_level)}/3 award=${U64.to_str(award)} score=${U64.to_str(new_score)} moves_left=${U64.to_str(moves_left)} press Next",
            }
        } else if moves_left == 0 {
            {
                ..after,
                challenge_status: "lost",
                challenge_moves: 0,
                last_msg: "CHALLENGE LOST level=${U64.to_str(before.challenge_level)}/3 score=${U64.to_str(before.challenge_score)} restart with: challenge or reset",
            }
        } else {
            {
                ..after,
                challenge_moves: moves_left,
                last_msg: "${after.last_msg} | CHALLENGE level=${U64.to_str(before.challenge_level)}/3 moves_left=${U64.to_str(moves_left)} goal=${challenge_goal(before.challenge_level)}",
            }
        }
    }
}

challenge_obj : RocJson -> RocJson
challenge_obj = |obj| match RocJson.get(obj, "challenge") {
    Ok(v) => v
    Err(_) => RocJson.Object([])
}

restored_challenge_status : RocJson -> Str
restored_challenge_status = |obj| {
    status = RocJson.get_string_or(challenge_obj(obj), "status", "")
    if status == "playing" or status == "cleared" or status == "won" or status == "lost" {
        status
    } else {
        ""
    }
}

restored_challenge_level : RocJson -> U64
restored_challenge_level = |obj| {
    level = json_u64_or(challenge_obj(obj), "level", 1)
    if level < 1 or level > 3 { 1 } else { level }
}

challenge_json : Model -> RocJson
challenge_json = |model| RocJson.Object([
    { key: "status", value: RocJson.String(model.challenge_status) },
    { key: "level", value: RocJson.Number(U64.to_str(model.challenge_level)) },
    { key: "score", value: RocJson.Number(U64.to_str(model.challenge_score)) },
    { key: "moves_left", value: RocJson.Number(U64.to_str(model.challenge_moves)) },
    { key: "hints", value: RocJson.Number(U64.to_str(model.challenge_hints)) },
    { key: "goal", value: RocJson.String(challenge_goal(model.challenge_level)) },
])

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
                challenge_status: model.challenge_status,
                challenge_level: model.challenge_level,
                challenge_score: model.challenge_score,
                challenge_moves: model.challenge_moves,
                challenge_hints: model.challenge_hints,
                steps: model.steps + 1,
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
    challenge_status: model.challenge_status,
    challenge_level: model.challenge_level,
    challenge_score: model.challenge_score,
    challenge_moves: model.challenge_moves,
    challenge_hints: model.challenge_hints,
    steps: model.steps + 1,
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

    toolbar = Ui.toolbar(
        "Media Controls",
        [
            Ui.button("play", "Play"),
            Ui.button("pause", "Pause"),
            Ui.button(if model.muted { "unmute" } else { "mute" }, if model.muted { "Unmute" } else { "Mute" }),
            Ui.button(if model.audio_available { "audio absent" } else { "audio present" }, if model.audio_available { "Simulate Audio Absent" } else { "Restore Audio" }),
            Ui.button("stream_open", "Open Stream"),
            Ui.button("stream_finish", "Finish Stream"),
            Ui.button("stream_abort", "Abort Stream"),
        ],
    )

    challenge_toolbar = Ui.toolbar(
        "Arcade Challenge",
        [
            Ui.button("challenge", "Challenge"),
            Ui.button("hint", "Hint"),
            Ui.button("next", "Next"),
            Ui.button("help", "Help"),
            Ui.button("reset", "Reset"),
        ],
    )

    challenge_cards = if model.challenge_status == "" {
        []
    } else {
        [Ui.card("Arcade Challenge", [Ui.text(challenge_line(model))])]
    }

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
    cue_table = Ui.table(
        "WebVTT Captions (text/vtt, timescale=1000)",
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
    artifact_table = Ui.table(
        "Persisted Media Artifacts (${U64.to_str(List.len(model.artifacts))})",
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

    status = Ui.status_bar_text("Media Status", model.last_msg)

    root = Ui.document([
        Ui.page("Media Viewer - ${model.title}", List.concat([toolbar, challenge_toolbar], List.concat(challenge_cards, [playback_card, stream_card, status]))),
    ])

    actions = [
        Ui.action("play", "play", "Play"),
        Ui.action("pause", "pause", "Pause"),
        Ui.action("stream_open", "stream_open", "Open Media Stream"),
        Ui.action("audio_absent", "audio absent", "Degrade to Captions"),
    ]

    Ui.render_json(Ui.doc("Media Viewer - ${model.title}", root, actions))
}

stdio_view : Model -> Str
stdio_view = |model| {
    cues = parse_webvtt(model.webvtt).cues
    cur_cue = active_cue_at(cues, model.position_ms)
    lines = [
        "MEDIA_VIEWER title=${model.title} playing=${bool_str(model.playing)} pos=${U64.to_str(model.position_ms)}/${U64.to_str(model.duration_ms)}ms muted=${bool_str(model.muted)}",
        "AUDIO available=${bool_str(model.audio_available)} degraded_to_captions=${bool_str(model.degraded_to_captions)} cues=${U64.to_str(List.len(cues))} timescale=1000",
        "CAPTION: ${if cur_cue == "" { "(none)" } else { cur_cue }}",
        "STREAM id=${U64.to_str(model.stream_id)} state=${model.stream_state} buffered=${U64.to_str(model.stream_buffered)}/${U64.to_str(model.stream_ceiling)} credit=${U64.to_str(model.stream_credit)} err=${if model.stream_error == "" { "none" } else { model.stream_error }} artifacts=${U64.to_str(List.len(model.artifacts))}",
        model.last_msg,
    ]
    if model.challenge_status == "" {
        Line.format_lines(lines)
    } else {
        Line.format_lines(List.append(lines, challenge_line(model)))
    }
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

    base_fields = [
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
    ]
    fields = if model.challenge_status == "" {
        base_fields
    } else {
        List.append(base_fields, { key: "challenge", value: challenge_json(model) })
    }
    RocJson.encode_or(RocJson.Object(fields), "{}")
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

    base_fields = [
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
        { key: "last_msg", value: RocJson.String(model.last_msg) },
    ]
    fields = if model.challenge_status == "" {
        base_fields
    } else {
        List.append(base_fields, { key: "challenge", value: challenge_json(model) })
    }
    RocJson.encode_or(RocJson.Object(fields), "{}")
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(obj) => {
            ver = json_u64_or(obj, "v", 0)
            vtt = RocJson.get_string_or(obj, "webvtt", "")
            if ver != 1 or vtt == "" {
                init(0)
            } else {
                dur = json_u64_or(obj, "duration_ms", 10000)
                raw_pos = json_u64_or(obj, "position_ms", 0)
                pos = if raw_pos > dur { dur } else { raw_pos }
                raw_ceil = json_u64_or(obj, "stream_ceiling", max_media_bytes)
                ceil = if raw_ceil == 0 or raw_ceil > max_media_bytes { max_media_bytes } else { raw_ceil }
                {
                    title: RocJson.get_string_or(obj, "title", "demo-clip.webm"),
                    playing: RocJson.get_bool_or(obj, "playing", Bool.False),
                    position_ms: pos,
                    duration_ms: dur,
                    muted: RocJson.get_bool_or(obj, "muted", Bool.False),
                    audio_available: RocJson.get_bool_or(obj, "audio_available", Bool.True),
                    degraded_to_captions: RocJson.get_bool_or(obj, "degraded_to_captions", Bool.False),
                    webvtt: vtt,
                    stream_id: json_u64_or(obj, "stream_id", 0),
                    stream_state: RocJson.get_string_or(obj, "stream_state", "idle"),
                    stream_ceiling: ceil,
                    stream_credit: json_u64_or(obj, "stream_credit", 5000),
                    stream_buffered: json_u64_or(obj, "stream_buffered", 0),
                    stream_frames: json_u64_or(obj, "stream_frames", 0),
                    stream_error: RocJson.get_string_or(obj, "stream_error", ""),
                    artifacts: decode_artifacts(obj),
                    challenge_status: restored_challenge_status(obj),
                    challenge_level: restored_challenge_level(obj),
                    challenge_score: json_u64_or(challenge_obj(obj), "score", 0),
                    challenge_moves: json_u64_or(challenge_obj(obj), "moves_left", 0),
                    challenge_hints: json_u64_or(challenge_obj(obj), "hints", 0),
                    steps: json_u64_or(obj, "steps", 0),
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
        cmd = RocText.text_of(lowercase_bytes(cmd_clean))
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
lowercase_ascii = |s| RocText.text_of(lowercase_bytes(Str.to_utf8(s)))

lowercase_bytes : List(U8) -> List(U8)
lowercase_bytes = |bytes| List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })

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

# Arcade challenge: inactive carries no challenge data; win path to completion
# (seek caption -> hint -> degrade -> stream finish -> next wins), scoring checked
expect {
    m0 = init(0)
    v = view(m0)
    c1 = update(m0, 1, "challenge")
    cleared1 = update(c1, 1, "seek 2500")
    c2 = update(cleared1, 1, "next")
    hinted = update(c2, 1, "hint")
    cleared2 = update(hinted, 1, "audio absent")
    c3 = update(cleared2, 1, "next")
    opened = update(c3, 1, "stream_open")
    pushed = update(opened, 1, "stream_push 1024")
    cleared3 = update(pushed, 1, "stream_finish")
    won = update(cleared3, 1, "next")
    rt = restore(snapshot(won))
    m0.challenge_status == ""
    and !Str.contains(snapshot(m0), "challenge")
    and !Str.contains(records(m0), "challenge")
    and !Str.contains(stdio_view(m0), "CHALLENGE")
    and Str.contains(v, "Challenge")
    and Str.contains(v, "Hint")
    and Str.contains(v, "Next")
    and Str.contains(v, "Help")
    and Str.contains(v, "Reset")
    and c1.challenge_status == "playing"
    and c1.challenge_level == 1
    and c1.challenge_moves == 3
    and cleared1.challenge_status == "cleared"
    and cleared1.challenge_score == 120
    and c2.challenge_level == 2
    and hinted.challenge_hints == 1
    and hinted.challenge_score == 100
    and hinted.challenge_moves == 3
    and cleared2.challenge_status == "cleared"
    and cleared2.challenge_score == 320
    and c3.challenge_level == 3
    and c3.challenge_moves == 5
    and cleared3.challenge_status == "cleared"
    and cleared3.challenge_score == 640
    and won.challenge_status == "won"
    and won.challenge_score == 640
    and Str.contains(records(won), "\"challenge\"")
    and rt.challenge_status == "won"
    and rt.challenge_score == 640
    and snapshot(rt) == snapshot(won)
}

# Arcade challenge: lose by exhausting moves, then help/next guards and reset restart
expect {
    c1 = update(init(0), 1, "challenge")
    early_next = update(c1, 1, "next")
    helped = update(early_next, 1, "help")
    miss1 = update(helped, 1, "seek 0")
    miss2 = update(miss1, 1, "seek 0")
    lost = update(miss2, 1, "seek 0")
    restarted = update(lost, 1, "reset")
    early_next.challenge_status == "playing"
    and early_next.challenge_level == 1
    and Str.contains(helped.last_msg, "challenge")
    and miss1.challenge_moves == 2
    and miss2.challenge_moves == 1
    and lost.challenge_status == "lost"
    and lost.challenge_moves == 0
    and restarted.challenge_status == "playing"
    and restarted.challenge_level == 1
    and restarted.challenge_score == 0
    and restarted.challenge_moves == 3
    and restarted.position_ms == 0
}
