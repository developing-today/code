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
    BumpFailure := [InvalidVersion, ResultTooLong].{
        ## Results carrying a bump failure are compared in tests.
        is_eq : BumpFailure, BumpFailure -> Bool
        is_eq = |a, b| rank(a) == rank(b)

        rank : BumpFailure -> U64
        rank = |value| match value {
            InvalidVersion => 0
            ResultTooLong => 1
        }
    }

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

    ## True when the string is a valid SemVer 2.0.0 version (including optional build metadata).
    is_valid : Str -> Bool
    is_valid = |text| match parse_version(text) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## True when two valid versions have identical SemVer 2.0.0 precedence.
    is_equal : Str, Str -> Try(Bool, [InvalidLeft, InvalidRight])
    is_equal = |left, right| match compare(left, right) {
        Ok(Same) => Ok(Bool.True)
        Ok(_) => Ok(Bool.False)
        Err(reason) => Err(reason)
    }

    ## True when the left version has strictly higher precedence than the right version.
    is_newer : Str, Str -> Try(Bool, [InvalidLeft, InvalidRight])
    is_newer = |left, right| match compare(left, right) {
        Ok(Newer) => Ok(Bool.True)
        Ok(_) => Ok(Bool.False)
        Err(reason) => Err(reason)
    }

    ## True when the left version has strictly lower precedence than the right version.
    is_older : Str, Str -> Try(Bool, [InvalidLeft, InvalidRight])
    is_older = |left, right| match compare(left, right) {
        Ok(Older) => Ok(Bool.True)
        Ok(_) => Ok(Bool.False)
        Err(reason) => Err(reason)
    }

    ## Return a copy of a parsed version with prerelease identifiers cleared.
    strip_prerelease : Version -> Version
    strip_prerelease = |version| { ..version, prerelease: [] }

    ## Return the higher-precedence version string, preserving original spelling.
    ## When both versions have equal precedence, `left` is returned deterministically.
    max : Str, Str -> Try(Str, [InvalidLeft, InvalidRight])
    max = |left, right| match compare(left, right) {
        Ok(Older) => Ok(right)
        Ok(Same) => Ok(left)
        Ok(Newer) => Ok(left)
        Err(reason) => Err(reason)
    }

    ## Return the lower-precedence version string, preserving original spelling.
    ## When both versions have equal precedence, `left` is returned deterministically.
    min : Str, Str -> Try(Str, [InvalidLeft, InvalidRight])
    min = |left, right| match compare(left, right) {
        Ok(Newer) => Ok(right)
        Ok(Same) => Ok(left)
        Ok(Older) => Ok(left)
        Err(reason) => Err(reason)
    }

    ## True when two valid versions share the same non-zero major version.
    ## Under SemVer 2.0.0, 0.x.y development releases are never major-compatible.
    is_compatible_major : Str, Str -> Try(Bool, [InvalidLeft, InvalidRight])
    is_compatible_major = |left, right| match parse_version(left) {
        Err(_) => Err(InvalidLeft)
        Ok(a) => match parse_version(right) {
            Err(_) => Err(InvalidRight)
            Ok(b) => Ok(a.major != "0" and a.major == b.major)
        }
    }

    ## Return the leading prerelease identifier (e.g. "alpha", "rc", "beta"),
    ## or Err(NoPrerelease) for stable versions.
    prerelease_tag : Str -> Try(Str, [InvalidVersion, NoPrerelease])
    prerelease_tag = |text| match parse_version(text) {
        Err(_) => Err(InvalidVersion)
        Ok(version) => match List.first(version.prerelease) {
            Ok(tag) => Ok(tag)
            Err(_) => Err(NoPrerelease)
        }
    }

    ## Return validated dot-separated build metadata identifiers, or `[]` when absent.
    build_metadata : Str -> Try(List(Str), [InvalidVersion])
    build_metadata = |text| match parse_version(text) {
        Err(_) => Err(InvalidVersion)
        Ok(_) => {
            parts = Str.split_on(text, "+")
            match List.get(parts, 1) {
                Ok(meta) => Ok(Str.split_on(meta, "."))
                Err(_) => Ok([])
            }
        }
    }

    ## True when two valid versions share the same major and minor numbers.
    ## Unlike `is_compatible_major`, this also matches `0.x.y` development series.
    is_compatible_minor : Str, Str -> Try(Bool, [InvalidLeft, InvalidRight])
    is_compatible_minor = |left, right| match parse_version(left) {
        Err(_) => Err(InvalidLeft)
        Ok(a) => match parse_version(right) {
            Err(_) => Err(InvalidRight)
            Ok(b) => Ok(a.major == b.major and a.minor == b.minor)
        }
    }

    ## True when `version` lies within the inclusive SemVer 2.0.0 range `[min_ver, max_ver]`.
    ## Returns `Ok(Bool.False)` if `min_ver` has higher precedence than `max_ver`.
    in_range : Str, Str, Str -> Try(Bool, [InvalidVersion, InvalidMin, InvalidMax])
    in_range = |version, min_ver, max_ver| match parse_version(version) {
        Err(_) => Err(InvalidVersion)
        Ok(v) => match parse_version(min_ver) {
            Err(_) => Err(InvalidMin)
            Ok(lo) => match parse_version(max_ver) {
                Err(_) => Err(InvalidMax)
                Ok(hi) => {
                    above_lo = order(v, lo) != Older
                    below_hi = order(v, hi) != Newer
                    Ok(above_lo and below_hi)
                }
            }
        }
    }

    ## Clamp `version` to `[min_ver, max_ver]`, preserving the winning operand's spelling.
    clamp : Str, Str, Str -> Try(Str, [InvalidVersion, InvalidMin, InvalidMax, InvertedBounds])
    clamp = |version, min_ver, max_ver| match parse_version(version) {
        Err(_) => Err(InvalidVersion)
        Ok(v) => match parse_version(min_ver) {
            Err(_) => Err(InvalidMin)
            Ok(lo) => match parse_version(max_ver) {
                Err(_) => Err(InvalidMax)
                Ok(hi) => {
                    if order(lo, hi) == Newer {
                        Err(InvertedBounds)
                    } else if order(v, lo) == Older {
                        Ok(min_ver)
                    } else if order(v, hi) == Newer {
                        Ok(max_ver)
                    } else {
                        Ok(version)
                    }
                }
            }
        }
    }

    ## True when the valid SemVer string carries `+...` build metadata.
    has_build_metadata : Str -> Try(Bool, [InvalidVersion])
    has_build_metadata = |text| match parse_version(text) {
        Err(_) => Err(InvalidVersion)
        Ok(_) => Ok(List.len(Str.split_on(text, "+")) == 2)
    }

    ## Return a validated SemVer string with any `+...` build metadata removed.
    strip_build_metadata : Str -> Try(Str, [InvalidVersion])
    strip_build_metadata = |text| match parse_version(text) {
        Err(_) => Err(InvalidVersion)
        Ok(_) => Ok(List.first(Str.split_on(text, "+")) ?? text)
    }

    ## True for initial development releases (`0.y.z`, major == "0").
    is_development : Version -> Bool
    is_development = |version| version.major == "0"

    ## Compare only the `MAJOR.MINOR.PATCH` numeric cores, ignoring prerelease and build metadata.
    compare_core : Str, Str -> Try(Precedence, [InvalidLeft, InvalidRight])
    compare_core = |left, right| match parse_version(left) {
        Err(_) => Err(InvalidLeft)
        Ok(a) => match parse_version(right) {
            Err(_) => Err(InvalidRight)
            Ok(b) => Ok(order(strip_prerelease(a), strip_prerelease(b)))
        }
    }

    ## True when two valid versions share identical `MAJOR.MINOR.PATCH` cores.
    same_core : Str, Str -> Try(Bool, [InvalidLeft, InvalidRight])
    same_core = |left, right| match compare_core(left, right) {
        Ok(Same) => Ok(Bool.True)
        Ok(_) => Ok(Bool.False)
        Err(reason) => Err(reason)
    }

    ## Return validated dot-separated prerelease identifiers, or `[]` for stable versions.
    prerelease_identifiers : Str -> Try(List(Str), [InvalidVersion])
    prerelease_identifiers = |text| match parse_version(text) {
        Err(_) => Err(InvalidVersion)
        Ok(version) => Ok(version.prerelease)
    }

    ## True when all three numeric core fields are zero (`0.0.0`, with or without prerelease).
    is_zero : Version -> Bool
    is_zero = |version| version.major == "0" and version.minor == "0" and version.patch == "0"

    ## True when a valid SemVer 2.0.0 string carries one or more prerelease identifiers.
    has_prerelease : Str -> Try(Bool, [InvalidVersion])
    has_prerelease = |text| match parse_version(text) {
        Err(_) => Err(InvalidVersion)
        Ok(version) => Ok(!List.is_empty(version.prerelease))
    }

    ## Promote a prerelease version to its release core (`X.Y.Z`), or bump patch if already stable.
    next_stable : Str -> Try(Str, BumpFailure)
    next_stable = |text| match parse_version(text) {
        Err(_) => Err(BumpFailure.InvalidVersion)
        Ok(version) => {
            if !List.is_empty(version.prerelease) {
                Ok(format_core(version))
            } else {
                bump_core(text, CorePart.Patch)
            }
        }
    }

    ## Compare only prerelease precedence between two valid versions (stable > prerelease),
    ## ignoring `MAJOR.MINOR.PATCH` cores and build metadata.
    compare_prerelease_only : Str, Str -> Try(Precedence, [InvalidLeft, InvalidRight])
    compare_prerelease_only = |left, right| match parse_version(left) {
        Err(_) => Err(InvalidLeft)
        Ok(a) => match parse_version(right) {
            Err(_) => Err(InvalidRight)
            Ok(b) => {
                left_stable = List.is_empty(a.prerelease)
                right_stable = List.is_empty(b.prerelease)
                if left_stable and right_stable { Ok(Same) }
                else if left_stable { Ok(Newer) }
                else if right_stable { Ok(Older) }
                else { Ok(prerelease_order(a.prerelease, b.prerelease, 0)) }
            }
        }
    }

    ListFailure := [EmptyList, TooManyVersions, InvalidVersionAt(U64)].{}

    ## The highest-precedence version among 1 to 256 candidates. Ties keep the
    ## earliest candidate, and an invalid entry reports its index.
    highest : List(Str) -> Try(Str, ListFailure)
    highest = |versions| select_extreme(versions, Newer)

    ## The lowest-precedence version among 1 to 256 candidates. Ties keep the
    ## earliest candidate, and an invalid entry reports its index.
    lowest : List(Str) -> Try(Str, ListFailure)
    lowest = |versions| select_extreme(versions, Older)

    select_extreme : List(Str), Precedence -> Try(Str, ListFailure)
    select_extreme = |versions, preferred|
        if List.is_empty(versions) {
            Err(ListFailure.EmptyList)
        } else if List.len(versions) > 256 {
            Err(ListFailure.TooManyVersions)
        } else {
            picked = List.fold_with_index(versions, Ok(NoBest), |acc, text, index| match acc {
                Err(reason) => Err(reason)
                Ok(current) => match parse(text) {
                    Err(_) => Err(ListFailure.InvalidVersionAt(index))
                    Ok(parsed) => match current {
                        NoBest => Ok(Best(text, parsed))
                        Best(best_text, best_version) =>
                            if compare_parsed(parsed, best_version) == preferred {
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

expect Semver.is_valid("1.2.3-alpha.1+build.42") == Bool.True
expect Semver.is_valid("01.2.3") == Bool.False
expect Semver.is_equal("1.2.3+a", "1.2.3+b") == Ok(Bool.True)
expect Semver.is_newer("1.2.3", "1.2.3-rc.1") == Ok(Bool.True)
expect Semver.is_older("1.2.3-alpha.1", "1.2.3-alpha.2") == Ok(Bool.True)
expect match Semver.parse("2.4.6-beta.1") {
    Ok(v) => Semver.format(Semver.strip_prerelease(v)) == "2.4.6"
    Err(_) => Bool.False
}
expect Semver.max("1.2.3", "1.2.4") == Ok("1.2.4")
expect Semver.max("1.2.3+a", "1.2.3+b") == Ok("1.2.3+a")
expect Semver.max("bad", "1.0.0") == Err(InvalidLeft)
expect Semver.min("1.2.3", "1.2.3-rc.1") == Ok("1.2.3-rc.1")
expect Semver.min("1.2.3+a", "1.2.3+b") == Ok("1.2.3+a")
expect Semver.min("1.0.0", "bad") == Err(InvalidRight)
expect Semver.is_compatible_major("1.2.0", "1.9.4") == Ok(Bool.True)
expect Semver.is_compatible_major("1.2.0", "2.0.0") == Ok(Bool.False)
expect Semver.is_compatible_major("0.5.0", "0.5.1") == Ok(Bool.False)
expect Semver.prerelease_tag("1.0.0-rc.2+build.9") == Ok("rc")
expect Semver.prerelease_tag("1.0.0-0.3.7") == Ok("0")
expect Semver.prerelease_tag("1.0.0") == Err(NoPrerelease)
expect Semver.prerelease_tag("01.0.0") == Err(InvalidVersion)
expect Semver.build_metadata("1.2.3+exp.sha.5114f85") == Ok(["exp", "sha", "5114f85"])
expect Semver.build_metadata("1.2.3-rc.1") == Ok([])
expect Semver.build_metadata("1.2.3+bad!") == Err(InvalidVersion)
expect Semver.is_compatible_minor("0.5.0", "0.5.9") == Ok(Bool.True)
expect Semver.is_compatible_minor("0.5.0", "0.6.0") == Ok(Bool.False)
expect Semver.is_compatible_minor("bad", "0.5.0") == Err(InvalidLeft)
expect Semver.in_range("1.2.3", "1.0.0", "2.0.0") == Ok(Bool.True)
expect Semver.in_range("1.0.0-rc.1", "1.0.0", "2.0.0") == Ok(Bool.False)
expect Semver.in_range("1.5.0", "2.0.0", "1.0.0") == Ok(Bool.False)
expect Semver.in_range("bad", "1.0.0", "2.0.0") == Err(InvalidVersion)
expect Semver.clamp("0.9.0", "1.0.0", "2.0.0") == Ok("1.0.0")
expect Semver.clamp("1.4.0+meta", "1.0.0", "2.0.0") == Ok("1.4.0+meta")
expect Semver.clamp("3.0.0", "1.0.0", "2.0.0") == Ok("2.0.0")
expect Semver.clamp("1.5.0", "2.0.0", "1.0.0") == Err(InvertedBounds)
expect Semver.has_build_metadata("1.2.3+sha.abc") == Ok(Bool.True)
expect Semver.has_build_metadata("1.2.3-alpha.1") == Ok(Bool.False)
expect Semver.has_build_metadata("01.2.3") == Err(InvalidVersion)
expect Semver.strip_build_metadata("1.2.3-rc.1+build.9") == Ok("1.2.3-rc.1")
expect Semver.strip_build_metadata("1.2.3") == Ok("1.2.3")
expect Semver.strip_build_metadata("1.2.3+bad!") == Err(InvalidVersion)
expect match Semver.parse("0.4.2-alpha.1") {
    Ok(v) => Semver.is_development(v) == Bool.True
    Err(_) => Bool.False
}
expect match Semver.parse("1.0.0") {
    Ok(v) => Semver.is_development(v) == Bool.False
    Err(_) => Bool.False
}
expect Semver.compare_core("1.2.3-alpha.1", "1.2.3+build.9") == Ok(Same)
expect Semver.compare_core("1.2.3", "1.2.4-rc.1") == Ok(Older)
expect Semver.compare_core("bad", "1.0.0") == Err(InvalidLeft)
expect Semver.same_core("2.0.0-rc.1", "2.0.0") == Ok(Bool.True)
expect Semver.same_core("2.0.0", "2.0.1") == Ok(Bool.False)
expect Semver.prerelease_identifiers("1.0.0-rc.2.build+meta") == Ok(["rc", "2", "build"])
expect Semver.prerelease_identifiers("1.0.0") == Ok([])
expect Semver.prerelease_identifiers("01.0.0") == Err(InvalidVersion)

expect match Semver.parse("0.0.0-alpha.1") {
    Ok(v) => Semver.is_zero(v) == Bool.True
    Err(_) => Bool.False
}
expect match Semver.parse("0.0.1") {
    Ok(v) => Semver.is_zero(v) == Bool.False
    Err(_) => Bool.False
}
expect Semver.has_prerelease("1.2.3-rc.1+build.4") == Ok(Bool.True)
expect Semver.has_prerelease("1.2.3+build.4") == Ok(Bool.False)
expect Semver.has_prerelease("01.2.3") == Err(InvalidVersion)
expect match Semver.next_stable("1.2.3-rc.1+build.4") {
    Ok(stable) => stable == "1.2.3"
    Err(_) => Bool.False
}
expect match Semver.next_stable("1.2.3+build.4") {
    Ok(stable) => stable == "1.2.4"
    Err(_) => Bool.False
}
expect match Semver.next_stable("bad") {
    Err(BumpFailure.InvalidVersion) => Bool.True
    _ => Bool.False
}
expect Semver.compare_prerelease_only("1.0.0", "2.0.0") == Ok(Same)
expect Semver.compare_prerelease_only("1.0.0", "9.9.9-rc.1") == Ok(Newer)
expect Semver.compare_prerelease_only("9.9.9-alpha.1", "1.0.0-alpha.2") == Ok(Older)
expect Semver.compare_prerelease_only("bad", "1.0.0") == Err(InvalidLeft)
expect Semver.compare_prerelease_only("1.0.0", "bad") == Err(InvalidRight)
