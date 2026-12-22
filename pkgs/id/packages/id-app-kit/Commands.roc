import lib.Line
import lib.RocJson
import foundation.Decimal
import foundation.Tokens

## Parse a bounded line from a terminal, a text field or a semantic action.
Commands := {}.{
    HostControl : [Pause, Resume, NextTick, Restart(U64), SettingsDelta(Str), Tick(U64), FrameStep({ one : U64, two : U64, steps : U64 }), Unknown]

    multiline_message : Str
    multiline_message = "Enter one command at a time."

    ## Count all raw bytes before normalizing input. Never join lines when
    ## sanitizing pasted text, even if the result would be a valid command.
    read : Str, U64 -> [TooLong, Multiline, Help, Reset, Example, Submit(List(Str))]
    read = |raw, limit| {
        if Str.count_utf8_bytes(raw) > limit {
            TooLong
        } else {
            bytes = Str.to_utf8(raw)
            line = without_terminator(bytes)
            if List.any(line, |b| b == 10 or b == 13) {
                Multiline
            } else {
                match parse_line(Str.from_utf8_lossy(line)) {
                    Reset => Reset
                    Example => Example
                    Submit(["help"]) => Help
                    Submit(["?"]) => Help
                    Submit(words) => Submit(words)
                }
            }
        }
    }

    ## Original API for hosts that already supply a single line. The app
    ## owns help handling. Use read for arbitrary pasted input.
    parse : Str, U64 -> [TooLong, Reset, Example, Submit(List(Str))]
    parse = |raw, limit| {
        if Str.count_utf8_bytes(raw) > limit {
            TooLong
        } else {
            match parse_line(raw) {
                Reset => Reset
                Example => Example
                Submit(words) => Submit(words)
            }
        }
    }

    ## Decode unified host lifecycle and step controls from either plain lines
    ## (pause, resume, next_tick, restart [seed], tick [dt], settings ..., frame ...)
    ## or JSON control objects ({"cmd":"pause"}, {"cap":"time.tick",...}).
    parse_host_control : Str -> HostControl
    parse_host_control = |raw| {
        if Str.count_utf8_bytes(raw) > 4096 {
            Unknown
        } else {
            trimmed = Str.trim(Line.sanitize(raw))
            if trimmed == "" {
                Unknown
            } else if Str.starts_with(trimmed, "{") {
                parse_json_control(trimmed)
            } else {
                parse_text_control(trimmed)
            }
        }
    }

    ## Report whether a raw input line decodes to a recognized host control.
    is_control : Str -> Bool
    is_control = |raw| match parse_host_control(raw) {
        Unknown => Bool.False
        _ => Bool.True
    }

    ## Serialize a HostControl into its canonical single-line text form so
    ## Android, web, desktop, and CLI hosts share one control representation.
    format_host_control : HostControl -> Try(Str, [UnknownControl])
    format_host_control = |control| match control {
        Pause => Ok("pause")
        Resume => Ok("resume")
        NextTick => Ok("next_tick")
        Restart(seed) => Ok(Str.concat("restart ", seed.to_str()))
        SettingsDelta(delta) => {
            trimmed = Str.trim(delta)
            if trimmed == "" {
                Err(UnknownControl)
            } else {
                Ok(Str.concat("settings ", trimmed))
            }
        }
        Tick(dt) => Ok(Str.concat("tick ", dt.to_str()))
        FrameStep(step) =>
            Ok(
                Str.concat(
                    "frame ",
                    Str.concat(
                        step.one.to_str(),
                        Str.concat(
                            " ",
                            Str.concat(
                                step.two.to_str(),
                                Str.concat(" ", step.steps.to_str()),
                            ),
                        ),
                    ),
                ),
            )
        Unknown => Err(UnknownControl)
    }

    ## For apps in which missing and empty arguments are equivalent.
    arg : List(Str), U64 -> Str
    arg = |words, index| Tokens.arg(words, index)
}

parse_json_control : Str -> Commands.HostControl
parse_json_control = |raw| match RocJson.decode(raw) {
    Err(_) => Unknown
    Ok(doc) => {
        cmd = match RocJson.get(doc, "cmd") {
            Ok(v) => match RocJson.as_string(v) {
                Ok(s) => s
                Err(_) => ""
            }
            Err(_) => match RocJson.get(doc, "cap") {
                Ok(c) => match RocJson.as_string(c) {
                    Ok("time.tick") => "tick"
                    _ => ""
                }
                Err(_) => ""
            }
        }
        if cmd == "pause" {
            Pause
        } else if cmd == "resume" {
            Resume
        } else if cmd == "next_tick" {
            NextTick
        } else if cmd == "restart" {
            match RocJson.get(doc, "seed") {
                Err(_) => Restart(0)
                Ok(v) => match json_u64(v) {
                    Ok(seed) => Restart(seed)
                    Err(_) => Unknown
                }
            }
        } else if cmd == "tick" {
            match RocJson.get(doc, "dt") {
                Ok(v) => match json_u64(v) {
                    Ok(dt) => Tick(dt)
                    Err(_) => Unknown
                }
                Err(_) => match RocJson.get(doc, "interval") {
                    Ok(v) => match json_u64(v) {
                        Ok(dt) => Tick(dt)
                        Err(_) => Unknown
                    }
                    Err(_) => Tick(0)
                }
            }
        } else if cmd == "settings" {
            match RocJson.get(doc, "settings") {
                Ok(sub) => match RocJson.encode(sub) {
                    Ok(encoded) => SettingsDelta(encoded)
                    Err(_) => Unknown
                }
                Err(_) => match RocJson.as_object(doc) {
                    Ok(pairs) => {
                        filtered = List.keep_if(pairs, |pair| pair.key != "cmd")
                        if List.is_empty(filtered) {
                            Unknown
                        } else {
                            match RocJson.encode(RocJson.Object(filtered)) {
                                Ok(encoded) => SettingsDelta(encoded)
                                Err(_) => Unknown
                            }
                        }
                    }
                    Err(_) => Unknown
                }
            }
        } else if cmd == "frame" {
            match (RocJson.get(doc, "one"), RocJson.get(doc, "two"), RocJson.get(doc, "steps")) {
                (Ok(v1), Ok(v2), Ok(v3)) => match (json_u64(v1), json_u64(v2), json_u64(v3)) {
                    (Ok(one), Ok(two), Ok(steps)) => FrameStep({ one, two, steps })
                    _ => Unknown
                }
                _ => Unknown
            }
        } else {
            Unknown
        }
    }
}

parse_text_control : Str -> Commands.HostControl
parse_text_control = |trimmed| {
    if Str.starts_with(trimmed, "settings ") {
        rest = Str.trim(Str.from_utf8_lossy(List.drop_first(Str.to_utf8(trimmed), 9)))
        if rest == "" { Unknown } else { SettingsDelta(rest) }
    } else {
        match Tokens.words(trimmed) {
            ["pause"] => Pause
            ["resume"] => Resume
            ["next_tick"] => NextTick
            ["restart"] => Restart(0)
            ["restart", seed_s] => match canonical_u64(seed_s) {
                Ok(seed) => Restart(seed)
                Err(_) => Unknown
            }
            ["tick"] => Tick(0)
            ["tick", dt_s] => match canonical_u64(dt_s) {
                Ok(dt) => Tick(dt)
                Err(_) => Unknown
            }
            ["frame", s1, s2, steps_s] =>
                match (canonical_u64(s1), canonical_u64(s2), canonical_u64(steps_s)) {
                    (Ok(one), Ok(two), Ok(steps)) => FrameStep({ one, two, steps })
                    _ => Unknown
                }
            _ => Unknown
        }
    }
}

json_u64 : RocJson -> Try(U64, [InvalidUint])
json_u64 = |value| match RocJson.as_number(value) {
    Ok(num) => canonical_u64(num)
    Err(_) => match RocJson.as_string(value) {
        Ok(text) => canonical_u64(text)
        Err(_) => Err(InvalidUint)
    }
}

canonical_u64 : Str -> Try(U64, [InvalidUint])
canonical_u64 = |text| match Decimal.parse(text, 0) {
    Ok(v) if v.to_str() == text => Ok(v)
    _ => Err(InvalidUint)
}

parse_line : Str -> [Reset, Example, Submit(List(Str))]
parse_line = |line| {
    text = Str.trim(Line.sanitize(line))
    if text == "reset" {
        Reset
    } else if text == "example" {
        Example
    } else {
        Submit(Tokens.words(text))
    }
}

## A host can supply a line with or without its final LF or CRLF.
without_terminator : List(U8) -> List(U8)
without_terminator = |bytes| {
    if (List.last(bytes) ?? 0) == 10 {
        body = List.drop_last(bytes, 1)
        if (List.last(body) ?? 0) == 13 { List.drop_last(body, 1) } else { body }
    } else {
        bytes
    }
}

# Parity: JSON frame control matches text `frame <one> <two> <steps>`.
expect Commands.parse_host_control("frame 1 2 3") == FrameStep({ one: 1, two: 2, steps: 3 })
expect Commands.parse_host_control("{\"cmd\":\"frame\",\"one\":1,\"two\":2,\"steps\":3}") == FrameStep({ one: 1, two: 2, steps: 3 })
expect Commands.parse_host_control("{\"cmd\":\"frame\",\"one\":\"0\",\"two\":\"4\",\"steps\":\"12\"}") == FrameStep({ one: 0, two: 4, steps: 12 })
expect Commands.parse_host_control("{\"cmd\":\"frame\",\"one\":1,\"two\":2}") == Unknown
expect Commands.parse_host_control("{\"cmd\":\"frame\",\"one\":-1,\"two\":2,\"steps\":3}") == Unknown
expect Commands.parse_host_control("{\"cmd\":\"frame\",\"one\":\"01\",\"two\":2,\"steps\":3}") == Unknown

# Parity: JSON tick rejects malformed dt/interval like text tick, restart, and frame.
expect Commands.parse_host_control("tick") == Tick(0)
expect Commands.parse_host_control("tick 16") == Tick(16)
expect Commands.parse_host_control("{\"cmd\":\"tick\"}") == Tick(0)
expect Commands.parse_host_control("{\"cmd\":\"tick\",\"dt\":16}") == Tick(16)
expect Commands.parse_host_control("{\"cap\":\"time.tick\",\"interval\":33}") == Tick(33)
expect Commands.parse_host_control("{\"cmd\":\"tick\",\"dt\":-1}") == Unknown
expect Commands.parse_host_control("{\"cmd\":\"tick\",\"dt\":\"01\"}") == Unknown
expect Commands.parse_host_control("{\"cmd\":\"tick\",\"interval\":\"bad\"}") == Unknown
expect Commands.is_control("pause") == Bool.True
expect Commands.is_control("not_a_control") == Bool.False
expect Commands.format_host_control(Pause) == Ok("pause")
expect Commands.format_host_control(Tick(16)) == Ok("tick 16")
expect Commands.format_host_control(Restart(42)) == Ok("restart 42")
expect Commands.format_host_control(FrameStep({ one: 1, two: 2, steps: 3 })) == Ok("frame 1 2 3")
expect Commands.format_host_control(Unknown) == Err(UnknownControl)
expect Commands.format_host_control(SettingsDelta("   ")) == Err(UnknownControl)
