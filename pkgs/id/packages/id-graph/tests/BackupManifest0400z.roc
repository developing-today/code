import graph.Backup

BackupManifest0400z := {}.{}

# Backup.artifact measures exact UTF-8 byte length and emits a 64-char BLAKE3 hex digest.
expect {
    empty = Backup.artifact("empty.txt", "text/plain", "")
    ascii = Backup.artifact("notes.md", "text/markdown", "hello")
    utf8 = Backup.artifact("utf8.txt", "text/plain", "é")
    empty.length == 0
        and empty.kind == "instance_artifact"
        and List.len(Str.to_utf8(empty.blake3)) == 64
        and ascii.length == 5
        and utf8.length == 2
        and empty.blake3 != ascii.blake3
        and ascii.blake3 != utf8.blake3
}

# Backup.digest is deterministic and sensitive to backup_id, instances, and entry ordering.
expect {
    e1 = Backup.artifact("a.json", "application/json", "{}")
    e2 = Backup.artifact("b.json", "application/json", "[]")
    d_base = Backup.digest("bk-1", ["app-a"], [e1, e2])
    d_same = Backup.digest("bk-1", ["app-a"], [e1, e2])
    d_diff_id = Backup.digest("bk-2", ["app-a"], [e1, e2])
    d_diff_inst = Backup.digest("bk-1", ["app-b"], [e1, e2])
    d_swapped = Backup.digest("bk-1", ["app-a"], [e2, e1])
    d_empty = Backup.digest("bk-1", ["app-a"], [])
    d_base == d_same
        and List.len(Str.to_utf8(d_base)) == 64
        and d_base != d_diff_id
        and d_base != d_diff_inst
        and d_base != d_swapped
        and d_base != d_empty
}

# Backup.manifest_json is deterministic and reflects entry changes in its serialized output.
expect {
    a = Backup.artifact("alpha.txt", "text/plain", "one")
    b = Backup.artifact("beta.txt", "text/plain", "two")
    j1 = Backup.manifest_json("app-1", "bk-001", [a, b])
    j2 = Backup.manifest_json("app-1", "bk-001", [a, b])
    j_other = Backup.manifest_json("app-1", "bk-001", [a])
    j_empty = Backup.manifest_json("app-1", "bk-001", [])
    j1 == j2
        and j1 != j_other
        and j_other != j_empty
        and List.len(Str.to_utf8(j1)) > List.len(Str.to_utf8(j_other))
        and List.len(Str.to_utf8(j_other)) > List.len(Str.to_utf8(j_empty))
}
