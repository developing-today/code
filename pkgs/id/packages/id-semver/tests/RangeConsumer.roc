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
expect VersionRange.satisfies(">=1.2", "1.2.9") == Err(InvalidRange)

expect VersionRange.satisfies("1.0.0 - 2.0.0-beta.3", "2.0.0-beta.2") == Ok(Bool.True)
expect VersionRange.satisfies("1.0.0 - 2.0.0-beta.3", "1.9.0-beta") == Ok(Bool.False)
expect VersionRange.highest("^18446744073709551616.0.0", ["18446744073709551616.1.0", "18446744073709551617.0.0"]) == Ok(Found("18446744073709551616.1.0"))

expect VersionRange.highest_any("^1.2.3 || ~3.1.0", ["1.9.9", "3.1.7", "3.2.1", "2.99.0"]) == Ok(Found("3.1.7"))
expect VersionRange.highest_any("~3.1.0 || ^1.2.3", ["3.1.7+first", "3.1.7+later", "1.9.0"]) == Ok(Found("3.1.7+first"))
expect VersionRange.satisfies_any("1.0 - 1.5 || 3.x", "1.5.8") == Ok(Bool.True)
expect VersionRange.satisfies_any("1.0 - 1.5 || 3.x", "2.0.0") == Ok(Bool.False)
expect VersionRange.satisfies_any("~1.2.3-beta.2 || 2.x", "1.2.3-beta.4") == Ok(Bool.True)
expect VersionRange.satisfies_any("~1.2.3-beta.2 || 2.x", "2.9.0-beta") == Ok(Bool.False)
expect VersionRange.satisfies_any("~1.2.3-beta.2 || 2.x", "1.2.4-beta") == Ok(Bool.False)
expect VersionRange.highest_any("* || nonsense", []) == Err(InvalidRange)
expect VersionRange.satisfies_any("* || nonsense", "1.2.3") == Err(InvalidRange)
expect VersionRange.highest_any("1.x || 2.x", ["2.0.0", "invalid"]) == Err(InvalidVersion)
expect VersionRange.highest_any("1.x || 2.x", []) == Ok(NoMatch)
expect VersionRange.highest_any("1.x || 2.x", ["3.0.0"]) == Ok(NoMatch)
expect VersionRange.satisfies_any("1.x || ", "1.2.3") == Err(InvalidRange)
expect VersionRange.satisfies_any("1.x||2.x", "1.2.3") == Err(InvalidRange)
expect VersionRange.satisfies_any("1.x ||  2.x", "1.2.3") == Err(InvalidRange)
expect VersionRange.satisfies_any(Str.join_with(List.repeat("1.x", 8), " || "), "1.2.3") == Ok(Bool.True)
expect VersionRange.satisfies_any(Str.join_with(List.repeat("1.x", 9), " || "), "1.2.3") == Err(InvalidRange)
expect VersionRange.satisfies_any(Str.join_with(List.repeat("1", 4097), ""), "1.2.3") == Err(InvalidRange)

expect VersionRange.satisfies(">=1.2.3 <2.0.0", "1.2.3") == Ok(Bool.True)
expect VersionRange.satisfies(">=1.2.3 <2.0.0", "2.0.0") == Ok(Bool.False)
expect VersionRange.satisfies(">=1.2.3 <2.0.0", "1.2.2") == Ok(Bool.False)
expect VersionRange.satisfies(">1.2.3 <=2.0.0", "1.2.3") == Ok(Bool.False)
expect VersionRange.highest(">1.2.3 <=2.0.0", ["2.0.1", "1.9.9", "2.0.0+first", "2.0.0+later"]) == Ok(Found("2.0.0+first"))
expect VersionRange.satisfies("=1.2.3+abc", "1.2.3+xyz") == Ok(Bool.True)
expect VersionRange.satisfies(">=1.2.3-beta.2 <2.0.0", "1.2.3-beta.4") == Ok(Bool.True)
expect VersionRange.satisfies(">=1.2.3-beta.2 <2.0.0", "1.2.4-beta.1") == Ok(Bool.False)
expect VersionRange.satisfies_any(">=3.0.0-beta <3.0.0 || >=1.0.0 <4.0.0", "3.0.0-alpha") == Ok(Bool.False)
expect VersionRange.highest_any(">=1.2.3 <2.0.0 || 3.x", ["1.9.9", "3.8.0", "4.0.0"]) == Ok(Found("3.8.0"))
expect VersionRange.highest_any("* || >=1.2.3 <=broken", []) == Err(InvalidRange)
expect VersionRange.satisfies(">=1.2.3  <2.0.0", "1.3.0") == Err(InvalidRange)
expect VersionRange.satisfies(Str.join_with(List.repeat(">=1.2.3", 8), " "), "1.2.3") == Ok(Bool.True)
expect VersionRange.satisfies(Str.join_with(List.repeat(">=1.2.3", 9), " "), "1.2.3") == Err(InvalidRange)

expect VersionRange.matching_any("^1.0.0 || ~3.1.0", ["3.1.9", "2.0.0", "1.7.2+a", "1.0.0", "1.7.2+b"]) == Ok(["3.1.9", "1.7.2+a", "1.0.0", "1.7.2+b"])
expect VersionRange.matching_any("^1.0.0 || 1.x", ["1.8.0", "1.8.0"]) == Ok(["1.8.0", "1.8.0"])
expect VersionRange.matching_any(">=1.2.3-rc.1 <1.2.3 || 1.x", ["1.8.0-rc.9", "1.2.3-rc.2", "1.8.0"]) == Ok(["1.2.3-rc.2", "1.8.0"])
expect VersionRange.matching_any("3.x", ["1.0.0"]) == Ok([])
expect VersionRange.matching_any("3.x", []) == Ok([])
expect VersionRange.matching_any("1.x", ["1.2.0", "broken"]) == Err(InvalidVersion)
expect VersionRange.matching_any("1.x || broken", []) == Err(InvalidRange)

expect VersionRange.lowest_any("^1.2.3 || >=3.1.0-rc.1 <4.0.0",
    ["3.1.0-rc.2", "2.0.0", "1.3.0", "1.2.3+first", "1.2.3+later"]) == Ok(Found("1.2.3+first"))

expect VersionRange.lowest_any(">=3.1.0-rc.1 <4.0.0",
    ["3.1.0", "3.2.0-rc.1", "3.1.0-rc.2", "3.1.0-rc.1"]) == Ok(Found("3.1.0-rc.1"))

expect VersionRange.lowest_any("^1.2.3", ["2.0.0", "3.0.0"]) == Ok(NoMatch)
expect VersionRange.lowest_any("^1.2.3", []) == Ok(NoMatch)
expect VersionRange.lowest_any("^1.2.3 || bad", []) == Err(InvalidRange)
expect VersionRange.lowest_any("^1.2.3", ["1.2.3", "bad"]) == Err(InvalidVersion)

expect VersionRange.matching_any(">=1.2.3-rc.2 <1.2.3 || 2.1.x", [
    "1.2.3-rc.10+build.7", "1.2.3-rc.1", "1.2.3", "1.2.4-rc.3", "2.1.9+ci", "2.2.0",
]) == Ok(["1.2.3-rc.10+build.7", "2.1.9+ci"])

expect {
    versions = ["2.0.0", "1.9.0+first", "1.9.0+later", "1.2.3+old", "1.2.3+alternate"]
    VersionRange.highest("^1.0.0", versions) == Ok(Found("1.9.0+first")) and
        VersionRange.highest_any("^1.0.0 || ^0.4.0", versions) == Ok(Found("1.9.0+first")) and
        VersionRange.lowest_any("^1.0.0 || ^0.4.0", versions) == Ok(Found("1.2.3+old")) and
        VersionRange.highest("^1.0.0", List.append(versions, "invalid")) == Err(InvalidVersion)
}

expect match VersionRange.partition_any("1.* || 2.0.0", ["2.0.0+x", "3.0.0", "1.2.3+old", "2.0.0+x", "2.0.1"]) {
    Ok(result) => result.matching == ["2.0.0+x", "1.2.3+old", "2.0.0+x"] and result.excluded == ["3.0.0", "2.0.1"]
    _ => Bool.False
}

expect match VersionRange.partition_any("1.* || 2.0.0", ["1.2.3", "2.0.1", "bad"]) {
    Err(InvalidVersion) => Bool.True
    _ => Bool.False
}

expect match VersionRange.partition_any(">=1.2.3-beta.1 <1.2.3-beta.2 || <2.0.0",
    ["1.2.3-beta.1+same", "1.2.3-beta.3", "1.2.3", "1.2.3-beta.1+same", "2.0.0"]) {
    Ok(result) =>
        result.matching == ["1.2.3-beta.1+same", "1.2.3", "1.2.3-beta.1+same"] and
        result.excluded == ["1.2.3-beta.3", "2.0.0"]
    _ => Bool.False
}

expect match VersionRange.partition_any("1.* || malformed", []) {
    Err(InvalidRange) => Bool.True
    _ => Bool.False
}

expect match VersionRange.partition_bounded("^1.2.0", ["1.2.0+one", "3.0.0", "1.2.0+one"], 3) {
    Ok(groups) => groups.matching == ["1.2.0+one", "1.2.0+one"] and groups.excluded == ["3.0.0"]
    Err(_) => Bool.False
}
expect match VersionRange.partition_bounded("^1.2.0", ["1.2.0", "not-a-version"], 1) {
    Err(CandidateBudgetExceeded) => Bool.True
    _ => Bool.False
}
expect match VersionRange.partition_bounded("^1.2.0", ["1.2.0", "not-a-version"], 2) {
    Err(InvalidVersion) => Bool.True
    _ => Bool.False
}
expect match VersionRange.partition_bounded("^1.2.0 || nope", ["1.2.0"], 0) {
    Err(InvalidRange) => Bool.True
    _ => Bool.False
}
expect match VersionRange.partition_bounded("^1.2.0", [], 0) {
    Ok(groups) => List.is_empty(groups.matching) and List.is_empty(groups.excluded)
    Err(_) => Bool.False
}

expect {
    candidates = ["1.2.0+first", "1.2.0+later", "1.8.0", "2.0.0"]
    match (VersionRange.highest_bounded("^1.2.0", candidates, 4), VersionRange.lowest_bounded("^1.2.0", candidates, 4)) {
        (Ok(Found("1.8.0")), Ok(Found("1.2.0+first"))) => Bool.True
        _ => Bool.False
    }
}

expect match (VersionRange.highest_bounded("^1.2.0", ["1.2.0", "bad"], 1),
    VersionRange.lowest_bounded("^1.2.0", ["1.2.0", "bad"], 2),
    VersionRange.highest_bounded("^1.2.0 || bad", ["1.2.0"], 0),
    VersionRange.lowest_bounded("^1.2.0", [], 0)) {
    (Err(CandidateBudgetExceeded), Err(InvalidVersion), Err(InvalidRange), Ok(NoMatch)) => Bool.True
    _ => Bool.False
}

expect match (
    VersionRange.explain_any("1.x", "1.4.0-dev.2"),
    VersionRange.explain_any("1.x", "2.0.0-dev.1"),
    VersionRange.explain_any("1.x || >=1.4.0-dev.1 <1.4.0", "1.4.0-dev.2"),
    VersionRange.explain_any("^1.2.0", "1.4.0-dev.2"),
    VersionRange.explain_any("1.x || bogus", "bad"),
    VersionRange.explain_any("1.x", "bad"),
) {
    (Ok(VersionRange.Explanation.PrereleaseExcluded), Ok(VersionRange.Explanation.OutsideRange),
        Ok(VersionRange.Explanation.Matched), Ok(VersionRange.Explanation.PrereleaseExcluded),
        Err(InvalidRange), Err(InvalidVersion)) => Bool.True
    _ => Bool.False
}

expect List.all(["*", "1.x", "^1.2.0", "1.1 - 2.0", ">=1.3.0-dev.1 <1.4.0", "2.0.0", "1.x || 2.0.0-dev.2"], |rule_text|
    List.all(["1.2.0", "1.3.0-dev.2", "2.0.0-dev.2", "2.0.0+build", "3.0.0"], |value|
        match (VersionRange.explain_any(rule_text, value), VersionRange.satisfies_any(rule_text, value)) {
            (Ok(VersionRange.Explanation.Matched), Ok(Bool.True)) => Bool.True
            (Ok(VersionRange.Explanation.PrereleaseExcluded), Ok(Bool.False)) => Bool.True
            (Ok(VersionRange.Explanation.OutsideRange), Ok(Bool.False)) => Bool.True
            _ => Bool.False
        }
    )
)

expect match VersionRange.explain_bounded("1.x || 2.0.0-dev.2",
    ["1.2.0+first", "1.4.0-dev.2", "3.0.0", "2.0.0-dev.2+ci", "1.2.0+first"], 5) {
    Ok([
        { candidate: "1.2.0+first", explanation: VersionRange.Explanation.Matched },
        { candidate: "1.4.0-dev.2", explanation: VersionRange.Explanation.PrereleaseExcluded },
        { candidate: "3.0.0", explanation: VersionRange.Explanation.OutsideRange },
        { candidate: "2.0.0-dev.2+ci", explanation: VersionRange.Explanation.Matched },
        { candidate: "1.2.0+first", explanation: VersionRange.Explanation.Matched },
    ]) => Bool.True
    _ => Bool.False
}

expect match (
    VersionRange.explain_bounded("1.x || nope", ["bad"], 0),
    VersionRange.explain_bounded("1.x", ["1.2.0", "bad"], 1),
    VersionRange.explain_bounded("1.x", ["1.2.0", "bad"], 2),
    VersionRange.explain_bounded("1.x", [], 0),
) {
    (Err(InvalidRange), Err(CandidateBudgetExceeded), Err(InvalidVersion), Ok([])) => Bool.True
    _ => Bool.False
}

expect {
    broad_one = "1.x"
    explicit_preview = ">=1.2.0-dev.2 <1.2.0"
    broad_two = "2.x"
    branch_orders = [
        [broad_one, explicit_preview, broad_two], [broad_one, broad_two, explicit_preview],
        [explicit_preview, broad_one, broad_two], [explicit_preview, broad_two, broad_one],
        [broad_two, broad_one, explicit_preview], [broad_two, explicit_preview, broad_one],
    ]
    ordered_expected = [
        ("1.2.0-dev.1", 1.U8), ("1.2.0-dev.2+ci", 2), ("1.2.1-dev.2", 1),
        ("2.1.0-dev.2", 1), ("3.0.0-dev.2", 0), ("2.1.0+local", 2), ("1.2.0-dev.2+ci", 2),
    ]
    ordered_candidates = List.map(ordered_expected, |(value, _)| value)
    List.all(branch_orders, |branches| match VersionRange.explain_bounded(Str.join_with(branches, " || "),
        ordered_candidates, List.len(ordered_candidates)) {
        Ok(candidate_rows) => List.map(candidate_rows, |row| {
            code : U8
            code = match row.explanation {
                VersionRange.Explanation.Matched => 2
                VersionRange.Explanation.PrereleaseExcluded => 1
                VersionRange.Explanation.OutsideRange => 0
            }
            (row.candidate, code)
        }) == ordered_expected
        _ => Bool.False
    })
}

expect match VersionRange.compare_bounded("1.x || 3.x", ">=1.4.0-beta.1 <1.4.0 || 2.x || 3.x",
    ["1.1.0+a", "1.4.0-beta.2", "2.0.0", "3.2.1", "4.0.0", "1.1.0+a"], 6) {
    Ok(comparison_rows) => List.map(comparison_rows, |row| (row.candidate, row.before_matches, row.after_matches)) == [
        ("1.1.0+a", Bool.True, Bool.False), ("1.4.0-beta.2", Bool.False, Bool.True), ("2.0.0", Bool.False, Bool.True),
        ("3.2.1", Bool.True, Bool.True), ("4.0.0", Bool.False, Bool.False), ("1.1.0+a", Bool.True, Bool.False),
    ]
    _ => Bool.False
}

expect match (
    VersionRange.compare_bounded("nonsense", "2.x", ["bad"], 0),
    VersionRange.compare_bounded("1.x", "nonsense", ["bad"], 0),
    VersionRange.compare_bounded("1.x", "2.x", ["bad"], 0),
    VersionRange.compare_bounded("1.x", "2.x", ["1.0.0", "bad"], 2),
    VersionRange.compare_bounded("1.x", "2.x", [], 0),
) {
    (Err(VersionRange.CompareFailure.InvalidBefore), Err(VersionRange.CompareFailure.InvalidAfter),
        Err(VersionRange.CompareFailure.CandidateLimit), Err(VersionRange.CompareFailure.InvalidCandidate), Ok([])) => Bool.True
    _ => Bool.False
}

expect {
    compare_range_set = ["*", "^0.2.0", "~1.2.0", "1.2 - 1.4", ">=1.2.3-rc.1 <1.2.3 || 3.x", "2.0.0+linux"]
    compare_values = ["0.2.1", "0.3.0", "1.2.3-rc.7", "1.2.3+ci", "1.4.9", "2.0.0+darwin", "3.2.0", "1.2.3+ci"]
    List.all(compare_range_set, |left_range| List.all(compare_range_set, |right_range|
        match VersionRange.compare_bounded(left_range, right_range, compare_values, List.len(compare_values)) {
            Err(_) => Bool.False
            Ok(checked_rows) => List.map(checked_rows, |row| row.candidate) == compare_values
                and List.all(checked_rows, |row| match (
                    VersionRange.satisfies_any(left_range, row.candidate),
                    VersionRange.satisfies_any(right_range, row.candidate),
                ) {
                    (Ok(left_matches), Ok(right_matches)) =>
                        left_matches == row.before_matches and right_matches == row.after_matches
                    _ => Bool.False
                })
        }))
}

expect match (
    VersionRange.compare_counts_bounded("1.x || 3.x", ">=1.4.0-beta.1 <1.4.0 || 2.x || 3.x",
        ["1.1.0+a", "1.4.0-beta.2", "2.0.0", "3.2.1", "4.0.0", "1.1.0+a"], 6),
    VersionRange.compare_counts_bounded("1.x", "2.x", [], 0),
    VersionRange.compare_counts_bounded("1.x", "2.x", ["1.1.0", "bad"], 1),
    VersionRange.compare_counts_bounded("1.x", "2.x", ["1.1.0", "bad"], 2),
    VersionRange.compare_counts_bounded("1.x", "nope", [], 0),
) {
    (Ok({ added: 2, removed: 2, retained: 1, excluded: 1 }),
        Ok({ added: 0, removed: 0, retained: 0, excluded: 0 }),
        Err(VersionRange.CompareFailure.CandidateLimit),
        Err(VersionRange.CompareFailure.InvalidCandidate),
        Err(VersionRange.CompareFailure.InvalidAfter)) => Bool.True
    _ => Bool.False
}

expect {
    count_ranges = ["*", "^0.2.0", "~1.2.0", "1.2 - 1.4", ">=1.2.3-rc.1 <1.2.3 || 3.x", "2.0.0+linux"]
    count_candidates = ["0.2.1", "0.3.0", "1.2.3-rc.7", "1.2.3+ci", "1.4.9", "2.0.0+darwin", "3.2.0", "1.2.3+ci"]
    budget = List.len(count_candidates)
    List.all(count_ranges, |left_range| List.all(count_ranges, |right_range|
        match (
            VersionRange.compare_counts_bounded(left_range, right_range, count_candidates, budget),
            VersionRange.compare_counts_bounded(right_range, left_range, count_candidates, budget),
            VersionRange.matching_any(left_range, count_candidates),
            VersionRange.matching_any(right_range, count_candidates),
        ) {
            (Ok(forward), Ok(backward), Ok(left_matches), Ok(right_matches)) =>
                forward.added == backward.removed and forward.removed == backward.added
                    and forward.retained == backward.retained and forward.excluded == backward.excluded
                    and forward.retained + forward.removed == List.len(left_matches)
                    and forward.retained + forward.added == List.len(right_matches)
                    and forward.added + forward.removed + forward.retained + forward.excluded == budget
            _ => Bool.False
        }))
}
