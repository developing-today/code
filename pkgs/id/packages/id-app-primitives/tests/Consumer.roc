import primitives.Primitives
import primitives.OptionalCap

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

