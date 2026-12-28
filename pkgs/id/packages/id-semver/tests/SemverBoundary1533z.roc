# Strictly additive Semver boundary, preorder, and batch-selection tests (Refs #5199).
import semver.Semver

SemverBoundary1533z := {}.{}

expect {
    # Strict preorder across 0.x, prerelease numeric/lexical, huge >U64 core, and build metadata.
    chain = [
        "0.0.0-0",
        "0.0.0-1",
        "0.0.0-alpha",
        "0.0.0-alpha.0",
        "0.0.0",
        "0.1.0-rc.1+sha.1",
        "0.1.0",
        "1.0.0-0a",
        "1.0.0",
        "18446744073709551616.0.0",
    ]
    indices = [0.U64, 1, 2, 3, 4, 5, 6, 7, 8, 9]
    List.all(indices, |i| List.all(indices, |j| {
        left = List.get(chain, i) ?? ""
        right = List.get(chain, j) ?? ""
        expected = if i < j { Older } else if i > j { Newer } else { Same }
        Semver.compare(left, right) == Ok(expected)
    }))
}

expect {
    # Bumping any core part strictly increases precedence and strips prerelease/build metadata.
    bases = ["0.0.0", "0.9.9-rc.1+meta", "1.2.3-alpha.1", "18446744073709551615.9.9+build"]
    parts = [Semver.CorePart.Major, Semver.CorePart.Minor, Semver.CorePart.Patch]
    List.all(bases, |base| List.all(parts, |part| match Semver.bump_core(base, part) {
        Ok(bumped) => Semver.compare(base, bumped) == Ok(Older)
            and match Semver.parse(bumped) {
                Ok(parsed) => !Semver.is_prerelease(parsed) and Semver.format(parsed) == bumped
                Err(_) => Bool.False
            }
        Err(_) => Bool.False
    }))
}

expect {
    # release_core strips prerelease and build metadata; stable versions compare Same to release_core.
    match (
        Semver.release_core("2.5.0-beta.4+exp.sha.5114f85"),
        Semver.release_core("2.5.0+meta"),
        Semver.release_core("2.5.0"),
    ) {
        (Ok("2.5.0"), Ok("2.5.0"), Ok("2.5.0")) =>
            Semver.compare("2.5.0-beta.4+exp.sha.5114f85", "2.5.0") == Ok(Older)
                and Semver.compare("2.5.0+meta", "2.5.0") == Ok(Same)
        _ => Bool.False
    }
}

expect {
    # Exact 256-entry list boundary succeeds while 257 entries fails with TooManyVersions.
    at_cap = List.concat(["0.1.0"], List.repeat("1.0.0", 255))
    over_cap = List.append(at_cap, "2.0.0")
    match (
        Semver.highest(at_cap),
        Semver.lowest(at_cap),
        Semver.highest(over_cap),
        Semver.lowest(over_cap),
    ) {
        (
            Ok("1.0.0"),
            Ok("0.1.0"),
            Err(Semver.ListFailure.TooManyVersions),
            Err(Semver.ListFailure.TooManyVersions),
        ) => Bool.True
        _ => Bool.False
    }
}

expect {
    # First-seen tie preservation on equal precedence with differing build metadata.
    tied = ["3.1.4+first", "3.1.4+second", "3.1.4+third"]
    match (Semver.highest(tied), Semver.lowest(tied)) {
        (Ok("3.1.4+first"), Ok("3.1.4+first")) => Bool.True
        _ => Bool.False
    }
}
