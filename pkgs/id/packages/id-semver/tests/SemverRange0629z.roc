# Strictly additive id-semver bump, change classification, and bounded range tests (Refs #5199).
import semver.Semver
import semver.VersionRange

SemverRange0629z := {}.{}

# Semver.bump_core increments the targeted core part and resets lower parts.
expect Semver.bump_core("1.2.3-alpha.1+build.7", Semver.CorePart.Major) == Ok("2.0.0")
    and Semver.bump_core("1.2.3-alpha.1", Semver.CorePart.Minor) == Ok("1.3.0")
    and Semver.bump_core("1.2.3-alpha.1", Semver.CorePart.Patch) == Ok("1.2.4")
    and Semver.bump_core("not-a-semver", Semver.CorePart.Patch) == Err(Semver.BumpFailure.InvalidVersion)

# Semver.change reports highest differing precedence field while ignoring build metadata.
expect match (
    Semver.change("1.0.0+a", "1.0.0+b"),
    Semver.change("1.0.0-alpha.1", "1.0.0"),
    Semver.change("2.0.0", "1.9.9"),
    Semver.change("1.2.0", "1.3.0"),
    Semver.change("1.2.4", "1.2.3"),
) {
    (
        Ok({ kind: Semver.ChangeKind.Equivalent, precedence: Same }),
        Ok({ kind: Semver.ChangeKind.Prerelease, precedence: Older }),
        Ok({ kind: Semver.ChangeKind.Major, precedence: Newer }),
        Ok({ kind: Semver.ChangeKind.Minor, precedence: Older }),
        Ok({ kind: Semver.ChangeKind.Patch, precedence: Newer }),
    ) => Bool.True
    _ => Bool.False
}

# Semver validity, precedence predicates, and prerelease stripping.
expect Semver.is_valid("1.2.3-rc.1+20261227")
    and !Semver.is_valid("01.2.3")
    and Semver.is_equal("1.2.3+a", "1.2.3+b") == Ok(Bool.True)
    and Semver.is_newer("1.2.3", "1.2.3-rc.9") == Ok(Bool.True)
    and Semver.is_older("1.2.3-alpha.1", "1.2.3-alpha.2") == Ok(Bool.True)

expect match Semver.parse("1.4.0-beta.2+meta") {
    Ok(v) => Semver.format(Semver.strip_prerelease(v)) == "1.4.0"
    Err(_) => Bool.False
}

# VersionRange.explain_any and explain_bounded classify match, outside, prerelease, and budget errors.
expect match (
    VersionRange.explain_any("^1.2.0", "1.5.0"),
    VersionRange.explain_any("^1.2.0", "2.0.0"),
    VersionRange.explain_any("^1.2.0", "1.5.0-alpha.1"),
    VersionRange.explain_bounded("^1.2.0", ["1.2.0", "2.0.0"], 1),
) {
    (
        Ok(VersionRange.Explanation.Matched),
        Ok(VersionRange.Explanation.OutsideRange),
        Ok(VersionRange.Explanation.PrereleaseExcluded),
        Err(CandidateBudgetExceeded),
    ) => Bool.True
    _ => Bool.False
}

# VersionRange.compare_counts_bounded tallies added, removed, retained, and excluded candidates.
expect match (
    VersionRange.compare_counts_bounded(
        "^1.0.0",
        "^1.2.0 || ^2.0.0",
        ["0.9.0", "1.1.0", "1.3.0", "2.1.0"],
        8,
    ),
    VersionRange.compare_counts_bounded("bad", "^1.0.0", ["1.0.0"], 4),
    VersionRange.compare_counts_bounded("^1.0.0", "bad", ["1.0.0"], 4),
    VersionRange.compare_counts_bounded("^1.0.0", "^2.0.0", ["1.0.0", "2.0.0"], 1),
) {
    (
        Ok({ added: 1, removed: 1, retained: 1, excluded: 1 }),
        Err(VersionRange.CompareFailure.InvalidBefore),
        Err(VersionRange.CompareFailure.InvalidAfter),
        Err(VersionRange.CompareFailure.CandidateLimit),
    ) => Bool.True
    _ => Bool.False
}
