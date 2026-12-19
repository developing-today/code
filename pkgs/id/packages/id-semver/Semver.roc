## Strict SemVer 2.0.0 precedence for bounded user input.
## Build metadata is validated but does not participate in precedence.
Version : { major : Str, minor : Str, patch : Str, prerelease : List(Str) }
Precedence : [Older, Same, Newer]

Semver := {}.{
    ## Parse exact versions or compare them without integer coercion.
    ## This is not a parser for npm's range syntax or loose version strings.
    parse : Str -> Try(Version, [InvalidVersion])
    parse = |text| parse_version(text)

    ## Format a validated Version back into canonical SemVer 2.0.0 text (without build metadata).
    format : Version -> Str
    format = |version| {
        core = Str.join_with([version.major, version.minor, version.patch], ".")
        if List.is_empty(version.prerelease) {
            core
        } else {
            Str.concat(Str.concat(core, "-"), Str.join_with(version.prerelease, "."))
        }
    }

    ## Report whether a parsed version carries prerelease identifiers.
    is_prerelease : Version -> Bool
    is_prerelease = |version| !List.is_empty(version.prerelease)

    ## Report whether a parsed version is a stable release (major != 0 and no prerelease).
    is_stable : Version -> Bool
    is_stable = |version| version.major != "0" and List.is_empty(version.prerelease)

    ## Report whether two parsed versions share the same major component.
    same_major : Version, Version -> Bool
    same_major = |left, right| left.major == right.major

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

    ## Format a parsed Version back into canonical SemVer 2.0.0 text (without build metadata).
    format : Version -> Str
    format = |version| {
        core = Str.join_with([version.major, version.minor, version.patch], ".")
        if List.is_empty(version.prerelease) {
            core
        } else {
            Str.concat(Str.concat(core, "-"), Str.join_with(version.prerelease, "."))
        }
    }

    ## Whether the version carries one or more pre-release identifiers.
    is_prerelease : Version -> Bool
    is_prerelease = |version| !List.is_empty(version.prerelease)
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

expect match Semver.parse("1.2.3-alpha.1+build.42") {
    Ok(v) => Semver.format(v) == "1.2.3-alpha.1" and Semver.is_prerelease(v)
    Err(_) => Bool.False
}

expect match Semver.parse("2.0.0") {
    Ok(v) => Semver.format(v) == "2.0.0" and !Semver.is_prerelease(v)
    Err(_) => Bool.False
}

expect Semver.compare("1.0.0-alpha.1", "1.0.0-alpha.beta") == Ok(Older)
expect Semver.compare("1.0.0-rc.1", "1.0.0") == Ok(Older)
expect Semver.compare("1.0.0+build.1", "1.0.0+build.2") == Ok(Same)
