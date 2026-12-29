import semver.Semver

Consumer := {}.{}

expect {
    versions = [
        "1.0.0-alpha",
        "1.0.0-alpha.1",
        "1.0.0-alpha.beta",
        "1.0.0-beta",
        "1.0.0-beta.2",
        "1.0.0-beta.11",
        "1.0.0-rc.1",
        "1.0.0",
    ]
    List.all([0, 1, 2, 3, 4, 5, 6], |i| {
        a = List.get(versions, i) ?? ""
        b = List.get(versions, i + 1) ?? ""
        Semver.compare(a, b) == Ok(Older) and Semver.compare(b, a) == Ok(Newer)
    })
}

expect Semver.compare("1.2.3+build.007", "1.2.3+other") == Ok(Same)
expect Semver.compare("1.2.3-rc-with-dash", "1.2.3-rc-with-dash.1") == Ok(Older)
expect Semver.compare("1.10.0", "1.9.9") == Ok(Newer)
expect Semver.compare("18446744073709551616.0.0", "18446744073709551615.0.0") == Ok(Newer)
expect Semver.compare("1.0.0-100000000000000000000", "1.0.0-A") == Ok(Older)
expect Semver.compare("1.0.0-A", "1.0.0-a") == Ok(Older)
expect Semver.compare("1.0.0", "1.0.0-01") == Err(InvalidRight)

expect {
    invalid = ["", "v1.2.3", " 1.2.3", "1.2", "1.2.3.4", "01.2.3", "1.00.3", "1.2.03", "1.2.3-",
        "1.2.3+", "1.2.3-alpha..beta", "1.2.3-01", "1.2.3-état", "1.2.3+a+b", "1.2.3+bad_under"]
    List.all(invalid, |value| Semver.compare(value, "1.0.0") == Err(InvalidLeft))
}

expect {
    at_limit = Str.concat("1.2.3+", Str.join_with(List.repeat("a", 506), ""))
    over_limit = Str.concat(at_limit, "a")
    Semver.compare(at_limit, "1.2.3") == Ok(Same) and Semver.compare(over_limit, "1.2.3") == Err(InvalidLeft)
}

expect {
    match Semver.parse("1.2.3-alpha.1+build.42") {
        Ok(v) =>
            Semver.format(v) == "1.2.3-alpha.1"
                and Semver.is_prerelease(v)
                and !Semver.is_stable(v)
        Err(_) => Bool.False
    }
}

expect {
    match Semver.parse("0.9.4") {
        Ok(v) =>
            Semver.format(v) == "0.9.4"
                and !Semver.is_prerelease(v)
                and !Semver.is_stable(v)
        Err(_) => Bool.False
    }
}

expect {
    match Semver.parse("2.0.0+meta.7") {
        Ok(v) =>
            Semver.format(v) == "2.0.0"
                and !Semver.is_prerelease(v)
                and Semver.is_stable(v)
        Err(_) => Bool.False
    }
}

expect match (
    Semver.change("18446744073709551616.9.9", "18446744073709551617.0.0-rc.1"),
    Semver.change("2.4.9", "2.3.10"),
    Semver.change("2.3.9", "2.3.10-rc.1"),
) {
    (Ok({ kind: Semver.ChangeKind.Major, precedence: Older }),
     Ok({ kind: Semver.ChangeKind.Minor, precedence: Newer }),
     Ok({ kind: Semver.ChangeKind.Patch, precedence: Older })) => Bool.True
    _ => Bool.False
}

expect match (
    Semver.change("2.3.10-rc.1", "2.3.10"),
    Semver.change("2.3.10+local", "2.3.10+release"),
    Semver.change("00.2.3", "2.3.4"),
    Semver.change("2.3.4", "v2.3.5"),
) {
    (Ok({ kind: Semver.ChangeKind.Prerelease, precedence: Older }),
     Ok({ kind: Semver.ChangeKind.Equivalent, precedence: Same }),
     Err(InvalidLeft), Err(InvalidRight)) => Bool.True
    _ => Bool.False
}

expect {
    # Numeric identifiers sort by magnitude and before text. A bare
    # release and its build-metadata variant have the same rank.
    ranked = [
        { version: "1.2.3-2", rank: 0.U64 },
        { version: "1.2.3-10", rank: 1 },
        { version: "1.2.3-alpha", rank: 2 },
        { version: "1.2.3-alpha.extra", rank: 3 },
        { version: "1.2.3", rank: 4 },
        { version: "1.2.3+linux", rank: 4 },
        { version: "1.2.4-alpha", rank: 5 },
        { version: "2.0.0", rank: 6 },
    ]
    List.all(ranked, |left| List.all(ranked, |right| match Semver.change(left.version, right.version) {
        Err(_) => Bool.False
        Ok(change) => match change.precedence {
            Older => left.rank < right.rank
            Same => left.rank == right.rank
            Newer => left.rank > right.rank
        }
    }))
}

expect match (
    Semver.bump_core("1.9.99-rc.1+build", Semver.CorePart.Major),
    Semver.bump_core("1.9.99-rc.1+build", Semver.CorePart.Minor),
    Semver.bump_core("1.9.99-rc.1+build", Semver.CorePart.Patch),
    Semver.bump_core("18446744073709551699.9.9", Semver.CorePart.Major),
    Semver.bump_core("0.0.0", Semver.CorePart.Patch),
    Semver.bump_core("01.2.3", Semver.CorePart.Patch),
) {
    (Ok("2.0.0"), Ok("1.10.0"), Ok("1.9.100"), Ok("18446744073709551700.0.0"),
        Ok("0.0.1"), Err(Semver.BumpFailure.InvalidVersion)) => Bool.True
    _ => Bool.False
}

expect {
    carrying_input = Str.join_with(["1.2.", Str.repeat("9", 508)], "")
    match Semver.bump_core(carrying_input, Semver.CorePart.Patch) {
        Err(Semver.BumpFailure.ResultTooLong) => Bool.True
        _ => Bool.False
    }
}

expect match (
    Semver.release_core("1.2.3-rc.8+ci.11"),
    Semver.release_core("0.2.3+build.6"),
    Semver.release_core("18446744073709551616.9.99-rc.1"),
    Semver.release_core("1.2.3-01"),
    Semver.release_core("1.2.3+"),
) {
    (Ok("1.2.3"), Ok("0.2.3"), Ok("18446744073709551616.9.99"), Err(InvalidVersion), Err(InvalidVersion)) =>
        Semver.compare("1.2.3-rc.8+ci.11", "1.2.3") == Ok(Older)
    _ => Bool.False
}

expect {
    short_nines = Str.repeat("9", 507)
    full_nines = Str.repeat("9", 508)
    exact_carry = Str.concat("1", Str.repeat("0", 507))
    List.all([
        (Semver.CorePart.Major, "", ".0.0"),
        (Semver.CorePart.Minor, "0.", ".0"),
        (Semver.CorePart.Patch, "0.0.", ""),
    ], |(part, prefix, suffix)| {
        below = Str.join_with([prefix, short_nines, suffix], "")
        at = Str.join_with([prefix, full_nines, suffix], "")
        wanted = Str.join_with([prefix, exact_carry, suffix], "")
        match (Semver.bump_core(below, part), Semver.bump_core(at, part)) {
            (Ok(bumped), Err(Semver.BumpFailure.ResultTooLong)) =>
                bumped == wanted and Semver.compare(bumped, below) == Ok(Newer)
            _ => Bool.False
        }
    })
}

expect {
    # The input can use its full budget; resetting lower components frees
    # room for a carry. Do not reject just because input length was 512.
    long_lower = Str.repeat("9", 508)
    match (
        Semver.bump_core(Str.concat("9.0.", long_lower), Semver.CorePart.Major),
        Semver.bump_core(Str.concat("0.9.", long_lower), Semver.CorePart.Minor),
    ) {
        (Ok("10.0.0"), Ok("0.10.0")) => Bool.True
        _ => Bool.False
    }
}

expect {
    candidates = ["1.0.0-alpha.1", "1.0.0+build.a", "1.0.0+build.b", "0.9.9", "1.0.0-rc.1"]
    match (
        Semver.highest(candidates),
        Semver.lowest(candidates),
        Semver.highest([]),
        Semver.lowest(["1.0.0", "01.0.0"]),
        Semver.highest(List.repeat("1.0.0", 257)),
    ) {
        (
            Ok("1.0.0+build.a"),
            Ok("0.9.9"),
            Err(Semver.ListFailure.EmptyList),
            Err(Semver.ListFailure.InvalidVersionAt(1)),
            Err(Semver.ListFailure.TooManyVersions),
        ) => Bool.True
        _ => Bool.False
    }
}
