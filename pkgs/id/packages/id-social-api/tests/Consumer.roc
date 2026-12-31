import social_api.SocialApi
import widgets.AutoHints

Consumer := {}.{}

expect {
    SocialApi.surface_app_id(SocialApi.Surface.Forums) == "forums"
        and SocialApi.surface_app_id(SocialApi.Surface.Microblog) == "microblog"
        and SocialApi.surface_app_id(SocialApi.Surface.Irc) == "irc"
        and SocialApi.surface_app_id(SocialApi.Surface.PhotoFeed) == "photo-feed"
        and (match SocialApi.parse_surface("phpbb") { Ok(SocialApi.Surface.Forums) => Bool.True, _ => Bool.False })
        and (match SocialApi.parse_surface("twitter") { Ok(SocialApi.Surface.Microblog) => Bool.True, _ => Bool.False })
        and (match SocialApi.parse_surface("irc") { Ok(SocialApi.Surface.Irc) => Bool.True, _ => Bool.False })
        and (match SocialApi.parse_surface("instagram") { Ok(SocialApi.Surface.PhotoFeed) => Bool.True, _ => Bool.False })
        and (match SocialApi.parse_surface("vault") { Err(UnknownSurface) => Bool.True, _ => Bool.False })
}

expect {
    uri = SocialApi.ref_uri(SocialApi.Surface.Forums, "thread", "t-9")
    match SocialApi.parse_social_ref("id.twitter/v1:post:123") {
        Ok(r) =>
            (match r.surface { SocialApi.Surface.Microblog => Bool.True, _ => Bool.False })
                and r.kind == "post"
                and r.id == "123"
                and r.uri == "id.microblog/v1:post:123"
                and uri == "id.forums/v1:thread:t-9"
        Err(_) => Bool.False
    }
}

expect {
    (match SocialApi.parse_social_ref("id.vault/v1:note:a") { Err(InvalidSocialRef) => Bool.True, _ => Bool.False })
        and (match SocialApi.parse_social_ref("not-a-uri") { Err(InvalidSocialRef) => Bool.True, _ => Bool.False })
}

expect {
    ref = {
        surface: SocialApi.Surface.Irc,
        kind: "channel",
        id: "general",
        uri: SocialApi.ref_uri(SocialApi.Surface.Irc, "channel", "general"),
    }
    hint = SocialApi.to_hint(ref, "#general", "live", AutoHints.Source.Activity)
    hint.ref == "irc:channel:general" and hint.label == "#general" and hint.detail == "live"
}
