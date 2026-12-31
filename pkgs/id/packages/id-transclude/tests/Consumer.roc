import transclude.Transclude

Consumer := {}.{}

expect {
    d1 = Transclude.digest_str("hello")
    d2 = Transclude.digest_str("hello")
    d3 = Transclude.digest_str("world")
    d1 == d2 and d1 != d3 and List.len(Str.to_utf8(d1)) == 64
}

expect {
    body = "A @ref(target=\"id.qotd/v1:daily:quote\", z=\"2\", a=\"1\") B [[issue:ID-7]] C ![[note:arch]]"
    match Transclude.parse_directives(body) {
        Ok(dirs) =>
            List.len(dirs) == 3
                and (match List.get(dirs, 0) {
                    Ok(d) => Transclude.format_directive(d) == "@ref(target=\"id.qotd/v1:daily:quote\", a=\"1\", z=\"2\")"
                    Err(_) => Bool.False
                })
        Err(_) => Bool.False
    }
}

expect {
    sorted = Transclude.sort_args([
        { key: "b", value: "2" },
        { key: "a", value: "9" },
        { key: "a", value: "1" },
    ])
    arg_keys = List.map(sorted, |a| "${a.key}:${a.value}")
    arg_keys == ["a:1", "a:9", "b:2"]
}

expect {
    tpl_a = "Header @ref(target=\"q\", a=\"1\", b=\"2\")"
    tpl_b = "Header @ref(target=\"q\", b=\"2\", a=\"1\")"
    Transclude.canonicalize_template_body(tpl_b) == tpl_a
}

expect {
    tpl = "Quote: @ref(target=\"id.qotd/v1:daily:quote\")"
    r1 = [{ ref: "id.qotd/v1:daily:quote", target_sha: "sha1", args: [{ key: "date", value: "2026-12-31" }], content: "Day 1" }]
    r2 = [{ ref: "id.qotd/v1:daily:quote", target_sha: "sha2", args: [{ key: "date", value: "2027-01-01" }], content: "Day 2" }]
    m1 = Transclude.build_manifest(tpl, "2026-12-31", "v1", r1)
    live = Transclude.instantiate(tpl, "2026-12-31", "v1", r1)
    live_next = Transclude.reopen(live, "2027-01-01", r2)
    pinned = Transclude.pin_snapshot(live)
    pinned_next = Transclude.reopen(pinned, "2027-01-01", r2)
    edited = Transclude.edit_template(pinned, "New: @ref(target=\"id.qotd/v1:daily:quote\")")
    m1.instantiation_sha == live.manifest.instantiation_sha
        and live.rendered_body == "Quote: Day 1"
        and live_next.rendered_body == "Quote: Day 2"
        and live.manifest.instantiation_sha != live_next.manifest.instantiation_sha
        and pinned_next.rendered_body == "Quote: Day 1"
        and pinned_next.manifest.instantiation_sha == pinned.manifest.instantiation_sha
        and Str.contains(pinned.source_body, "sha=\"sha1\"")
        and edited.rendered_body == "New: Day 1"
        and (match edited.mode { Transclude.EditMode.Template => Bool.True, _ => Bool.False })
}

expect {
    ok_res = match Transclude.check_cycle("c", ["a", "b"], 2, 4) {
        Ok({}) => Bool.True
        _ => Bool.False
    }
    cyc_res = match Transclude.check_cycle("a", ["a", "b"], 2, 4) {
        Err(Transclude.ResolveError.CycleDetected(t)) => t == "a"
        _ => Bool.False
    }
    depth_res = match Transclude.check_cycle("c", ["a"], 5, 4) {
        Err(Transclude.ResolveError.MaxDepthExceeded(d)) => d == 4
        _ => Bool.False
    }
    ok_res and cyc_res and depth_res
}
