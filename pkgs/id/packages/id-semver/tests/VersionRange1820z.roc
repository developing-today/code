import semver.Semver
import semver.VersionRange

VersionRange1820z := {}.{}

# Caret boundary behavior across major >= 1, 0.x.y, and 0.0.x.
expect VersionRange.satisfies("^1.2.3", "1.2.3") == Ok(Bool.True)
expect VersionRange.satisfies("^1.2.3", "1.99.99") == Ok(Bool.True)
expect VersionRange.satisfies("^1.2.3", "2.0.0") == Ok(Bool.False)
expect VersionRange.satisfies("^1.2.3", "1.2.2") == Ok(Bool.False)

expect VersionRange.satisfies("^0.2.3", "0.2.3") == Ok(Bool.True)
expect VersionRange.satisfies("^0.2.3", "0.2.9") == Ok(Bool.True)
expect VersionRange.satisfies("^0.2.3", "0.3.0") == Ok(Bool.False)

expect VersionRange.satisfies("^0.0.3", "0.0.3") == Ok(Bool.True)
expect VersionRange.satisfies("^0.0.3", "0.0.4") == Ok(Bool.False)
expect VersionRange.satisfies("^0.0.3", "0.0.2") == Ok(Bool.False)

# Tilde and hyphen inclusive/exclusive bounds.
expect VersionRange.satisfies("~1.2.3", "1.2.3") == Ok(Bool.True)
expect VersionRange.satisfies("~1.2.3", "1.2.99") == Ok(Bool.True)
expect VersionRange.satisfies("~1.2.3", "1.3.0") == Ok(Bool.False)
expect VersionRange.satisfies("1.2.3 - 2.3.4", "1.2.3") == Ok(Bool.True)
expect VersionRange.satisfies("1.2.3 - 2.3.4", "2.3.4") == Ok(Bool.True)
expect VersionRange.satisfies("1.2.3 - 2.3.4", "2.3.5") == Ok(Bool.False)

# Disjunction and conjunction with prerelease opt-in and build-metadata tie-breaking.
expect VersionRange.highest_any(
    ">=1.0.0 <2.0.0 || >=3.1.0 <=3.1.5",
    ["0.9.9", "1.5.0", "2.0.0", "3.1.5+a", "3.1.5+b", "3.1.6"],
) == Ok(Found("3.1.5+a"))

expect VersionRange.matching_any(
    "^1.2.0 || ~2.0.1",
    ["1.1.9", "1.2.0", "1.8.4", "2.0.0", "2.0.9", "2.1.0"],
) == Ok(["1.2.0", "1.8.4", "2.0.9"])

# Prerelease versions do not match ranges whose comparators do not name that tuple.
expect VersionRange.satisfies(">=1.0.0 <2.0.0", "1.5.0-alpha.1") == Ok(Bool.False)
expect VersionRange.satisfies(">=1.5.0-alpha.1 <2.0.0", "1.5.0-alpha.2") == Ok(Bool.True)

# Invalid ranges fail closed with Err(InvalidRange).
expect VersionRange.satisfies("", "1.0.0") == Err(InvalidRange)
expect VersionRange.satisfies("^01.2.3", "1.2.3") == Err(InvalidRange)
expect VersionRange.satisfies(">=1.0.0  <2.0.0", "1.5.0") == Err(InvalidRange)
expect VersionRange.satisfies_any("1.x || ", "1.0.0") == Err(InvalidRange)
expect VersionRange.satisfies_any(Str.join_with(List.repeat("1.x", 9), " || "), "1.0.0") == Err(InvalidRange)

# Semver predicates and canonical formatting round-trips.
expect match (Semver.parse("0.4.2"), Semver.parse("1.2.3-rc.1+meta"), Semver.parse("2.0.0+build.9")) {
    (Ok(zero), Ok(pre), Ok(stable)) =>
        !Semver.is_stable(zero) and !Semver.is_prerelease(zero)
            and !Semver.is_stable(pre) and Semver.is_prerelease(pre)
            and Semver.format(pre) == "1.2.3-rc.1"
            and Semver.is_stable(stable) and !Semver.is_prerelease(stable)
            and Semver.format(stable) == "2.0.0"
            and Semver.release_core("1.2.3-rc.1+meta") == Ok("1.2.3")
    _ => Bool.False
}
