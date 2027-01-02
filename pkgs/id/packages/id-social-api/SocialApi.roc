import primitives.Primitives
import widgets.AutoHints

## Unified public cross-app ref contract for social apps:
## - `forums` (legacy alias `phpbb`)
## - `microblog` (legacy alias `twitter`)
## - `irc`
## - `photo-feed` (legacy alias `instagram`)
SocialApi := {}.{
    Surface := [Forums, Microblog, Irc, PhotoFeed].{}

    SocialRef := {
        surface : Surface,
        kind : Str,
        id : Str,
        uri : Str,
    }.{}

    surface_app_id : Surface -> Str
    surface_app_id = |surface| match surface {
        Surface.Forums => "forums"
        Surface.Microblog => "microblog"
        Surface.Irc => "irc"
        Surface.PhotoFeed => "photo-feed"
    }

    parse_surface : Str -> Try(Surface, [UnknownSurface])
    parse_surface = |raw| match Primitives.canonical_app_id(raw) {
        "forums" => Ok(Surface.Forums)
        "microblog" => Ok(Surface.Microblog)
        "irc" => Ok(Surface.Irc)
        "photo-feed" => Ok(Surface.PhotoFeed)
        _ => Err(UnknownSurface)
    }

    ## Build canonical URI for a social app item (e.g., `id.forums/v1:thread:42`).
    ref_uri : Surface, Str, Str -> Str
    ref_uri = |surface, kind, id| {
        Primitives.canonical_uri(surface_app_id(surface), kind, id)
    }

    ## Canonical forum thread URI: `id.forums/v1:thread:<id>`.
    thread_uri : Str -> Str
    thread_uri = |id| ref_uri(Surface.Forums, "thread", id)

    ## Canonical microblog post URI: `id.microblog/v1:post:<id>`.
    post_uri : Str -> Str
    post_uri = |id| ref_uri(Surface.Microblog, "post", id)

    ## Canonical IRC channel URI: `id.irc/v1:channel:<name>`.
    channel_uri : Str -> Str
    channel_uri = |name| ref_uri(Surface.Irc, "channel", name)

    ## Canonical photo-feed photo URI: `id.photo-feed/v1:photo:<id>`.
    photo_uri : Str -> Str
    photo_uri = |id| ref_uri(Surface.PhotoFeed, "photo", id)

    ## Build a typed `SocialRef` with its canonical URI populated.
    make_ref : Surface, Str, Str -> SocialRef
    make_ref = |surface, kind, id| {
        clean_kind = Primitives.lower_ascii(Primitives.trim_ascii(kind))
        clean_id = Primitives.trim_ascii(id)
        {
            surface,
            kind: clean_kind,
            id: clean_id,
            uri: ref_uri(surface, clean_kind, clean_id),
        }
    }

    ## Parse a canonical or legacy-aliased social URI into a typed `SocialRef`.
    parse_social_ref : Str -> Try(SocialRef, [InvalidSocialRef])
    parse_social_ref = |raw| match Primitives.parse_uri(raw) {
        Ok(ref) => match parse_surface(ref.app_id) {
            Ok(surface) => Ok({ surface, kind: ref.kind, id: ref.id, uri: ref.canonical })
            Err(UnknownSurface) => Err(InvalidSocialRef)
        }
        Err(_) => Err(InvalidSocialRef)
    }

    ## Parse a canonical/legacy URI OR shorthand social ref (`thread:t-9`,
    ## `post:123`, `channel:general`, `photo:p1`, or `forums:thread:t-9`).
    parse_shorthand_ref : Str -> Try(SocialRef, [InvalidSocialRef])
    parse_shorthand_ref = |raw| {
        trimmed = Primitives.trim_ascii(raw)
        if Str.starts_with(trimmed, "id.") {
            parse_social_ref(trimmed)
        } else {
            match Str.split_first(trimmed, ":") {
                Err(_) => Err(InvalidSocialRef)
                Ok({ before: head_raw, after: rest_raw }) => {
                    head = Primitives.lower_ascii(Primitives.trim_ascii(head_raw))
                    rest = Primitives.trim_ascii(rest_raw)
                    if rest == "" {
                        Err(InvalidSocialRef)
                    } else if head == "thread" {
                        Ok(make_ref(Surface.Forums, "thread", rest))
                    } else if head == "post" {
                        Ok(make_ref(Surface.Microblog, "post", rest))
                    } else if head == "channel" {
                        Ok(make_ref(Surface.Irc, "channel", rest))
                    } else if head == "photo" {
                        Ok(make_ref(Surface.PhotoFeed, "photo", rest))
                    } else {
                        match parse_surface(head) {
                            Err(UnknownSurface) => Err(InvalidSocialRef)
                            Ok(surface) => match Str.split_first(rest, ":") {
                                Err(_) => Err(InvalidSocialRef)
                                Ok({ before: k_raw, after: id_raw }) => {
                                    ck = Primitives.lower_ascii(Primitives.trim_ascii(k_raw))
                                    cid = Primitives.trim_ascii(id_raw)
                                    if ck == "" or cid == "" {
                                        Err(InvalidSocialRef)
                                    } else {
                                        Ok(make_ref(surface, ck, cid))
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    ## Emit newline-delimited ID-graph triples (`subject\tpredicate\tjson_value`)
    ## for a social item, including optional `title` and `detail`.
    to_graph_record : SocialRef, Str, Str -> Str
    to_graph_record = |ref, title, detail| {
        app_name = surface_app_id(ref.surface)
        subject = if Primitives.trim_ascii(ref.uri) == "" { ref_uri(ref.surface, ref.kind, ref.id) } else { Primitives.trim_ascii(ref.uri) }
        base = [
            Primitives.graph_triple(subject, "type", Primitives.json_quote(ref.kind)),
            Primitives.graph_triple(subject, "surface", Primitives.json_quote(app_name)),
            Primitives.graph_triple(subject, "ref", Primitives.json_quote("${app_name}:${ref.kind}:${ref.id}")),
        ]
        title_lines = if Primitives.trim_ascii(title) == "" { [] } else { [Primitives.graph_triple(subject, "title", Primitives.json_quote(title))] }
        detail_lines = if Primitives.trim_ascii(detail) == "" { [] } else { [Primitives.graph_triple(subject, "detail", Primitives.json_quote(detail))] }
        Str.join_with(List.concat(base, List.concat(title_lines, detail_lines)), "\n")
    }

    ## Build an `AutoHints.Hint` item for a social ref.
    to_hint : SocialRef, Str, Str, AutoHints.Source -> AutoHints.Hint
    to_hint = |ref, label, detail, source| {
        ref: "${surface_app_id(ref.surface)}:${ref.kind}:${ref.id}",
        label,
        source,
        detail,
    }
}

# --- Unit tests ---

expect {
    (match SocialApi.parse_surface("phpbb") { Ok(SocialApi.Surface.Forums) => Bool.True, _ => Bool.False })
        and (match SocialApi.parse_surface("twitter") { Ok(SocialApi.Surface.Microblog) => Bool.True, _ => Bool.False })
        and (match SocialApi.parse_surface("irc") { Ok(SocialApi.Surface.Irc) => Bool.True, _ => Bool.False })
        and (match SocialApi.parse_surface("instagram") { Ok(SocialApi.Surface.PhotoFeed) => Bool.True, _ => Bool.False })
        and (match SocialApi.parse_surface("vault") { Err(UnknownSurface) => Bool.True, _ => Bool.False })
}

expect {
    SocialApi.thread_uri("t-9") == "id.forums/v1:thread:t-9"
        and SocialApi.post_uri("123") == "id.microblog/v1:post:123"
        and SocialApi.channel_uri("general") == "id.irc/v1:channel:general"
        and SocialApi.photo_uri("p-7") == "id.photo-feed/v1:photo:p-7"
        and (match SocialApi.parse_shorthand_ref("thread:t-9") {
            Ok(sr) => sr.uri == "id.forums/v1:thread:t-9"
            Err(_) => Bool.False
        })
        and (match SocialApi.parse_shorthand_ref("phpbb:thread:t-10") {
            Ok(sr) => sr.uri == "id.forums/v1:thread:t-10"
            Err(_) => Bool.False
        })
        and (match SocialApi.parse_shorthand_ref("photo:p-7") {
            Ok(sr) => sr.uri == "id.photo-feed/v1:photo:p-7"
            Err(_) => Bool.False
        })
}

expect {
    match SocialApi.parse_social_ref("id.twitter/v1:post:123") {
        Ok(r) =>
            (match r.surface { SocialApi.Surface.Microblog => Bool.True, _ => Bool.False })
                and r.kind == "post"
                and r.id == "123"
                and r.uri == "id.microblog/v1:post:123"
        Err(_) => Bool.False
    }
}

expect {
    ref = SocialApi.make_ref(SocialApi.Surface.Forums, "thread", "t-9")
    hint = SocialApi.to_hint(ref, "Release Notes", "12 replies", AutoHints.Source.Activity)
    rec = SocialApi.to_graph_record(ref, "Release Notes", "12 replies")
    ref.uri == "id.forums/v1:thread:t-9"
        and hint.ref == "forums:thread:t-9"
        and (match hint.source { AutoHints.Source.Activity => Bool.True, _ => Bool.False })
        and Str.contains(rec, "id.forums/v1:thread:t-9\ttype\t\"thread\"")
        and Str.contains(rec, "\tsurface\t\"forums\"")
        and Str.contains(rec, "\ttitle\t\"Release Notes\"")
        and Str.contains(rec, "\tdetail\t\"12 replies\"")
}
