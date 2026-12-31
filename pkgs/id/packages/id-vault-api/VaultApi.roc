import primitives.Primitives
import widgets.AutoHints

## Public cross-app contract for `vault` (formerly `obsidian`).
## Covers note refs, wikilinks (`[[note:id]]`), embeds (`![[note:id]]`), and
## `AutoHints` hint builders.
VaultApi := {}.{
    NoteRef := {
        id : Str,
        title : Str,
        uri : Str,
    }.{}

    NoteLink := {
        target_id : Str,
        embed : Bool,
        raw : Str,
    }.{}

    ## Canonical note URI: `id.vault/v1:note:<id>`.
    note_uri : Str -> Str
    note_uri = |id| Primitives.canonical_uri("vault", "note", id)

    ## Format a wikilink targeting a vault note.
    wikilink : Str -> Str
    wikilink = |id| "[[note:${Primitives.trim_ascii(id)}]]"

    ## Format a transclusion embed targeting a vault note.
    embed_link : Str -> Str
    embed_link = |id| "![[note:${Primitives.trim_ascii(id)}]]"

    ## Parse a note ref from canonical URI (`id.vault/v1:note:...`), legacy alias
    ## (`id.obsidian/v1:note:...`), or shorthand (`note:...`).
    parse_note_ref : Str -> Try(Str, [InvalidNoteRef])
    parse_note_ref = |raw| {
        trimmed = Primitives.trim_ascii(raw)
        if Str.starts_with(trimmed, "note:") {
            id = Primitives.trim_ascii(drop_prefix(trimmed, 5))
            if id == "" { Err(InvalidNoteRef) } else { Ok(id) }
        } else {
            match Primitives.parse_uri(trimmed) {
                Ok(ref) if ref.app_id == "vault" and ref.kind == "note" => Ok(ref.id)
                _ => Err(InvalidNoteRef)
            }
        }
    }

    ## Build an `AutoHints.Hint` item for a vault note.
    to_hint : NoteRef, AutoHints.Source, Str -> AutoHints.Hint
    to_hint = |note, source, detail| {
        ref: "note:${note.id}",
        label: note.title,
        source,
        detail,
    }
}

drop_prefix : Str, U64 -> Str
drop_prefix = |text, count| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if count >= len {
        ""
    } else {
        match Str.from_utf8(List.sublist(bytes, { start: count, len: len - count })) {
            Ok(s) => s
            Err(_) => ""
        }
    }
}

# --- Unit tests ---

expect {
    VaultApi.note_uri("arch-overview") == "id.vault/v1:note:arch-overview"
        and VaultApi.wikilink("arch-overview") == "[[note:arch-overview]]"
        and VaultApi.embed_link("arch-overview") == "![[note:arch-overview]]"
}

expect {
    VaultApi.parse_note_ref("id.vault/v1:note:daily") == Ok("daily")
        and VaultApi.parse_note_ref("id.obsidian/v1:note:legacy") == Ok("legacy")
        and VaultApi.parse_note_ref("note:quick") == Ok("quick")
        and VaultApi.parse_note_ref("id.issue-board/v1:issue:ID-1") == Err(InvalidNoteRef)
}

expect {
    note = { id: "zettel-1", title: "Zettel Architecture", uri: VaultApi.note_uri("zettel-1") }
    hint = VaultApi.to_hint(note, AutoHints.Source.Graph, "2 backlinks")
    hint.ref == "note:zettel-1" and hint.label == "Zettel Architecture"
}
