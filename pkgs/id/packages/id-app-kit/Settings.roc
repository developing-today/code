import lib.RocJson
import foundation.Decimal
import foundation.Tokens

## Declarative settings schemas, validated patches, cohort digests, and JSON codecs.
Settings := {}.{
    FieldKind : [
        BoolField(Bool),
        IntRangeField({ default : I64, min : I64, max : I64 }),
        EnumField({ default : Str, options : List(Str) }),
        TextField({ default : Str, max_bytes : U64 }),
    ]

    Field : { key : Str, label : Str, kind : FieldKind, affects_cohort : Bool }
    SettingValue : [BoolVal(Bool), IntVal(I64), StrVal(Str)]
    Entry : { key : Str, value : SettingValue }

    ## Hard upper bound on UTF-8 bytes accepted by apply_patch.
    max_patch_bytes : U64
    max_patch_bytes = 4096

    ## Materialize the default Entry list in schema order.
    defaults : List(Field) -> List(Entry)
    defaults = |schema| List.map(schema, |field| { key: field.key, value: default_value(field.kind) })

    ## Apply a JSON object patch (e.g. "{\"mode\":\"endurance\"}") or key=value pairs
    ## against the declared schema, validating every field and type cleanly.
    apply_patch : List(Field), List(Entry), Str -> Try(List(Entry), [InvalidSettings, UnknownField(Str), InvalidValue(Str)])
    apply_patch = |schema, current, raw| {
        if Str.count_utf8_bytes(raw) > 4096 {
            Err(InvalidSettings)
        } else {
            trimmed = Str.trim(raw)
            if trimmed == "" {
                Err(InvalidSettings)
            } else {
                baseline = sync_with_schema(schema, current)
                if Str.starts_with(trimmed, "{") {
                    apply_json_patch(schema, baseline, trimmed)
                } else {
                    apply_kv_patch(schema, baseline, trimmed)
                }
            }
        }
    }

    ## Encode the declared schema as canonical JSON for host introspection.
    encode_schema_json : List(Field) -> Str
    encode_schema_json = |schema| {
        items = List.map(schema, encode_field_json)
        match RocJson.encode_document(RocJson.Array(items)) {
            Ok(text) => text
            Err(_) => "[]"
        }
    }

    ## Encode current settings entries as a lexically key-sorted JSON object.
    encode_settings_json : List(Entry) -> Str
    encode_settings_json = |entries| {
        match RocJson.encode_document(settings_roc_json(entries)) {
            Ok(text) => text
            Err(_) => "{}"
        }
    }

    ## Encode a versioned settings delta payload {"rev":..., "settings":{...}}.
    encode_delta_json : U64, List(Entry) -> Str
    encode_delta_json = |rev, entries| {
        payload = RocJson.Object([
            { key: "rev", value: RocJson.Number(U64.to_str(rev)) },
            { key: "settings", value: settings_roc_json(entries) },
        ])
        match RocJson.encode_document(payload) {
            Ok(text) => text
            Err(_) => "{}"
        }
    }

    ## Build a deterministic canonical cohort identifier from schema fields where
    ## affects_cohort == Bool.True, sorted lexically so cosmetic settings never split cohorts.
    compute_cohort : List(Field), List(Entry) -> Str
    compute_cohort = |schema, entries| {
        current = sync_with_schema(schema, entries)
        affecting = List.keep_if(current, |entry| match find_field(schema, entry.key) {
            Ok(field) => field.affects_cohort
            Err(_) => Bool.False
        })
        ordered = sort_entries(affecting)
        if List.is_empty(ordered) {
            "default"
        } else {
            Str.join_with(List.map(ordered, |entry| "${entry.key}=${value_label(entry.value)}"), "|")
        }
    }

    get_bool : List(Entry), Str, Bool -> Bool
    get_bool = |entries, key, fallback| match find_entry(entries, key) {
        Ok({ key: _, value: BoolVal(b) }) => b
        _ => fallback
    }

    get_int : List(Entry), Str, I64 -> I64
    get_int = |entries, key, fallback| match find_entry(entries, key) {
        Ok({ key: _, value: IntVal(v) }) => v
        _ => fallback
    }

    get_str : List(Entry), Str, Str -> Str
    get_str = |entries, key, fallback| match find_entry(entries, key) {
        Ok({ key: _, value: StrVal(s) }) => s
        _ => fallback
    }

    ## Return schema-ordered keys whose current value differs from the schema default.
    dirty_keys : List(Field), List(Entry) -> List(Str)
    dirty_keys = |schema, entries| {
        current = sync_with_schema(schema, entries)
        List.fold(schema, [], |acc, field| {
            expected = default_value(field.kind)
            actual = match find_entry(current, field.key) {
                Ok(entry) => entry.value
                Err(_) => expected
            }
            if actual == expected { acc } else { List.append(acc, field.key) }
        })
    }

    ## True when every declared schema field currently matches its default value.
    is_default : List(Field), List(Entry) -> Bool
    is_default = |schema, entries| List.is_empty(Settings.dirty_keys(schema, entries))

    ## Reset one declared schema field back to its default while preserving other entries.
    reset_field : List(Field), List(Entry), Str -> Try(List(Entry), [UnknownField(Str)])
    reset_field = |schema, current, key| match find_field(schema, key) {
        Err(_) => Err(UnknownField(key))
        Ok(field) => {
            baseline = sync_with_schema(schema, current)
            Ok(upsert_entry(baseline, key, default_value(field.kind)))
        }
    }

    ## Report whether a key is declared in the settings schema.
    has_field : List(Field), Str -> Bool
    has_field = |schema, key| match find_field(schema, key) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## Return schema-ordered keys that contribute to cohort identity.
    ## Number of declared fields in the settings schema.
    field_count : List(Field) -> U64
    field_count = |schema| List.len(schema)

    ## Return schema-ordered keys that contribute to cohort identity.
    cohort_keys : List(Field) -> List(Str)
    cohort_keys = |schema| List.fold(schema, [], |acc, field|
        if field.affects_cohort { List.append(acc, field.key) } else { acc }
    )

    ## Report whether a declared schema key affects cohort identity.
    affects_cohort : List(Field), Str -> Bool
    affects_cohort = |schema, key| match find_field(schema, key) {
        Ok(field) => field.affects_cohort
        Err(_) => Bool.False
    }

    ## Count how many declared schema fields currently differ from their defaults.
    dirty_count : List(Field), List(Entry) -> U64
    dirty_count = |schema, entries| List.len(Settings.dirty_keys(schema, entries))

    ## Reset every declared schema field back to its default value in schema order.
    reset_all : List(Field) -> List(Entry)
    reset_all = |schema| Settings.defaults(schema)
}

default_value : Settings.FieldKind -> Settings.SettingValue
default_value = |kind| match kind {
    BoolField(b) => BoolVal(b)
    IntRangeField(spec) => IntVal(spec.default)
    EnumField(spec) => StrVal(spec.default)
    TextField(spec) => StrVal(spec.default)
}

settings_roc_json : List(Settings.Entry) -> RocJson
settings_roc_json = |entries| {
    ordered = sort_entries(entries)
    RocJson.Object(List.map(ordered, |entry| {
        key: entry.key,
        value: match entry.value {
            BoolVal(b) => RocJson.Bool(b)
            IntVal(v) => RocJson.Number(I64.to_str(v))
            StrVal(s) => RocJson.String(s)
        },
    }))
}

encode_field_json : Settings.Field -> RocJson
encode_field_json = |field| {
    base = [
        { key: "key", value: RocJson.String(field.key) },
        { key: "label", value: RocJson.String(field.label) },
        { key: "affects_cohort", value: RocJson.Bool(field.affects_cohort) },
    ]
    extra = match field.kind {
        BoolField(d) => [
            { key: "type", value: RocJson.String("bool") },
            { key: "default", value: RocJson.Bool(d) },
        ]
        IntRangeField(spec) => [
            { key: "type", value: RocJson.String("int_range") },
            { key: "default", value: RocJson.Number(I64.to_str(spec.default)) },
            { key: "min", value: RocJson.Number(I64.to_str(spec.min)) },
            { key: "max", value: RocJson.Number(I64.to_str(spec.max)) },
        ]
        EnumField(spec) => [
            { key: "type", value: RocJson.String("enum") },
            { key: "default", value: RocJson.String(spec.default) },
            { key: "options", value: RocJson.from_strings(spec.options) },
        ]
        TextField(spec) => [
            { key: "type", value: RocJson.String("text") },
            { key: "default", value: RocJson.String(spec.default) },
            { key: "max_bytes", value: RocJson.Number(U64.to_str(spec.max_bytes)) },
        ]
    }
    RocJson.Object(List.concat(base, extra))
}

apply_json_patch : List(Settings.Field), List(Settings.Entry), Str -> Try(List(Settings.Entry), [InvalidSettings, UnknownField(Str), InvalidValue(Str)])
apply_json_patch = |schema, baseline, raw| match RocJson.decode(raw) {
    Err(_) => Err(InvalidSettings)
    Ok(doc) => match RocJson.as_object(doc) {
        Err(_) => Err(InvalidSettings)
        Ok(pairs) => {
            if List.is_empty(pairs) or has_duplicate_json_keys(pairs) {
                Err(InvalidSettings)
            } else {
                List.fold_until(pairs, Ok(baseline), |acc, pair| match acc {
                    Err(e) => Break(Err(e))
                    Ok(entries) => match find_field(schema, pair.key) {
                        Err(_) => Break(Err(UnknownField(pair.key)))
                        Ok(field) => match validate_json_value(field.kind, pair.value) {
                            Err(_) => Break(Err(InvalidValue(pair.key)))
                            Ok(val) => Continue(Ok(upsert_entry(entries, pair.key, val)))
                        }
                    }
                })
            }
        }
    }
}

apply_kv_patch : List(Settings.Field), List(Settings.Entry), Str -> Try(List(Settings.Entry), [InvalidSettings, UnknownField(Str), InvalidValue(Str)])
apply_kv_patch = |schema, baseline, raw| {
    words = Tokens.words(raw)
    if List.is_empty(words) {
        Err(InvalidSettings)
    } else {
        parsed = List.fold_until(words, Ok([]), |acc, word| match acc {
            Err(e) => Break(Err(e))
            Ok(pairs) => match split_kv(word) {
                Err(_) => Break(Err(InvalidSettings))
                Ok(pair) =>
                    if List.any(pairs, |p| p.key == pair.key) {
                        Break(Err(InvalidSettings))
                    } else {
                        Continue(Ok(List.append(pairs, pair)))
                    }
            }
        })
        match parsed {
            Err(e) => Err(e)
            Ok(pairs) => List.fold_until(pairs, Ok(baseline), |acc, pair| match acc {
                Err(e) => Break(Err(e))
                Ok(entries) => match find_field(schema, pair.key) {
                    Err(_) => Break(Err(UnknownField(pair.key)))
                    Ok(field) => match validate_str_value(field.kind, pair.value) {
                        Err(_) => Break(Err(InvalidValue(pair.key)))
                        Ok(val) => Continue(Ok(upsert_entry(entries, pair.key, val)))
                    }
                }
            })
        }
    }
}

validate_json_value : Settings.FieldKind, RocJson -> Try(Settings.SettingValue, [BadVal])
validate_json_value = |kind, raw| match kind {
    BoolField(_) => match RocJson.as_bool(raw) {
        Ok(b) => Ok(BoolVal(b))
        Err(_) => Err(BadVal)
    }
    IntRangeField(spec) => match RocJson.as_number(raw) {
        Ok(num_str) => match parse_i64(num_str) {
            Ok(v) if v >= spec.min and v <= spec.max => Ok(IntVal(v))
            _ => Err(BadVal)
        }
        Err(_) => Err(BadVal)
    }
    EnumField(spec) => match RocJson.as_string(raw) {
        Ok(s) if List.any(spec.options, |opt| opt == s) => Ok(StrVal(s))
        _ => Err(BadVal)
    }
    TextField(spec) => match RocJson.as_string(raw) {
        Ok(s) if Str.count_utf8_bytes(s) <= spec.max_bytes => Ok(StrVal(s))
        _ => Err(BadVal)
    }
}

validate_str_value : Settings.FieldKind, Str -> Try(Settings.SettingValue, [BadVal])
validate_str_value = |kind, raw| match kind {
    BoolField(_) =>
        if raw == "true" { Ok(BoolVal(Bool.True)) }
        else if raw == "false" { Ok(BoolVal(Bool.False)) }
        else { Err(BadVal) }
    IntRangeField(spec) => match parse_i64(raw) {
        Ok(v) if v >= spec.min and v <= spec.max => Ok(IntVal(v))
        _ => Err(BadVal)
    }
    EnumField(spec) =>
        if List.any(spec.options, |opt| opt == raw) { Ok(StrVal(raw)) }
        else { Err(BadVal) }
    TextField(spec) =>
        if Str.count_utf8_bytes(raw) <= spec.max_bytes { Ok(StrVal(raw)) }
        else { Err(BadVal) }
}

parse_i64 : Str -> Try(I64, [InvalidInt])
parse_i64 = |text| {
    if Str.starts_with(text, "-") {
        rest = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(text), 1))
        match Decimal.parse(rest, 0) {
            Ok(u) if u > 0 and u.to_str() == rest and u <= 9223372036854775807 =>
                Ok(0 - U64.to_i64_wrap(u))
            Ok(u) if u == 9223372036854775808 and rest == "9223372036854775808" =>
                Ok(U64.to_i64_wrap(9223372036854775808))
            _ => Err(InvalidInt)
        }
    } else {
        match Decimal.parse(text, 0) {
            Ok(u) if u.to_str() == text and u <= 9223372036854775807 =>
                Ok(U64.to_i64_wrap(u))
            _ => Err(InvalidInt)
        }
    }
}

split_kv : Str -> Try({ key : Str, value : Str }, [InvalidPair])
split_kv = |word| {
    bytes = Str.to_utf8(word)
    idx = find_byte(bytes, 61, 0, List.len(bytes))
    if idx == 0 or idx >= List.len(bytes) {
        Err(InvalidPair)
    } else {
        key = Str.from_utf8_lossy(List.sublist(bytes, { start: 0, len: idx }))
        value = Str.from_utf8_lossy(List.drop_first(bytes, idx + 1))
        Ok({ key, value })
    }
}

find_byte : List(U8), U8, U64, U64 -> U64
find_byte = |bytes, target, i, n| {
    if i >= n { n }
    else if (List.get(bytes, i) ?? 0) == target { i }
    else { find_byte(bytes, target, i + 1, n) }
}

has_duplicate_json_keys : List({ key : Str, value : RocJson }) -> Bool
has_duplicate_json_keys = |pairs| {
    List.fold(pairs, { seen: [], dup: Bool.False }, |acc, pair| {
        if acc.dup {
            acc
        } else if List.any(acc.seen, |k| k == pair.key) {
            { ..acc, dup: Bool.True }
        } else {
            { seen: List.append(acc.seen, pair.key), dup: Bool.False }
        }
    }).dup
}

sync_with_schema : List(Settings.Field), List(Settings.Entry) -> List(Settings.Entry)
sync_with_schema = |schema, entries| List.map(schema, |field| match find_entry(entries, field.key) {
    Ok(entry) => entry
    Err(_) => { key: field.key, value: default_value(field.kind) }
})

upsert_entry : List(Settings.Entry), Str, Settings.SettingValue -> List(Settings.Entry)
upsert_entry = |entries, key, value| List.map(entries, |entry|
    if entry.key == key { { key, value } } else { entry }
)

find_field : List(Settings.Field), Str -> Try(Settings.Field, [Missing])
find_field = |schema, key| match List.find_first(schema, |f| f.key == key) {
    Ok(f) => Ok(f)
    Err(_) => Err(Missing)
}

find_entry : List(Settings.Entry), Str -> Try(Settings.Entry, [Missing])
find_entry = |entries, key| match List.find_first(entries, |e| e.key == key) {
    Ok(e) => Ok(e)
    Err(_) => Err(Missing)
}

value_label : Settings.SettingValue -> Str
value_label = |val| match val {
    BoolVal(b) => if b { "true" } else { "false" }
    IntVal(v) => I64.to_str(v)
    StrVal(s) => s
}

sort_entries : List(Settings.Entry) -> List(Settings.Entry)
sort_entries = |entries| List.fold(entries, [], insert_sorted)

insert_sorted : List(Settings.Entry), Settings.Entry -> List(Settings.Entry)
insert_sorted = |sorted, entry| {
    insert_at(sorted, entry, 0, List.len(sorted))
}

insert_at : List(Settings.Entry), Settings.Entry, U64, U64 -> List(Settings.Entry)
insert_at = |sorted, entry, idx, n| {
    if idx >= n {
        List.append(sorted, entry)
    } else {
        head = List.get(sorted, idx) ?? entry
        if str_less(entry.key, head.key) {
            List.concat(List.take_first(sorted, idx), List.concat([entry], List.drop_first(sorted, idx)))
        } else {
            insert_at(sorted, entry, idx + 1, n)
        }
    }
}

str_less : Str, Str -> Bool
str_less = |a, b| bytes_less(Str.to_utf8(a), Str.to_utf8(b), 0)

bytes_less : List(U8), List(U8), U64 -> Bool
bytes_less = |left, right, idx| {
    la = List.len(left)
    lb = List.len(right)
    if idx >= la and idx >= lb {
        Bool.False
    } else if idx >= la {
        Bool.True
    } else if idx >= lb {
        Bool.False
    } else {
        ba = List.get(left, idx) ?? 0
        bb = List.get(right, idx) ?? 0
        if ba < bb { Bool.True }
        else if ba > bb { Bool.False }
        else { bytes_less(left, right, idx + 1) }
    }
}

# Unit expectations for dirty_keys, is_default, and reset_field.
expect {
    schema : List(Settings.Field)
    schema = [
        { key: "sound", label: "Sound", kind: BoolField(Bool.True), affects_cohort: Bool.False },
        { key: "speed", label: "Speed", kind: IntRangeField({ default: 2, min: 1, max: 5 }), affects_cohort: Bool.True },
        { key: "mode", label: "Mode", kind: EnumField({ default: "classic", options: ["classic", "timed"] }), affects_cohort: Bool.True },
    ]
    base = Settings.defaults(schema)
    patched = match Settings.apply_patch(schema, base, "sound=false speed=4") {
        Ok(next) => next
        Err(_) => base
    }
    after_reset = match Settings.reset_field(schema, patched, "speed") {
        Ok(next) => next
        Err(_) => patched
    }
    unknown_err = match Settings.reset_field(schema, patched, "missing") {
        Err(UnknownField("missing")) => Bool.True
        _ => Bool.False
    }
    Settings.is_default(schema, base) and
        Settings.dirty_keys(schema, base) == [] and
        Settings.is_default(schema, patched) == Bool.False and
        Settings.dirty_keys(schema, patched) == ["sound", "speed"] and
        Settings.dirty_keys(schema, after_reset) == ["sound"] and
        Settings.get_int(after_reset, "speed", 0) == 2 and
        unknown_err
}

# Unit expectations for has_field, cohort_keys, affects_cohort, dirty_count, and reset_all.
# Unit expectations for schema introspection helpers and reset_all.
# Unit expectations for max_patch_bytes, has_field, cohort_keys, and dirty_count.
expect {
    schema : List(Settings.Field)
    schema = [
        { key: "sound", label: "Sound", kind: BoolField(Bool.True), affects_cohort: Bool.False },
        { key: "speed", label: "Speed", kind: IntRangeField({ default: 2, min: 1, max: 5 }), affects_cohort: Bool.True },
        { key: "mode", label: "Mode", kind: EnumField({ default: "classic", options: ["classic", "timed"] }), affects_cohort: Bool.True },
    ]
    base = Settings.defaults(schema)
    patched = match Settings.apply_patch(schema, base, "sound=false speed=4") {
        Ok(next) => next
        Err(_) => base
    }
    wiped = Settings.reset_all(schema)
    Settings.has_field(schema, "speed") and
        Settings.has_field(schema, "unknown") == Bool.False and
        Settings.cohort_keys(schema) == ["speed", "mode"] and
        Settings.affects_cohort(schema, "mode") and
        Settings.affects_cohort(schema, "sound") == Bool.False and
        Settings.affects_cohort(schema, "missing") == Bool.False and
        Settings.dirty_count(schema, base) == 0 and
        Settings.dirty_count(schema, patched) == 2 and
        Settings.dirty_count(schema, wiped) == 0 and
        Settings.is_default(schema, wiped)
    reset_entries = Settings.reset_all(schema)
    Settings.field_count(schema) == 3 and
        Settings.has_field(schema, "speed") == Bool.True and
        Settings.has_field(schema, "unknown") == Bool.False and
        Settings.cohort_keys(schema) == ["speed", "mode"] and
        Settings.is_default(schema, reset_entries) == Bool.True and
        Settings.compute_cohort(schema, reset_entries) == "mode=classic|speed=2"
    cosmetic = match Settings.apply_patch(schema, base, "sound=false") {
        Ok(next) => next
        Err(_) => base
    }
    Settings.max_patch_bytes == 4096
        and Settings.has_field(schema, "speed")
        and !Settings.has_field(schema, "unknown")
        and Settings.cohort_keys(schema) == ["speed", "mode"]
        and Settings.dirty_count(schema, base) == 0
        and Settings.dirty_count(schema, cosmetic) == 1
        and Settings.compute_cohort(schema, cosmetic) == Settings.compute_cohort(schema, base)
}

# Unit expectations for has_field, cohort_keys, affects_cohort, dirty_count, and reset_all.
expect {
    schema : List(Settings.Field)
    schema = [
        { key: "sound", label: "Sound", kind: BoolField(Bool.True), affects_cohort: Bool.False },
        { key: "speed", label: "Speed", kind: IntRangeField({ default: 2, min: 1, max: 5 }), affects_cohort: Bool.True },
        { key: "mode", label: "Mode", kind: EnumField({ default: "classic", options: ["classic", "timed"] }), affects_cohort: Bool.True },
    ]
    base = Settings.defaults(schema)
    patched = match Settings.apply_patch(schema, base, "sound=false speed=4") {
        Ok(next) => next
        Err(_) => base
    }
    wiped = Settings.reset_all(schema)
    Settings.has_field(schema, "speed") and
        Settings.has_field(schema, "unknown") == Bool.False and
        Settings.cohort_keys(schema) == ["speed", "mode"] and
        Settings.affects_cohort(schema, "mode") and
        Settings.affects_cohort(schema, "sound") == Bool.False and
        Settings.affects_cohort(schema, "missing") == Bool.False and
        Settings.dirty_count(schema, base) == 0 and
        Settings.dirty_count(schema, patched) == 2 and
        Settings.dirty_count(schema, wiped) == 0 and
        Settings.is_default(schema, wiped)
}
