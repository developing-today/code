## The `id.backup/v2` node backup manifest a single app instance writes:
## entries with their lengths and BLAKE3 hashes, and the manifest digest that
## `crates/id-core/src/idbundle_v2.rs` verifies.
import lib.RocJson
import hash.Blake3

Backup := {}.{
    Entry : { name : Str, media_type : Str, length : U64, blake3 : Str, kind : Str }

    ## An `instance_artifact` entry for a text file, measured and hashed as
    ## UTF-8.
    artifact : Str, Str, Str -> Entry
    artifact = |name, media_type, text| {
        bytes = Str.to_utf8(text)
        { name, media_type, length: List.len(bytes), blake3: Blake3.hash_bytes(bytes), kind: "instance_artifact" }
    }

    ## The manifest JSON for one app instance on `local-node`, created at 0,
    ## with no stores or worlds. Entries go in the order given, which must be
    ## sorted by name for the Rust verifier.
    manifest_json : Str, Str, List(Entry) -> Str
    manifest_json = |app_id, backup_id, entries| {
        manifest_digest = digest(backup_id, [app_id], entries)
        entries_json = Str.join_with(List.map(entries, |ent| "{\"name\":${RocJson.quote(ent.name)},\"media_type\":${RocJson.quote(ent.media_type)},\"length\":${ent.length.to_str()},\"blake3\":${RocJson.quote(ent.blake3)},\"kind\":${RocJson.quote(ent.kind)}}"), ",")
        "{\"schema\":${RocJson.quote(schema)},\"node_id\":${RocJson.quote(node_id)},\"backup_id\":${RocJson.quote(backup_id)},\"created_at_ms\":0,\"stores\":[],\"worlds\":[],\"instances\":[${RocJson.quote(app_id)}],\"entries\":[${entries_json}],\"manifest_digest\":${RocJson.quote(manifest_digest)}}"
    }

    ## The manifest digest: BLAKE3 over the domain, the header fields and
    ## every entry, each string length-prefixed as a little-endian U64.
    digest : Str, List(Str), List(Entry) -> Str
    digest = |backup_id, instances, entries| {
        head = List.join([
            List.append(Str.to_utf8("developing-today/id/node-backup-manifest/v2"), 0),
            prefixed(schema),
            prefixed(node_id),
            prefixed(backup_id),
            le(0),
            strings([]),
            strings([]),
            strings(instances),
            le(List.len(entries)),
        ])
        body = List.join(List.map(entries, |ent| List.join([prefixed(ent.name), prefixed(ent.media_type), le(ent.length), prefixed(ent.blake3), prefixed(ent.kind)])))
        Blake3.hash_bytes(List.concat(head, body))
    }
}

schema : Str
schema = "id.backup/v2"

node_id : Str
node_id = "local-node"

le : U64 -> List(U8)
le = |v| List.map([0, 8, 16, 24, 32, 40, 48, 56], |s| U64.shr_zf_wrap(v, s).to_u8_wrap())

prefixed : Str -> List(U8)
prefixed = |text| {
    bytes = Str.to_utf8(text)
    List.concat(le(List.len(bytes)), bytes)
}

strings : List(Str) -> List(U8)
strings = |items| List.fold(items, le(List.len(items)), |acc, item| List.concat(acc, prefixed(item)))
