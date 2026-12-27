import semver.VersionRange

RangeConsumer := {}.{}

expect VersionRange.highest("^1.2.3", ["1.2.3", "1.9.0", "2.0.0"]) == Ok(Found("1.9.0"))
expect VersionRange.highest("~1.2.3", ["1.2.2", "1.2.9", "1.3.0"]) == Ok(Found("1.2.9"))
expect VersionRange.highest("^0.2.3", ["0.2.3", "0.2.10", "0.3.0"]) == Ok(Found("0.2.10"))
expect VersionRange.highest("^0.0.3", ["0.0.2", "0.0.3", "0.0.4"]) == Ok(Found("0.0.3"))
expect VersionRange.highest("^0.0", ["0.0.4", "0.0.20", "0.1.0"]) == Ok(Found("0.0.20"))
expect VersionRange.highest("~1", ["1.0.0", "1.9.2", "2.0.0"]) == Ok(Found("1.9.2"))
expect VersionRange.highest("1.2 - 2.3", ["1.1.9", "2.3.99", "2.4.0"]) == Ok(Found("2.3.99"))
expect VersionRange.highest("1.2.3 - 2.3.4", ["1.2.2", "2.3.4", "2.3.5"]) == Ok(Found("2.3.4"))
expect VersionRange.highest("1.2.X", ["1.2.1", "1.2.8", "1.3.0", "1.2.9-beta"]) == Ok(Found("1.2.8"))
expect VersionRange.satisfies("~1.2.3-beta.2", "1.2.3-beta.4") == Ok(Bool.True)
expect VersionRange.satisfies("~1.2.3-beta.2", "1.2.4-beta.2") == Ok(Bool.False)
expect VersionRange.satisfies("~1.2.3-beta.2", "1.2.3-beta.1") == Ok(Bool.False)
expect VersionRange.satisfies("*", "2.0.0-beta") == Ok(Bool.False)
expect VersionRange.satisfies("1.0.0-beta+build.2", "1.0.0-beta+build.7") == Ok(Bool.True)
expect VersionRange.highest("1.x", ["1.9.0+first", "1.9.0+second"]) == Ok(Found("1.9.0+first"))
expect VersionRange.highest("1.x", ["2.0.0"]) == Ok(NoMatch)
expect VersionRange.highest("1.x", ["1.0.0", "broken"]) == Err(InvalidVersion)
expect VersionRange.highest("", []) == Err(InvalidRange)
expect VersionRange.satisfies("1.x.4", "1.2.4") == Err(InvalidRange)
expect VersionRange.satisfies("^1.02", "1.2.9") == Err(InvalidRange)
expect VersionRange.satisfies(">=1.2.3", "1.2.9") == Err(InvalidRange)

expect VersionRange.satisfies("1.0.0 - 2.0.0-beta.3", "2.0.0-beta.2") == Ok(Bool.True)
expect VersionRange.satisfies("1.0.0 - 2.0.0-beta.3", "1.9.0-beta") == Ok(Bool.False)
expect VersionRange.highest("^18446744073709551616.0.0", ["18446744073709551616.1.0", "18446744073709551617.0.0"]) == Ok(Found("18446744073709551616.1.0"))
