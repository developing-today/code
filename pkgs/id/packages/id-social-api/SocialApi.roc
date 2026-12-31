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

    ## Parse a canonical or legacy-aliased social URI into a typed `SocialRef`.
    parse_social_ref : Str -> Try(SocialRef, [InvalidSocialRef])
    parse_social_ref = |raw| match Primitives.parse_uri(raw) {
        Ok(ref) => match parse_surface(ref.app_id) {
            Ok(surface) => Ok({ surface, kind: ref.kind, id: ref.id, uri: ref.canonical })
            Err(UnknownSurface) => Err(InvalidSocialRef)
        }
        Err(_) => Err(InvalidSocialRef)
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
    uri = SocialApi.ref_uri(SocialApi.Surface.Forums, "thread", "t-9")
    ref = { surface: SocialApi.Surface.Forums, kind: "thread", id: "t-9", uri }
    hint = SocialApi.to_hint(ref, "Release Notes", "12 replies", AutoHints.Source.Activity)
    uri == "id.forums/v1:thread:t-9"
        and hint.ref == "forums:thread:t-9"
        and (match hint.source { AutoHints.Source.Activity => Bool.True, _ => Bool.False })
}
