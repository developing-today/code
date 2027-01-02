import vault_api.VaultApi
import widgets.AutoHints

Consumer := {}.{}

expect {
    VaultApi.note_uri("arch") == "id.vault/v1:note:arch"
        and VaultApi.wikilink(" arch ") == "[[note:arch]]"
        and VaultApi.embed_link(" arch ") == "![[note:arch]]"
}

expect {
    VaultApi.parse_note_ref("id.vault/v1:note:daily") == Ok("daily")
        and VaultApi.parse_note_ref("id.obsidian/v1:note:legacy") == Ok("legacy")
        and VaultApi.parse_note_ref("note:quick") == Ok("quick")
        and VaultApi.parse_note_ref("note: ") == Err(InvalidNoteRef)
        and VaultApi.parse_note_ref("id.issue-board/v1:issue:ID-1") == Err(InvalidNoteRef)
}

expect {
    note = { id: "z-1", title: "Zettel 1", uri: VaultApi.note_uri("z-1") }
    hint = VaultApi.to_hint(note, AutoHints.Source.Graph, "3 links")
    rec = VaultApi.to_graph_record(note, ["issue:ID-7", "page:roadmap"])
    refs = VaultApi.extract_cross_app_refs("See [[issue:ID-7]] and ![[id.obsidian/v1:note:z-1]] and [[page:roadmap]]")
    links = VaultApi.extract_note_links("A [[note:one]] B ![[note:two]]")
    hint.ref == "note:z-1"
        and hint.label == "Zettel 1"
        and hint.detail == "3 links"
        and List.map(refs, |r| r.uri) == ["id.issue-board/v1:issue:ID-7", "id.vault/v1:note:z-1", "id.workspace-pages/v1:page:roadmap"]
        and List.len(links) == 2
        and Str.contains(rec, "id.vault/v1:note:z-1\ttype\t\"note\"")
        and Str.contains(rec, "\tlinks_to\t\"issue:ID-7\"")
}

