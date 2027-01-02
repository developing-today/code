import primitives.Cohort
import primitives.OptionalCap
import primitives.Primitives

Consumer := {}.{}

expect {
    Primitives.canonical_app_id("obsidian") == "vault"
        and Primitives.canonical_app_id("JIRA") == "issue-board"
        and Primitives.canonical_app_id("notion") == "workspace-pages"
        and Primitives.canonical_app_id("phpbb") == "forums"
        and Primitives.canonical_app_id("twitter") == "microblog"
        and Primitives.canonical_app_id("instagram") == "photo-feed"
        and Primitives.canonical_app_id("pastebin") == "paste-vault"
        and Primitives.canonical_app_id("pastebin-snippet") == "snippet-share"
        and Primitives.canonical_app_id(" qotd ") == "qotd"
}

expect {
    Primitives.canonical_uri("obsidian", "NOTE", " daily-log ") == "id.vault/v1:note:daily-log"
        and Primitives.canonicalize_uri("id.jira/v1:issue:ID-42") == "id.issue-board/v1:issue:ID-42"
        and Primitives.canonicalize_uri("not-a-uri") == "not-a-uri"
}

expect {
    match Primitives.parse_uri("id.notion/v1:page:arch") {
        Ok(ref) =>
            ref.app_id == "workspace-pages"
                and ref.version == "v1"
                and ref.kind == "page"
                and ref.id == "arch"
                and ref.canonical == "id.workspace-pages/v1:page:arch"
        Err(_) => Bool.False
    }
}

is_invalid_uri : Try(Primitives.AppRef, [InvalidUri]) -> Bool
is_invalid_uri = |res| match res {
    Err(InvalidUri) => Bool.True
    Ok(_) => Bool.False
}

expect {
    is_invalid_uri(Primitives.parse_uri("bad"))
        and is_invalid_uri(Primitives.parse_uri("id./v1:note:a"))
        and is_invalid_uri(Primitives.parse_uri("id.vault/:note:a"))
        and is_invalid_uri(Primitives.parse_uri("id.vault/v1::a"))
        and is_invalid_uri(Primitives.parse_uri("id.vault/v1:note:"))
}

expect {
    h1 = Primitives.hash_seed("2026-12-31")
    h2 = Primitives.hash_seed("2026-12-31")
    h3 = Primitives.hash_seed("2027-01-01")
    h1 == h2 and h1 != h3 and h1 < 1000000007
}

expect {
    Primitives.normalize_slug("  Hello, World! 2026  ") == Ok("hello-world-2026")
        and Primitives.normalize_slug("!!!") == Err(Empty)
        and Primitives.normalize_slug_or("!!!", "untitled") == "untitled"
        and Primitives.normalize_slug_or("My Note", "untitled") == "my-note"
}

expect {
    Primitives.extract_refs("See [[issue:ID-1]] and ![[note:daily]] plus \\[[escaped]] and [[]]")
        == ["issue:ID-1", "note:daily"]
}

expect {
    Primitives.lower_ascii("AbC-123") == "abc-123"
        and Primitives.trim_ascii(" \t\r\nhi \t\n") == "hi"
        and Primitives.json_quote("a\"b") == "\"a\\\"b\""
        and Primitives.graph_triple("id.qotd/v1:daily:2026-12-31", "type", "\"daily\"") == "id.qotd/v1:daily:2026-12-31\ttype\t\"daily\""
}

expect {
    g : [Granted(Str), Refused({ code : Str }), Unavailable]
    g = Granted("ok")
    r : [Granted(Str), Refused({ code : Str }), Unavailable]
    r = Refused({ code: "denied" })
    u : [Granted(Str), Refused({ code : Str }), Unavailable]
    u = Unavailable

    OptionalCap.with_optional(g, |v| Str.concat("got:", v), "fallback") == "got:ok"
        and OptionalCap.with_optional(r, |v| Str.concat("got:", v), "fallback") == "fallback"
        and OptionalCap.with_optional(u, |v| Str.concat("got:", v), "fallback") == "fallback"
        and OptionalCap.when_granted(g, |v| v, "none") == "ok"
        and OptionalCap.when_granted(r, |v| v, "none") == "none"
        and OptionalCap.fallback_on_refused(g, "default") == "ok"
        and OptionalCap.fallback_on_refused(r, "default") == "default"
        and OptionalCap.fallback_on_refused(u, "default") == "default"
        and OptionalCap.is_granted(g)
        and Bool.not(OptionalCap.is_granted(r))
        and Bool.not(OptionalCap.is_granted(u))
        and OptionalCap.fallback_on_refused(OptionalCap.from_try(Ok("yes")), "no") == "yes"
        and OptionalCap.fallback_on_refused(OptionalCap.from_try(Err("boom")), "no") == "no"
}

expect {
    # Consumer test for WANTS_PROTOCOL §3 OptionalCap refusal handling & multi-cap suppression.
    ev_sub = "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}"
    ev_req = "{\"cap\":\"result\",\"id\":\"r0\",\"ok\":false,\"error\":\"unavailable\"}"
    ev_ok = "{\"cap\":\"result\",\"id\":\"r1\",\"ok\":true,\"value\":{\"items\":[]}}"
    step1 = OptionalCap.handle_cap_event([], ev_sub)
    step2 = OptionalCap.handle_cap_event(step1.refused_caps, ev_req)
    step3 = OptionalCap.handle_cap_event(step2.refused_caps, "jump")
    wants_in = "{\"v\":1,\"subscribe\":[\"time.tick:100\",\"players\"],\"requests\":[{\"id\":\"r0\",\"cap\":\"search.atlas\",\"args\":{}},{\"id\":\"r1\",\"cap\":\"hints.suggest\",\"args\":{}}]}"
    wants_out = OptionalCap.filter_wants_caps(step2.refused_caps, wants_in)
    wants_built = OptionalCap.wants_unless_refused(
        step2.refused_caps,
        ["time.tick:100", "players"],
        [{ id: "r1", cap: "hints.suggest", args_json: "{\"q\":\"hi\"}" }],
    )
    step1.handled
        and Str.contains(step1.notice, "Step mode")
        and step2.handled
        and !step3.handled
        and (match OptionalCap.parse_cap_event(ev_ok) { Granted(id, val) => id == "r1" and val == "{\"items\":[]}", _ => Bool.False })
        and (match OptionalCap.parse_cap_event("jump") { NotCapEvent => Bool.True, _ => Bool.False })
        and OptionalCap.is_refused(step2.refused_caps, "time.tick")
        and OptionalCap.guard_wants_for_cap(step2.refused_caps, "time.tick", wants_in) == "{}"
        and OptionalCap.guard_optional_wants(step2.refused_caps, "players", "{\"v\":1}") == "{\"v\":1}"
        and !Str.contains(wants_out, "time.tick")
        and !Str.contains(wants_out, "search.atlas")
        and Str.contains(wants_out, "\"players\"")
        and Str.contains(wants_out, "\"hints.suggest\"")
        and Str.contains(wants_built, "\"players\"")
        and Str.contains(wants_built, "\"hints.suggest\"")
}

expect {
    # Consumer test for Cohort BOARD_ID_RE variants, difficulty scoring, and dynamic JSON injection.
    easy_c = Cohort.cohort_for_difficulty("easy")
    insane_c = Cohort.cohort_for_difficulty("insane")
    portrait_c = Cohort.cohort_for_viewport("9:16", "compact")
    combo_c = Cohort.make_cohort("hard", "3:2", "large")
    injected = Cohort.inject_fields_json("{\"score\":500}", portrait_c)
    Cohort.board_variant(Cohort.default_cohort) == "diff:normal"
        and Cohort.board_variant(easy_c) == "diff:easy"
        and Cohort.board_variant(insane_c) == "diff:insane"
        and Cohort.board_variant(portrait_c) == "aspect:9x16:scale:compact"
        and Cohort.board_variant(combo_c) == "diff:hard:aspect:3x2:scale:large"
        and Cohort.is_valid_board_variant(Cohort.board_variant(combo_c))
        and Cohort.parse_difficulty("INSANE") == Ok("insane")
        and Cohort.parse_difficulty("invalid") == Err(InvalidDifficulty)
        and Cohort.difficulty_multiplier_pct("insane") == 200
        and Cohort.difficulty_score_bonus(50, "hard") == 75
        and Str.contains(injected, "\"board_variant\":\"aspect:9x16:scale:compact\"")
        and Str.contains(injected, "\"aspect_ratio\":\"9:16\"")
}

expect {
    # Regression: OptionalCap must ignore live form.result field_invalid retries and notes ok:false deliveries,
    # and must not match degenerate colon-prefixed empty families.
    form_ev = "{\"cap\":\"form.result\",\"form_id\":\"f1\",\"ok\":false,\"error\":\"bad_args\",\"reason\":\"field_invalid\",\"presentation_token\":\"tok1\"}"
    notes_ev = "{\"cap\":\"notes\",\"ok\":false,\"items\":[]}"
    h_form = OptionalCap.handle_cap_event([], form_ev)
    h_notes = OptionalCap.handle_cap_event([], notes_ev)
    !h_form.handled
        and List.is_empty(h_form.refused_caps)
        and !h_notes.handled
        and List.is_empty(h_notes.refused_caps)
        and !OptionalCap.is_refused([":100"], ":200")
}

expect {
    # Regression: Cohort JSON-aware inject_fields_json and overflow-safe score scaling up to U64.max.
    dflt = Cohort.default_cohort
    hard = Cohort.cohort_for_difficulty("hard")
    max_u64 = 18446744073709551615
    nested = Cohort.inject_fields_json("{\"meta\":{\"board_variant\":\"diff:easy\"},\"score\":10}", hard)
    unicode_key = Cohort.inject_fields_json("{\"\\u0064ifficulty\":\"easy\",\"score\":10}", dflt)
    Cohort.inject_fields_json("{\"a\":1}{\"b\":2}", dflt) == "{\"a\":1}{\"b\":2}"
        and Cohort.inject_fields_json("{\"score\":10,}", dflt) == "{\"score\":10,}"
        and Cohort.inject_fields_json("{broken}", dflt) == "{broken}"
        and Str.contains(nested, "\"board_variant\":\"diff:hard\"")
        and Str.contains(nested, "\"difficulty\":\"hard\"")
        and !Str.contains(unicode_key, "\"difficulty\":\"normal\"")
        and Str.contains(unicode_key, "\"board_variant\":\"diff:normal\"")
        and Cohort.difficulty_score_bonus(92233720368547758, "insane") == 184467440737095516
        and Cohort.difficulty_score_bonus(max_u64, "insane") == max_u64
        and Cohort.global_comparable_score(max_u64, "insane") == max_u64
        and Cohort.global_comparable_score(max_u64, "easy") == 13835058055282163711
}



