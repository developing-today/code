## Pure difficulty, aspect-ratio, and scale cohort helpers for leaderboards.
## Enables both per-cohort boards (`diff:<d>:aspect:<w>x<h>:scale:<s>`) and
## comparable global boards via explicit integer score multipliers.
Cohort := {}.{
    Spec : {
        difficulty : Str,
        aspect_ratio : Str,
        scale_cohort : Str,
    }

    default_cohort : Spec
    default_cohort = {
        difficulty: "normal",
        aspect_ratio: "16:9",
        scale_cohort: "standard",
    }

    normalize_difficulty : Str -> Str
    normalize_difficulty = |raw| match raw {
        "easy" => "easy"
        "hard" => "hard"
        "expert" => "expert"
        "endless" => "endless"
        _ => "normal"
    }

    normalize_aspect_ratio : Str -> Str
    normalize_aspect_ratio = |raw| match raw {
        "1:1" => "1:1"
        "3:2" => "3:2"
        "4:3" => "4:3"
        "9:16" => "9:16"
        "16:9" => "16:9"
        "16:10" => "16:10"
        _ => "16:9"
    }

    normalize_scale_cohort : Str -> Str
    normalize_scale_cohort = |raw| match raw {
        "compact" => "compact"
        "large" => "large"
        "wide" => "wide"
        _ => "standard"
    }

    ## Canonical cohort board variant key safe for leaderboard partitioning.
    board_variant : Spec -> Str
    board_variant = |spec| {
        d = normalize_difficulty(spec.difficulty)
        a = Str.replace_each(normalize_aspect_ratio(spec.aspect_ratio), ":", "x")
        s = normalize_scale_cohort(spec.scale_cohort)
        "diff:${d}:aspect:${a}:scale:${s}"
    }

    ## Integer percentage multiplier used to project cohort scores onto the
    ## global comparable leaderboard (100 = 1.00x).
    score_multiplier_pct : Str -> U64
    score_multiplier_pct = |difficulty| match normalize_difficulty(difficulty) {
        "easy" => 75
        "normal" => 100
        "hard" => 150
        "expert" => 200
        "endless" => 125
        _ => 100
    }

    ## Compute a global-comparable integer score from a raw score and difficulty.
    global_comparable_score : U64, Str -> U64
    global_comparable_score = |raw_score, difficulty|
        (raw_score * score_multiplier_pct(difficulty)) / 100

    ## Render cohort JSON object fields (without outer braces) for embedding
    ## in a Roc app's `records` JSON output.
    cohort_fields_json : Spec -> Str
    cohort_fields_json = |spec| {
        d = normalize_difficulty(spec.difficulty)
        a = normalize_aspect_ratio(spec.aspect_ratio)
        s = normalize_scale_cohort(spec.scale_cohort)
        v = board_variant({ difficulty: d, aspect_ratio: a, scale_cohort: s })
        m = U64.to_str(score_multiplier_pct(d))
        "\"difficulty\":\"${d}\",\"aspect_ratio\":\"${a}\",\"scale_cohort\":\"${s}\",\"board_variant\":\"${v}\",\"score_multiplier_pct\":${m}"
    }

    ## Safely splice cohort fields before the closing `}` of a JSON object
    ## string without creating duplicate `difficulty` or `board_variant` keys.
    inject_fields_json : Str, Spec -> Str
    inject_fields_json = |raw, spec| {
        trimmed = Str.trim(raw)
        if !Str.starts_with(trimmed, "{") or !Str.ends_with(trimmed, "}") or Str.contains(trimmed, "\"board_variant\"") {
            raw
        } else {
            prefix = Str.drop_suffix(trimmed, "}")
            sep = if Str.trim(prefix) == "{" { "" } else { "," }
            d = normalize_difficulty(spec.difficulty)
            a = normalize_aspect_ratio(spec.aspect_ratio)
            s = normalize_scale_cohort(spec.scale_cohort)
            v = board_variant({ difficulty: d, aspect_ratio: a, scale_cohort: s })
            m = U64.to_str(score_multiplier_pct(d))
            diff_part = if Str.contains(trimmed, "\"difficulty\"") { "" } else { "\"difficulty\":\"${d}\"," }
            aspect_part = if Str.contains(trimmed, "\"aspect_ratio\"") { "" } else { "\"aspect_ratio\":\"${a}\"," }
            scale_part = if Str.contains(trimmed, "\"scale_cohort\"") { "" } else { "\"scale_cohort\":\"${s}\"," }
            "${prefix}${sep}${diff_part}${aspect_part}${scale_part}\"board_variant\":\"${v}\",\"score_multiplier_pct\":${m}}"
        }
    }

    ## Whether a command string requests entering endless escalating mode.
    is_endless_cmd : Str -> Bool
    is_endless_cmd = |raw| {
        s = Str.trim(raw)
        s == "endless" or s == "ENDLESS" or s == "Endless" or s == "endless_mode" or s == "endless_next"
    }

    ## Escalate wave counter without an upper cap when endless mode is active.
    endless_wave_next : Bool, U64 -> U64
    endless_wave_next = |endless_mode, current_wave|
        if endless_mode {
            if current_wave == 18446744073709551615 { current_wave } else { current_wave + 1 }
        } else {
            current_wave
        }

    ## Speed scaling percentage for endless waves (100 = baseline, +10% per wave).
    endless_speed_pct : U64 -> U64
    endless_speed_pct = |wave|
        if wave > 1000 { 10100 } else { 100 + wave * 10 }

    ## Inject `endless_mode`, `endless_wave`, and `endless_speed_pct` into JSON.
    inject_endless_json : Str, Bool, U64 -> Str
    inject_endless_json = |raw, endless_mode, wave| {
        trimmed = Str.trim(raw)
        if !Str.starts_with(trimmed, "{") or !Str.ends_with(trimmed, "}") or Str.contains(trimmed, "\"endless_mode\"") {
            raw
        } else {
            prefix = Str.drop_suffix(trimmed, "}")
            sep = if Str.trim(prefix) == "{" { "" } else { "," }
            em = if endless_mode { "true" } else { "false" }
            w = U64.to_str(wave)
            sp = U64.to_str(endless_speed_pct(wave))
            "${prefix}${sep}\"endless_mode\":${em},\"endless_wave\":${w},\"endless_speed_pct\":${sp}}"
        }
    }

    ## Parse persisted `endless_mode` flag from JSON or text snapshot (defaults to False).
    parse_endless_flag : Str -> Bool
    parse_endless_flag = |raw|
        Str.contains(raw, "\"endless_mode\":true")
        or Str.contains(raw, "\"endless_mode\": true")
        or Str.contains(raw, "|endless=1,")

    ## Wrap seed increment safely at U64.max -> 1.
    next_seed : U64 -> U64
    next_seed = |s| if s == 18446744073709551615 { 1 } else { s + 1 }

    ## Strip any `|endless=...` trailer appended to non-JSON snapshots.
    strip_endless_suffix : Str -> Str
    strip_endless_suffix = |raw|
        match Str.split_first(raw, "|endless=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }

    ## Inject lossless endless state into JSON or non-JSON snapshot when active.
    inject_endless_snapshot : Str, Bool, U64, U64 -> Str
    inject_endless_snapshot = |raw, endless_mode, wave, seed| {
        if !endless_mode {
            raw
        } else {
            trimmed = Str.trim(raw)
            w = U64.to_str(wave)
            s = U64.to_str(seed)
            if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
                if Str.contains(trimmed, "\"endless_mode\"") {
                    raw
                } else {
                    prefix = Str.drop_suffix(trimmed, "}")
                    sep = if Str.trim(prefix) == "{" { "" } else { "," }
                    "${prefix}${sep}\"endless_mode\":true,\"endless_wave\":${w},\"endless_seed\":${s}}"
                }
            } else if Str.contains(raw, "|endless=") {
                raw
            } else {
                "${raw}|endless=1,${w},${s}"
            }
        }
    }

    parse_u64_after : Str, Str -> U64
    parse_u64_after = |raw, marker|
        match Str.split_first(raw, marker) {
            Err(_) => 0
            Ok(parts) => {
                bytes = Str.to_utf8(Str.trim_start(parts.after))
                scan_digits(bytes, 0, 0)
            }
        }

    scan_digits : List(U8), U64, U64 -> U64
    scan_digits = |bytes, idx, acc|
        match List.get(bytes, idx) {
            Err(_) => acc
            Ok(b) =>
                if b >= 48 and b <= 57 {
                    digit = (b - 48).to_u64()
                    next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                    scan_digits(bytes, idx + 1, next_acc)
                } else {
                    acc
                }
        }

    ## Parse persisted `endless_wave` from JSON or text snapshot (defaults to 0).
    parse_endless_wave : Str -> U64
    parse_endless_wave = |raw|
        if Str.contains(raw, "\"endless_wave\":") {
            parse_u64_after(raw, "\"endless_wave\":")
        } else {
            parse_u64_after(raw, "|endless=1,")
        }

    ## Parse persisted `endless_seed` from JSON or text snapshot (defaults to 0).
    parse_endless_seed : Str -> U64
    parse_endless_seed = |raw|
        if Str.contains(raw, "\"endless_seed\":") {
            parse_u64_after(raw, "\"endless_seed\":")
        } else {
            match Str.split_first(raw, "|endless=1,") {
                Err(_) => 0
                Ok(parts) =>
                    match Str.split_first(parts.after, ",") {
                        Err(_) => 0
                        Ok(rest) => scan_digits(Str.to_utf8(Str.trim_start(rest.after)), 0, 0)
                    }
            }
        }
}

expect {
    dflt = Cohort.default_cohort
    hard_phone = { difficulty: "hard", aspect_ratio: "9:16", scale_cohort: "large" }
    snap = Cohort.inject_endless_snapshot("{\"score\":10}", Bool.True, 4, 99)
    Cohort.board_variant(dflt) == "diff:normal:aspect:16x9:scale:standard"
    and Cohort.board_variant(hard_phone) == "diff:hard:aspect:9x16:scale:large"
    and Cohort.normalize_difficulty("unknown") == "normal"
    and Cohort.normalize_aspect_ratio("bad") == "16:9"
    and Cohort.normalize_scale_cohort("bad") == "standard"
    and Cohort.score_multiplier_pct("easy") == 75
    and Cohort.score_multiplier_pct("hard") == 150
    and Cohort.score_multiplier_pct("expert") == 200
    and Cohort.global_comparable_score(1000, "hard") == 1500
    and Cohort.global_comparable_score(1000, "easy") == 750
    and Str.contains(Cohort.cohort_fields_json(hard_phone), "\"board_variant\":\"diff:hard:aspect:9x16:scale:large\"")
    and Cohort.inject_fields_json("{\"score\":10}", dflt) == "{\"score\":10,\"difficulty\":\"normal\",\"aspect_ratio\":\"16:9\",\"scale_cohort\":\"standard\",\"board_variant\":\"diff:normal:aspect:16x9:scale:standard\",\"score_multiplier_pct\":100}"
    and !Str.contains(Cohort.inject_fields_json("{\"difficulty\":\"hard\",\"score\":10}", hard_phone), "\"difficulty\":\"hard\",\"difficulty\"")
    and Cohort.inject_fields_json(Cohort.inject_fields_json("{\"score\":10}", dflt), dflt) == Cohort.inject_fields_json("{\"score\":10}", dflt)
    and Cohort.is_endless_cmd("endless")
    and Cohort.is_endless_cmd("  ENDLESS ")
    and !Cohort.is_endless_cmd("reset")
    and Cohort.endless_wave_next(Bool.True, 5) == 6
    and Cohort.endless_wave_next(Bool.False, 5) == 5
    and Cohort.endless_speed_pct(3) == 130
    and Cohort.next_seed(18446744073709551615) == 1
    and Cohort.parse_endless_flag(Cohort.inject_endless_json("{\"score\":1}", Bool.True, 4))
    and !Cohort.parse_endless_flag("{\"score\":1}")
    and Cohort.inject_endless_snapshot("{\"score\":10}", Bool.False, 0, 7) == "{\"score\":10}"
    and Cohort.parse_endless_flag(snap)
    and Cohort.parse_endless_wave(snap) == 4
    and Cohort.parse_endless_seed(snap) == 99
    and Cohort.parse_endless_wave("{\"score\":1}") == 0
    and Cohort.parse_endless_seed("{\"score\":1}") == 0
}
