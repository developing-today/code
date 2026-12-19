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
