## Strict SemVer 2.0.0 precedence for bounded user input.
## Build metadata is validated but does not participate in precedence.
Version : { major : Str, minor : Str, patch : Str, prerelease : List(Str) }
Precedence : [Older, Same, Newer]

Semver := {}.{
    ## Parse exact versions or compare them without integer coercion.
    ## This is not a parser for npm's range syntax or loose version strings.
    parse : Str -> Try(Version, [InvalidVersion])
    parse = |text| parse_version(text)

    ## Compare fields already validated by parse; no string reparsing.
    ## Use compare for unvalidated version strings.
    compare_parsed : Version, Version -> Precedence
    compare_parsed = |left, right| order(left, right)

    compare : Str, Str -> Try(Precedence, [InvalidLeft, InvalidRight])
    compare = |left, right| match parse_version(left) {
        Err(_) => Err(InvalidLeft)
        Ok(a) => match parse_version(right) {
            Err(_) => Err(InvalidRight)
            Ok(b) => Ok(order(a, b))
        }
    }

    ## Render a parsed version back to its canonical SemVer 2.0.0 string.
    ## Build metadata is not retained on Version and is therefore omitted.
    format : Version -> Str
    format = |version| {
        core = format_core(version)
        if List.is_empty(version.prerelease) {
            core
        } else {
            Str.concat(Str.concat(core, "-"), Str.join_with(version.prerelease, "."))
        }
    }

    ## Return the same validated numeric core, without prerelease or build.
    ## This is a preview string, not a bump or a release action.
    release_core : Str -> Try(Str, [InvalidVersion])
    release_core = |text| match parse_version(text) {
        Err(reason) => Err(reason)
        Ok(version) => Ok(format_core(version))
    }

    ## True when the parsed version includes one or more prerelease identifiers.
    is_prerelease : Version -> Bool
    is_prerelease = |version| !List.is_empty(version.prerelease)

    ## True for stable releases (major >= 1 and no prerelease identifiers).
    is_stable : Version -> Bool
    is_stable = |version| List.is_empty(version.prerelease) and version.major != "0"

    CorePart := [Major, Minor, Patch].{}
    BumpFailure := [InvalidVersion, ResultTooLong].{}

    ## Increment the selected core field and zero the fields below it.
    ## This always bumps the numeric core, even for prerelease input.
    bump_core : Str, CorePart -> Try(Str, BumpFailure)
    bump_core = |source, part| match parse_version(source) {
        Err(_) => Err(BumpFailure.InvalidVersion)
        Ok(version) => {
            result = match part {
                CorePart.Major => Str.join_with([increment_digits(version.major), "0", "0"], ".")
                CorePart.Minor => Str.join_with([version.major, increment_digits(version.minor), "0"], ".")
                CorePart.Patch => Str.join_with([version.major, version.minor, increment_digits(version.patch)], ".")
            }
            if Str.count_utf8_bytes(result) > 512 { Err(BumpFailure.ResultTooLong) } else { Ok(result) }
        }
    }

    ChangeKind := [Major, Minor, Patch, Prerelease, Equivalent].{}

    ## Highest differing precedence field, plus the left operand's
    ## relation to the right operand. Build metadata is ignored.
    change : Str, Str -> Try({ kind : ChangeKind, precedence : Precedence }, [InvalidLeft, InvalidRight])
    change = |left, right| match parse_version(left) {
        Err(_) => Err(InvalidLeft)
        Ok(a) => match parse_version(right) {
            Err(_) => Err(InvalidRight)
            Ok(b) => {
                precedence = order(a, b)
                kind = if a.major != b.major { ChangeKind.Major }
                else if a.minor != b.minor { ChangeKind.Minor }
                else if a.patch != b.patch { ChangeKind.Patch }
                else { match precedence {
                    Same => ChangeKind.Equivalent
                    _ => ChangeKind.Prerelease
                } }
                Ok({ kind, precedence })
            }
        }
    }

    ListFailure := [EmptyList, TooManyVersions, InvalidVersionAt(U64)].{}

    ## Return the highest-precedence version string from 1–256 candidates.
    ## Ties keep the earliest candidate; invalid entries report their index.
    highest : List(Str) -> Try(Str, ListFailure)
    highest = |versions| select_extreme(versions, Newer)

    ## Return the lowest-precedence version string from 1–256 candidates.
    ## Ties keep the earliest candidate; invalid entries report their index.
    lowest : List(Str) -> Try(Str, ListFailure)
    lowest = |versions| select_extreme(versions, Older)

    select_extreme : List(Str), Precedence -> Try(Str, ListFailure)
    select_extreme = |versions, preferred| {
        if List.is_empty(versions) {
            Err(ListFailure.EmptyList)
        } else if List.len(versions) > 256 {
            Err(ListFailure.TooManyVersions)
        } else {
            picked = List.fold_with_index(versions, Ok(NoBest), |acc, text, index| match acc {
                Err(reason) => Err(reason)
                Ok(current) => match parse_version(text) {
                    Err(_) => Err(ListFailure.InvalidVersionAt(index))
                    Ok(parsed) => match current {
                        NoBest => Ok(Best(text, parsed))
                        Best(best_text, best_version) =>
                            if order(parsed, best_version) == preferred {
                                Ok(Best(text, parsed))
                            } else {
                                Ok(Best(best_text, best_version))
                            }
                    }
                }
            })
            match picked {
                Err(reason) => Err(reason)
                Ok(Best(best_text, _)) => Ok(best_text)
                Ok(NoBest) => Err(ListFailure.EmptyList)
            }
        }
    }
}

format_core : Version -> Str
format_core = |version| Str.join_with([version.major, version.minor, version.patch], ".")

increment_digits : Str -> Str
increment_digits = |text| {
    bytes = Str.to_utf8(text)
    Str.from_utf8_lossy(carry_digits(bytes, List.len(bytes), 0))
}

carry_digits : List(U8), U64, U64 -> List(U8)
carry_digits = |bytes, prefix_count, zero_count| {
    if prefix_count == 0 { List.prepend(List.repeat(48.U8, zero_count), 49) }
    else {
        next = List.get(bytes, prefix_count - 1) ?? 48
        if next == 57 { carry_digits(bytes, prefix_count - 1, zero_count + 1) }
        else {
            prefix = List.take_first(bytes, prefix_count - 1)
            List.concat(List.append(prefix, next + 1), List.repeat(48.U8, zero_count))
        }
    }
}

digit : U8 -> Bool
digit = |b| b >= 48 and b <= 57

identifier_byte : U8 -> Bool
identifier_byte = |b| digit(b) or (b >= 65 and b <= 90) or (b >= 97 and b <= 122) or b == 45

numeric : Str -> Bool
numeric = |value| {
    bytes = Str.to_utf8(value)
    !List.is_empty(bytes) and List.all(bytes, digit)
}

canonical_number : Str -> Bool
canonical_number = |value| {
    bytes = Str.to_utf8(value)
    numeric(value) and (List.len(bytes) == 1 or (List.first(bytes) ?? 0) != 48)
}

valid_identifier : Str -> Bool
valid_identifier = |value| {
    bytes = Str.to_utf8(value)
    !List.is_empty(bytes) and List.all(bytes, identifier_byte)
}

valid_prerelease : Str -> Bool
valid_prerelease = |value| valid_identifier(value) and (!numeric(value) or canonical_number(value))

parse_version : Str -> Try(Version, [InvalidVersion])
parse_version = |text| {
    if List.len(Str.to_utf8(text)) > 512 {
        Err(InvalidVersion)
    } else {
        parts = Str.split_on(text, "+")
        valid_build = match List.len(parts) {
            1 => Bool.True
            2 => List.all(Str.split_on(List.get(parts, 1) ?? "", "."), valid_identifier)
            _ => Bool.False
        }
        if !valid_build {
            Err(InvalidVersion)
        } else {
            bare = List.first(parts) ?? ""
            dash = Str.split_on(bare, "-")
            core = Str.split_on(List.first(dash) ?? "", ".")
            rest = List.drop_first(dash, 1)
            prerelease = if List.is_empty(rest) { [] } else { Str.split_on(Str.join_with(rest, "-"), ".") }
            major = List.get(core, 0) ?? ""
            minor = List.get(core, 1) ?? ""
            patch = List.get(core, 2) ?? ""
            if List.len(core) == 3 and canonical_number(major) and canonical_number(minor) and canonical_number(patch) and List.all(prerelease, valid_prerelease) {
                Ok({ major, minor, patch, prerelease })
            } else {
                Err(InvalidVersion)
            }
        }
    }
}

byte_order : List(U8), List(U8), U64 -> Precedence
byte_order = |a, b, i| match (List.get(a, i), List.get(b, i)) {
    (Err(_), Err(_)) => Same
    (Err(_), Ok(_)) => Older
    (Ok(_), Err(_)) => Newer
    (Ok(left), Ok(right)) => if left < right { Older } else if left > right { Newer } else { byte_order(a, b, i + 1) }
}

number_order : Str, Str -> Precedence
number_order = |left, right| {
    a = Str.to_utf8(left)
    b = Str.to_utf8(right)
    la = List.len(a)
    lb = List.len(b)
    if la < lb { Older } else if la > lb { Newer } else { byte_order(a, b, 0) }
}

identifier_order : Str, Str -> Precedence
identifier_order = |a, b| {
    left_number = numeric(a)
    right_number = numeric(b)
    if left_number and right_number {
        number_order(a, b)
    } else if left_number {
        Older
    } else if right_number {
        Newer
    } else {
        byte_order(Str.to_utf8(a), Str.to_utf8(b), 0)
    }
}

prerelease_order : List(Str), List(Str), U64 -> Precedence
prerelease_order = |a, b, i| match (List.get(a, i), List.get(b, i)) {
    (Err(_), Err(_)) => Same
    (Err(_), Ok(_)) => Older
    (Ok(_), Err(_)) => Newer
    (Ok(left), Ok(right)) => match identifier_order(left, right) {
        Same => prerelease_order(a, b, i + 1)
        other => other
    }
}

order : Version, Version -> Precedence
order = |a, b| match number_order(a.major, b.major) {
    Same => match number_order(a.minor, b.minor) {
        Same => match number_order(a.patch, b.patch) {
            Same => {
                left_stable = List.is_empty(a.prerelease)
                right_stable = List.is_empty(b.prerelease)
                if left_stable and right_stable { Same }
                else if left_stable { Newer }
                else if right_stable { Older }
                else { prerelease_order(a.prerelease, b.prerelease, 0) }
            }
            patch => patch
        }
        minor => minor
    }
    major => major
}
