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

expect {
    # Re-pinning an already-pinned embed ![[target|sha=old]] produces exactly one updated sha=new.
    tpl = "Doc: ![[note:arch|sha=old]]"
    refs = [
        {
            ref: "note:arch",
            target_sha: "new",
            args: [{ key: "sha", value: "old" }, { key: "date", value: "2026-12-31" }],
            content: "Arch v2",
        },
    ]
    live = Transclude.instantiate(tpl, "2026-12-31", "v1", refs)
    pinned = Transclude.pin_snapshot(live)
    re_live = Transclude.instantiate(pinned.source_body, "2027-01-01", "v1", [{ ref: "note:arch", target_sha: "newer", args: [{ key: "date", value: "2027-01-01" }], content: "Arch v3" }])
    re_pinned = Transclude.pin_snapshot(re_live)
    live.rendered_body == "Doc: Arch v2"
        and pinned.source_body == "Doc: @ref(target=\"note:arch\", date=\"2026-12-31\", sha=\"new\")"
        and !Str.contains(pinned.source_body, "sha=\"old\"")
        and re_pinned.source_body == "Doc: @ref(target=\"note:arch\", date=\"2026-12-31\", sha=\"newer\")"
        and !Str.contains(re_pinned.source_body, "sha=\"new\"")
}

expect {
    # resolve_local_entries & resolve_for_body build real BLAKE3 ResolvedRefs from app records.
    entries = [
        { ref_id: "id.vault/v1:note:arch", content: "Core architecture", updated_date: "2026-12-31" },
        { ref_id: "id.qotd/v1:daily:quote", content: "Simplicity is prerequisite for reliability.", updated_date: "2026-12-31" },
        { ref_id: "id.vault/v1:note:unused", content: "Unreferenced note", updated_date: "2026-12-31" },
    ]
    all_resolved = Transclude.resolve_local_entries(entries)
    tpl = "Top: @ref(target=\"id.qotd/v1:daily:quote\", date=\"2026-12-31\")\nRef: ![[id.vault/v1:note:arch]]"
    scoped = Transclude.resolve_for_body(tpl, entries)
    snap = Transclude.instantiate(tpl, "2026-12-31", "v1", scoped)
    pinned = Transclude.pin_snapshot(snap)
    List.len(all_resolved) == 3
        and List.len(scoped) == 2
        and Str.contains(snap.rendered_body, "Simplicity is prerequisite for reliability.")
        and Str.contains(snap.rendered_body, "Core architecture")
        and Str.contains(pinned.source_body, "sha=\"")
}

expect {
    # Regression: multi-ref re-pinning and escaped-before-live directives across @ref and ![[...]].
    multi_tpl = "A=@ref(target=\"qotd\", mode=\"short\", sha=\"old1\") B=@ref(target=\"qotd\", mode=\"full\", sha=\"old2\")"
    ref_short = { ref: "qotd", target_sha: "sha_short_new", args: [{ key: "mode", value: "short" }], content: "SHORT" }
    ref_full = { ref: "qotd", target_sha: "sha_full_new", args: [{ key: "mode", value: "full" }], content: "FULL" }
    multi_snap = Transclude.instantiate(multi_tpl, "2026-12-31", "v1", [ref_short, ref_full])
    multi_pin = Transclude.pin_snapshot(multi_snap)

    live_ref = [{ ref: "quote:today", target_sha: "sha_live", args: [], content: "LIVE_QUOTE" }]
    esc_at_snap = Transclude.instantiate("Example \\@ref(target=\"quote:today\") -> Live @ref(target=\"quote:today\")", "2026-12-31", "v1", live_ref)
    esc_at_pin = Transclude.pin_snapshot(esc_at_snap)
    esc_emb_snap = Transclude.instantiate("Example \\![[quote:today]] -> Live ![[quote:today]]", "2026-12-31", "v1", live_ref)
    esc_emb_pin = Transclude.pin_snapshot(esc_emb_snap)

    multi_snap.rendered_body == "A=SHORT B=FULL"
        and multi_pin.source_body == "A=@ref(target=\"qotd\", mode=\"short\", sha=\"sha_short_new\") B=@ref(target=\"qotd\", mode=\"full\", sha=\"sha_full_new\")"
        and esc_at_snap.rendered_body == "Example \\@ref(target=\"quote:today\") -> Live LIVE_QUOTE"
        and esc_at_pin.source_body == "Example \\@ref(target=\"quote:today\") -> Live @ref(target=\"quote:today\", sha=\"sha_live\")"
        and esc_emb_snap.rendered_body == "Example \\![[quote:today]] -> Live LIVE_QUOTE"
        and esc_emb_pin.source_body == "Example \\![[quote:today]] -> Live @ref(target=\"quote:today\", sha=\"sha_live\")"
}

expect {
    # Regression (single-pass scanner): substituted content from directive A must never
    # falsely escape adjacent directive B (trailing `\`) or be re-substituted when A's
    # content contains literal directive text matching B.
    bs_refs = [
        { ref: "a", target_sha: "sa", args: [], content: "path\\" },
        { ref: "b", target_sha: "sb", args: [], content: "OK_B" },
    ]
    bs_snap = Transclude.instantiate("@ref(target=\"a\")@ref(target=\"b\")", "2027-01-02", "v1", bs_refs)
    bs_pin = Transclude.pin_snapshot(bs_snap)

    lit_refs = [
        { ref: "a", target_sha: "sa", args: [], content: "literal @ref(target=\"b\") here" },
        { ref: "b", target_sha: "sb", args: [], content: "REPLACED_B" },
    ]
    lit_snap = Transclude.instantiate("@ref(target=\"a\") | @ref(target=\"b\")", "2027-01-02", "v1", lit_refs)
    lit_pin = Transclude.pin_snapshot(lit_snap)

    # Multi-ref re-pinning where pinned directive A contains text similar to directive B,
    # plus mixed @ref and ![[...]] embeds.
    repin_tpl = "@ref(target=\"a\", sha=\"old_a\")![[b|k=v|sha=old_b]]@ref(target=\"a\", mode=\"short\", sha=\"old_a2\")"
    repin_refs = [
        { ref: "a", target_sha: "new_a", args: [], content: "A1\\" },
        { ref: "b", target_sha: "new_b", args: [{ key: "k", value: "v" }], content: "literal ![[b|k=v|sha=old_b]]" },
        { ref: "a", target_sha: "new_a2", args: [{ key: "mode", value: "short" }], content: "A2" },
    ]
    repin_snap = Transclude.instantiate(repin_tpl, "2027-01-02", "v1", repin_refs)
    repin_pin = Transclude.pin_snapshot(repin_snap)

    bs_snap.rendered_body == "path\\OK_B"
        and bs_pin.source_body == "@ref(target=\"a\", sha=\"sa\")@ref(target=\"b\", sha=\"sb\")"
        and lit_snap.rendered_body == "literal @ref(target=\"b\") here | REPLACED_B"
        and lit_pin.source_body == "@ref(target=\"a\", sha=\"sa\") | @ref(target=\"b\", sha=\"sb\")"
        and repin_snap.rendered_body == "A1\\literal ![[b|k=v|sha=old_b]]A2"
        and repin_pin.source_body == "@ref(target=\"a\", sha=\"new_a\")@ref(target=\"b\", k=\"v\", sha=\"new_b\")@ref(target=\"a\", mode=\"short\", sha=\"new_a2\")"
}



