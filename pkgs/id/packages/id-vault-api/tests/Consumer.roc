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
    hint.ref == "note:z-1" and hint.label == "Zettel 1" and hint.detail == "3 links"
}
