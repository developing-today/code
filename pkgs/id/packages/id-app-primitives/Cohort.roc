import Primitives
import json.JsonText

## Pure difficulty, aspect-ratio, and scale cohort helpers for leaderboards.
## Emits concise `BOARD_ID_RE`-compatible board variants:
## - `diff:<d>` when using the default viewport (`16:9` + `standard`)
## - `aspect:<w>x<h>:scale:<s>` when difficulty is `normal` with a custom viewport
## - `diff:<d>:aspect:<w>x<h>:scale:<s>` when both difficulty and viewport are custom
## Also supports faster in-game scoring on harder difficulties (`difficulty_score_bonus`)
## and comparable global leaderboard projection (`difficulty_multiplier_pct`).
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

    ## Strictly parse a difficulty name (case-insensitive, trimmed).
    parse_difficulty : Str -> Try(Str, [InvalidDifficulty])
    parse_difficulty = |raw| match Primitives.lower_ascii(Primitives.trim_ascii(raw)) {
        "easy" => Ok("easy")
        "normal" => Ok("normal")
        "hard" => Ok("hard")
        "insane" => Ok("insane")
        "expert" => Ok("expert")
        "endless" => Ok("endless")
        _ => Err(InvalidDifficulty)
    }

    normalize_difficulty : Str -> Str
    normalize_difficulty = |raw| match parse_difficulty(raw) {
        Ok(valid) => valid
        Err(InvalidDifficulty) => "normal"
    }

    normalize_aspect_ratio : Str -> Str
    normalize_aspect_ratio = |raw| match Primitives.lower_ascii(Primitives.trim_ascii(raw)) {
        "1:1" => "1:1"
        "1x1" => "1:1"
        "3:2" => "3:2"
        "3x2" => "3:2"
        "4:3" => "4:3"
        "4x3" => "4:3"
        "9:16" => "9:16"
        "9x16" => "9:16"
        "16:9" => "16:9"
        "16x9" => "16:9"
        "16:10" => "16:10"
        "16x10" => "16:10"
        "default" => "16:9"
        _ => "16:9"
    }

    normalize_scale_cohort : Str -> Str
    normalize_scale_cohort = |raw| match Primitives.lower_ascii(Primitives.trim_ascii(raw)) {
        "compact" => "compact"
        "large" => "large"
        "wide" => "wide"
        _ => "standard"
    }

    ## Construct a cohort for a selectable difficulty on the default viewport.
    cohort_for_difficulty : Str -> Spec
    cohort_for_difficulty = |difficulty| {
        difficulty: normalize_difficulty(difficulty),
        aspect_ratio: "16:9",
        scale_cohort: "standard",
    }

    ## Construct a cohort for a custom viewport (aspect ratio + scale) at normal difficulty.
    cohort_for_viewport : Str, Str -> Spec
    cohort_for_viewport = |aspect_ratio, scale_cohort| {
        difficulty: "normal",
        aspect_ratio: normalize_aspect_ratio(aspect_ratio),
        scale_cohort: normalize_scale_cohort(scale_cohort),
    }

    ## Construct a cohort with explicit difficulty, aspect ratio, and scale.
    make_cohort : Str, Str, Str -> Spec
    make_cohort = |difficulty, aspect_ratio, scale_cohort| {
        difficulty: normalize_difficulty(difficulty),
        aspect_ratio: normalize_aspect_ratio(aspect_ratio),
        scale_cohort: normalize_scale_cohort(scale_cohort),
    }

    ## Canonical `BOARD_ID_RE`-compatible cohort board variant key:
    ## - Default viewport (`16:9` / `"default"` and `standard`) -> `"diff:<d>"`
    ## - Normal difficulty + custom viewport -> `"aspect:<w>x<h>:scale:<s>"`
    ## - Custom difficulty + custom viewport -> `"diff:<d>:aspect:<w>x<h>:scale:<s>"`
    board_variant : Spec -> Str
    board_variant = |spec| {
        d = normalize_difficulty(spec.difficulty)
        a = normalize_aspect_ratio(spec.aspect_ratio)
        a_slug = Str.replace_each(a, ":", "x")
        s = normalize_scale_cohort(spec.scale_cohort)
        is_default_viewport = a == "16:9" and s == "standard"
        if is_default_viewport {
            "diff:${d}"
        } else if d == "normal" {
            "aspect:${a_slug}:scale:${s}"
        } else {
            "diff:${d}:aspect:${a_slug}:scale:${s}"
        }
    }

    ## Verify that a board variant string satisfies the expanded `BOARD_ID_RE`
    ## (`^[a-z0-9][a-z0-9_-]{0,31}(:[a-z0-9][a-z0-9_.-]{0,31}){0,5}$`) and length <= 64.
    is_valid_board_variant : Str -> Bool
    is_valid_board_variant = |candidate| {
        total_len = List.len(Str.to_utf8(candidate))
        if total_len == 0 or total_len > 64 {
            Bool.False
        } else {
            segments = Str.split_on(candidate, ":")
            seg_count = List.len(segments)
            if seg_count < 1 or seg_count > 6 {
                Bool.False
            } else {
                validate_segments(segments, 0)
            }
        }
    }

    ## Integer percentage multiplier for a difficulty tier
    ## (`easy -> 75`, `normal -> 100`, `endless -> 125`, `hard -> 150`, `insane/expert -> 200`).
    difficulty_multiplier_pct : Str -> U64
    difficulty_multiplier_pct = |difficulty| match normalize_difficulty(difficulty) {
        "easy" => 75
        "normal" => 100
        "hard" => 150
        "insane" => 200
        "expert" => 200
        "endless" => 125
        _ => 100
    }

    ## Backwards-compatible alias for `difficulty_multiplier_pct`.
    score_multiplier_pct : Str -> U64
    score_multiplier_pct = |difficulty| difficulty_multiplier_pct(difficulty)

    ## Scale in-game point awards by difficulty so harder tiers naturally score
    ## faster while remaining compatible with global leaderboards.
    ## Zero stays zero; positive awards round to nearest integer with floor 1
    ## and saturate cleanly at `U64.max` without overflow.
    difficulty_score_bonus : U64, Str -> U64
    difficulty_score_bonus = |base_points, difficulty|
        if base_points == 0 {
            0
        } else {
            scaled = scale_pct_saturating(base_points, difficulty_multiplier_pct(difficulty), 50)
            if scaled == 0 { 1 } else { scaled }
        }

    ## Compute a global-comparable integer score from a raw score and difficulty,
    ## saturating cleanly at `U64.max` without overflow.
    global_comparable_score : U64, Str -> U64
    global_comparable_score = |raw_score, difficulty|
        scale_pct_saturating(raw_score, score_multiplier_pct(difficulty), 0)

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

    ## Safely splice cohort fields before the closing `}` of a valid RFC 8259
    ## JSON object string without creating duplicate top-level keys or mutating
    ## malformed/non-object inputs.
    inject_fields_json : Str, Spec -> Str
    inject_fields_json = |raw, spec| {
        trimmed = Str.trim(raw)
        if !JsonText.is_object(trimmed) or JsonText.has_member(trimmed, "board_variant") {
            raw
        } else {
            prefix = Str.drop_suffix(trimmed, "}")
            sep = if Str.trim(prefix) == "{" { "" } else { "," }
            d = normalize_difficulty(spec.difficulty)
            a = normalize_aspect_ratio(spec.aspect_ratio)
            s = normalize_scale_cohort(spec.scale_cohort)
            v = board_variant({ difficulty: d, aspect_ratio: a, scale_cohort: s })
            m = U64.to_str(score_multiplier_pct(d))
            diff_part = if JsonText.has_member(trimmed, "difficulty") { "" } else { "\"difficulty\":\"${d}\"," }
            aspect_part = if JsonText.has_member(trimmed, "aspect_ratio") { "" } else { "\"aspect_ratio\":\"${a}\"," }
            scale_part = if JsonText.has_member(trimmed, "scale_cohort") { "" } else { "\"scale_cohort\":\"${s}\"," }
            mult_part = if JsonText.has_member(trimmed, "score_multiplier_pct") { "" } else { ",\"score_multiplier_pct\":${m}" }
            "${prefix}${sep}${diff_part}${aspect_part}${scale_part}\"board_variant\":\"${v}\"${mult_part}}"
        }
    }

    ## Whether a command string requests entering endless escalating mode.
    is_endless_cmd : Str -> Bool
    is_endless_cmd = |raw| {
        trimmed = Str.trim(raw)
        trimmed == "endless" or trimmed == "ENDLESS" or trimmed == "Endless" or trimmed == "endless_mode" or trimmed == "endless_next"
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
    next_seed = |seed_val| if seed_val == 18446744073709551615 { 1 } else { seed_val + 1 }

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
            sd = U64.to_str(seed)
            if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
                if Str.contains(trimmed, "\"endless_mode\"") {
                    raw
                } else {
                    prefix = Str.drop_suffix(trimmed, "}")
                    sep = if Str.trim(prefix) == "{" { "" } else { "," }
                    "${prefix}${sep}\"endless_mode\":true,\"endless_wave\":${w},\"endless_seed\":${sd}}"
                }
            } else if Str.contains(raw, "|endless=") {
                raw
            } else {
                "${raw}|endless=1,${w},${sd}"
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

# --- Overflow-safe integer scaling helpers ---

u64_max : U64
u64_max = 18446744073709551615

scale_pct_saturating : U64, U64, U64 -> U64
scale_pct_saturating = |value, mult, round_add| {
    if value == 0 or mult == 0 {
        0
    } else {
        q = value / 100
        r = value % 100
        if q > u64_max / mult {
            u64_max
        } else {
            whole = q * mult
            rem_term = (r * mult + round_add) / 100
            if rem_term > u64_max - whole {
                u64_max
            } else {
                whole + rem_term
            }
        }
    }
}

# --- BOARD_ID_RE validator helpers ---

validate_segments : List(Str), U64 -> Bool
validate_segments = |segments, idx| match List.get(segments, idx) {
    Err(_) => Bool.True
    Ok(seg) =>
        if is_valid_segment(seg, idx == 0) {
            validate_segments(segments, idx + 1)
        } else {
            Bool.False
        }
}

is_valid_segment : Str, Bool -> Bool
is_valid_segment = |seg, is_first| {
    bytes = Str.to_utf8(seg)
    seg_len = List.len(bytes)
    if seg_len < 1 or seg_len > 32 {
        Bool.False
    } else {
        match List.get(bytes, 0) {
            Err(_) => Bool.False
            Ok(first_b) =>
                is_lower_alnum(first_b)
                    and List.all(bytes, |ch| {
                        is_lower_alnum(ch) or ch == 95 or ch == 45 or (!is_first and ch == 46)
                    })
        }
    }
}

is_lower_alnum : U8 -> Bool
is_lower_alnum = |b| (b >= 97 and b <= 122) or (b >= 48 and b <= 57)

# --- Unit tests ---

expect {
    # Concise BOARD_ID_RE-compliant board_variant across 2-, 4-, and 6-segment cases.
    dflt = Cohort.default_cohort
    easy_dflt = Cohort.cohort_for_difficulty("easy")
    hard_dflt = Cohort.cohort_for_difficulty("hard")
    insane_dflt = Cohort.cohort_for_difficulty("INSANE")
    default_aspect = { difficulty: "hard", aspect_ratio: "default", scale_cohort: "standard" }
    phone_compact = Cohort.cohort_for_viewport("9:16", "compact")
    pacifism_std = Cohort.cohort_for_viewport("3:2", "standard")
    hard_phone = Cohort.make_cohort("hard", "9:16", "large")
    all_variants = [
        Cohort.board_variant(dflt),
        Cohort.board_variant(easy_dflt),
        Cohort.board_variant(hard_dflt),
        Cohort.board_variant(insane_dflt),
        Cohort.board_variant(default_aspect),
        Cohort.board_variant(phone_compact),
        Cohort.board_variant(pacifism_std),
        Cohort.board_variant(hard_phone),
    ]
    Cohort.board_variant(dflt) == "diff:normal"
        and Cohort.board_variant(easy_dflt) == "diff:easy"
        and Cohort.board_variant(hard_dflt) == "diff:hard"
        and Cohort.board_variant(insane_dflt) == "diff:insane"
        and Cohort.board_variant(default_aspect) == "diff:hard"
        and Cohort.board_variant(phone_compact) == "aspect:9x16:scale:compact"
        and Cohort.board_variant(pacifism_std) == "aspect:3x2:scale:standard"
        and Cohort.board_variant(hard_phone) == "diff:hard:aspect:9x16:scale:large"
        and List.all(all_variants, Cohort.is_valid_board_variant)
        and List.all(all_variants, |v| !Str.contains(v, "::") and !Str.contains(v, "16:9") and !Str.contains(v, "9:16") and !Str.contains(v, "3:2"))
        and !Cohort.is_valid_board_variant("diff::normal")
        and !Cohort.is_valid_board_variant("diff:hard:aspect:16:9:scale:standard")
        and !Cohort.is_valid_board_variant("Diff:Normal")
        and !Cohort.is_valid_board_variant("a:b:c:d:e:f:g")
}

expect {
    # Exhaustive 6 x 6 x 4 = 144 combinations of (difficulty, aspect_ratio, scale_cohort)
    # must all emit valid BOARD_ID_RE variants with zero raw-colon ratios or double colons.
    diffs = ["easy", "normal", "hard", "insane", "expert", "endless"]
    aspects = ["1:1", "3:2", "4:3", "9:16", "16:9", "16:10"]
    scales = ["compact", "standard", "large", "wide"]
    List.all(diffs, |d|
        List.all(aspects, |a|
            List.all(scales, |s| {
                bv = Cohort.board_variant({ difficulty: d, aspect_ratio: a, scale_cohort: s })
                Cohort.is_valid_board_variant(bv)
                    and !Str.contains(bv, "::")
                    and !Str.contains(bv, a)
            }),
        ),
    )
}

expect {
    # Strict difficulty parsing, multipliers, faster hard scoring, and JSON field injection.
    dflt = Cohort.default_cohort
    hard_phone = Cohort.make_cohort("hard", "9:16", "large")
    insane_spec = Cohort.cohort_for_difficulty("insane")
    snap = Cohort.inject_endless_snapshot("{\"score\":10}", Bool.True, 4, 99)
    Cohort.parse_difficulty("  Hard ") == Ok("hard")
        and Cohort.parse_difficulty("insane") == Ok("insane")
        and Cohort.parse_difficulty("bogus") == Err(InvalidDifficulty)
        and Cohort.normalize_difficulty("unknown") == "normal"
        and Cohort.normalize_aspect_ratio("bad") == "16:9"
        and Cohort.normalize_aspect_ratio("9x16") == "9:16"
        and Cohort.normalize_scale_cohort("bad") == "standard"
        and Cohort.difficulty_multiplier_pct("easy") == 75
        and Cohort.difficulty_multiplier_pct("normal") == 100
        and Cohort.difficulty_multiplier_pct("hard") == 150
        and Cohort.difficulty_multiplier_pct("insane") == 200
        and Cohort.score_multiplier_pct("expert") == 200
        and Cohort.difficulty_score_bonus(0, "insane") == 0
        and Cohort.difficulty_score_bonus(100, "easy") == 75
        and Cohort.difficulty_score_bonus(100, "normal") == 100
        and Cohort.difficulty_score_bonus(100, "hard") == 150
        and Cohort.difficulty_score_bonus(100, "insane") == 200
        and Cohort.difficulty_score_bonus(1, "hard") == 2
        and Cohort.difficulty_score_bonus(1, "easy") == 1
        and Cohort.global_comparable_score(1000, "hard") == 1500
        and Cohort.global_comparable_score(1000, "easy") == 750
        and Str.contains(Cohort.cohort_fields_json(hard_phone), "\"board_variant\":\"diff:hard:aspect:9x16:scale:large\"")
        and Str.contains(Cohort.cohort_fields_json(insane_spec), "\"board_variant\":\"diff:insane\"")
        and Cohort.inject_fields_json("{\"score\":10}", dflt) == "{\"score\":10,\"difficulty\":\"normal\",\"aspect_ratio\":\"16:9\",\"scale_cohort\":\"standard\",\"board_variant\":\"diff:normal\",\"score_multiplier_pct\":100}"
        and Cohort.inject_fields_json("{\"score\":10}", hard_phone) == "{\"score\":10,\"difficulty\":\"hard\",\"aspect_ratio\":\"9:16\",\"scale_cohort\":\"large\",\"board_variant\":\"diff:hard:aspect:9x16:scale:large\",\"score_multiplier_pct\":150}"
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

expect {
    # RFC 8259 JSON-aware inject_fields_json: malformed strings stay untouched,
    # nested keys do not shadow top-level injection, and unicode-escaped keys are not duplicated.
    dflt = Cohort.default_cohort
    hard = Cohort.cohort_for_difficulty("hard")
    nested_bv = "{\"meta\":{\"board_variant\":\"diff:easy\",\"difficulty\":\"easy\"},\"score\":10}"
    injected_nested = Cohort.inject_fields_json(nested_bv, hard)
    unicode_diff = "{\"\\u0064ifficulty\":\"easy\",\"score\":10}"
    injected_unicode = Cohort.inject_fields_json(unicode_diff, dflt)
    unicode_bv = "{\"\\u0062oard_variant\":\"diff:easy\",\"score\":10}"
    Cohort.inject_fields_json("{\"a\":1}{\"b\":2}", dflt) == "{\"a\":1}{\"b\":2}"
        and Cohort.inject_fields_json("{\"score\":10,}", dflt) == "{\"score\":10,}"
        and Cohort.inject_fields_json("{broken}", dflt) == "{broken}"
        and Cohort.inject_fields_json("[1,2]", dflt) == "[1,2]"
        and JsonText.is_object(injected_nested)
        and JsonText.member_plain(injected_nested, "board_variant") == Ok("diff:hard")
        and JsonText.member_plain(injected_nested, "difficulty") == Ok("hard")
        and JsonText.is_object(injected_unicode)
        and List.len(List.keep_if(JsonText.keys(injected_unicode), |k| k == "difficulty")) == 1
        and JsonText.member_plain(injected_unicode, "difficulty") == Ok("easy")
        and JsonText.member_plain(injected_unicode, "board_variant") == Ok("diff:normal")
        and Cohort.inject_fields_json(unicode_bv, hard) == unicode_bv
}

expect {
    # Overflow-safe difficulty_score_bonus & global_comparable_score across U64.max boundaries.
    max_u64 = 18446744073709551615
    half_max = 9223372036854775807
    Cohort.difficulty_score_bonus(92233720368547758, "insane") == 184467440737095516
        and Cohort.difficulty_score_bonus(half_max, "insane") == 18446744073709551614
        and Cohort.difficulty_score_bonus(half_max + 1, "insane") == max_u64
        and Cohort.difficulty_score_bonus(max_u64, "insane") == max_u64
        and Cohort.difficulty_score_bonus(max_u64, "hard") == max_u64
        and Cohort.difficulty_score_bonus(max_u64, "endless") == max_u64
        and Cohort.difficulty_score_bonus(max_u64, "normal") == max_u64
        and Cohort.difficulty_score_bonus(max_u64, "easy") == 13835058055282163711
        and Cohort.global_comparable_score(92233720368547758, "insane") == 184467440737095516
        and Cohort.global_comparable_score(half_max, "insane") == 18446744073709551614
        and Cohort.global_comparable_score(half_max + 1, "insane") == max_u64
        and Cohort.global_comparable_score(max_u64, "insane") == max_u64
        and Cohort.global_comparable_score(max_u64, "hard") == max_u64
        and Cohort.global_comparable_score(max_u64, "normal") == max_u64
        and Cohort.global_comparable_score(max_u64, "easy") == 13835058055282163711
}


