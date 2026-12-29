import Semver

Version : { major : Str, minor : Str, patch : Str, prerelease : List(Str) }
Bound : { version : Version, parts : U64 }
Comparison : [Below, AtOrBelow, Above, AtOrAbove, EqualTo]
Comparator : { comparison : Comparison, bound : Bound }
Rule : [Exact(Bound), Prefix(Bound), AtLeast(Bound, U64), Between(Bound, Bound), Intersection(List(Comparator))]
Failure : [InvalidRange, InvalidVersion]
Selection : [Found(Str), NoMatch]
Partition : { matching : List(Str), excluded : List(Str) }
CandidateBudgetFailure : [InvalidRange, InvalidVersion, CandidateBudgetExceeded]
Best : [Chosen({ text : Str, version : Version }), Unchosen]

## Supported single npm-style expressions; see the package README for limits.
VersionRange := {}.{
    satisfies : Str, Str -> Try(Bool, Failure)
    satisfies = |range, candidate| match parse_range(range) {
        Err(_) => Err(InvalidRange)
        Ok(rule) => evaluate(rule, candidate)
    }

    highest : Str, List(Str) -> Try(Selection, Failure)
    highest = |range, candidates| match parse_range(range) {
        Err(_) => Err(InvalidRange)
        Ok(rule) => select_matching([rule], candidates, Bool.False)
    }

    ## One to eight alternatives separated by the literal " || ".
    ## A malformed branch invalidates the whole expression.
    satisfies_any : Str, Str -> Try(Bool, Failure)
    satisfies_any = |range, candidate| match parse_alternatives(range) {
        Err(_) => Err(InvalidRange)
        Ok(rules) => evaluate_any(rules, candidate)
    }

    Explanation := [Matched, OutsideRange, PrereleaseExcluded].{}

    ## Report why no branch accepted a valid candidate. A match in any
    ## branch wins; otherwise a passing bound can still exclude a prerelease.
    explain_any : Str, Str -> Try(Explanation, Failure)
    explain_any = |range, candidate| match parse_alternatives(range) {
        Err(_) => Err(InvalidRange)
        Ok(rules) => match Semver.parse(candidate) {
            Err(_) => Err(InvalidVersion)
            Ok(version) => Ok(classify(rules, version))
        }
    }

    ExplainedCandidate := { candidate : Str, explanation : Explanation }.{}

    ## Parse the range once, check the candidate budget, then explain each
    ## candidate in input order. A malformed input refuses the entire batch.
    explain_bounded : Str, List(Str), U64 -> Try(List(ExplainedCandidate), CandidateBudgetFailure)
    explain_bounded = |range, candidates, maximum| match parse_alternatives(range) {
        Err(_) => Err(InvalidRange)
        Ok(rules) => if List.len(candidates) > maximum { Err(CandidateBudgetExceeded) }
            else {
                List.fold_until(candidates, Ok([]), |acc, candidate| match acc {
                    Err(problem) => Break(Err(problem))
                    Ok(rows) => match Semver.parse(candidate) {
                        Err(_) => Break(Err(InvalidVersion))
                        Ok(version) => Continue(Ok(List.append(rows, { candidate, explanation: classify(rules, version) })))
                    }
                })
            }
    }

    ComparedCandidate := { candidate : Str, before_matches : Bool, after_matches : Bool }.{}
    CompareFailure := [InvalidBefore, InvalidAfter, InvalidCandidate, CandidateLimit].{
        is_eq : CompareFailure, CompareFailure -> Bool
        is_eq = |a, b| match (a, b) {
            (InvalidBefore, InvalidBefore) => Bool.True
            (InvalidAfter, InvalidAfter) => Bool.True
            (InvalidCandidate, InvalidCandidate) => Bool.True
            (CandidateLimit, CandidateLimit) => Bool.True
            _ => Bool.False
        }
    }

    ## Compare acceptance over the supplied candidates, not over the space
    ## of all possible versions. Never return a partial comparison.
    compare_bounded : Str, Str, List(Str), U64 -> Try(List(ComparedCandidate), CompareFailure)
    compare_bounded = |before, after, candidates, maximum| match parse_alternatives(before) {
        Err(_) => Err(CompareFailure.InvalidBefore)
        Ok(before_rules) => match parse_alternatives(after) {
            Err(_) => Err(CompareFailure.InvalidAfter)
            Ok(after_rules) => if List.len(candidates) > maximum { Err(CompareFailure.CandidateLimit) }
                else {
                    List.fold_until(candidates, Ok([]), |acc, candidate| match acc {
                        Err(reason) => Break(Err(reason))
                        Ok(rows) => match Semver.parse(candidate) {
                            Err(_) => Break(Err(CompareFailure.InvalidCandidate))
                            Ok(version) => Continue(Ok(List.append(rows, {
                                candidate,
                                before_matches: List.any(before_rules, |rule| matches_rule(rule, version)),
                                after_matches: List.any(after_rules, |rule| matches_rule(rule, version)),
                            })))
                        }
                    })
                }
        }
    }

    ComparisonCounts := { added : U64, removed : U64, retained : U64, excluded : U64 }.{}

    ## Count how the two ranges treat supplied candidates. Duplicates
    ## count separately; this is not a proof of general range compatibility.
    compare_counts_bounded : Str, Str, List(Str), U64 -> Try(ComparisonCounts, CompareFailure)
    compare_counts_bounded = |before, after, candidates, maximum| match compare_bounded(before, after, candidates, maximum) {
        Err(reason) => Err(reason)
        Ok(rows) => {
            zero : ComparisonCounts
            zero = { added: 0, removed: 0, retained: 0, excluded: 0 }
            Ok(List.fold(rows, zero, |counts, row| match (row.before_matches, row.after_matches) {
                (Bool.False, Bool.True) => { ..counts, added: counts.added + 1 }
                (Bool.True, Bool.False) => { ..counts, removed: counts.removed + 1 }
                (Bool.True, Bool.True) => { ..counts, retained: counts.retained + 1 }
                (Bool.False, Bool.False) => { ..counts, excluded: counts.excluded + 1 }
            }))
        }
    }

    ## Return every qualifying input in original order, including build metadata.
    ## Branch overlap contributes once per input; malformed inputs reject the batch.
    matching_any : Str, List(Str) -> Try(List(Str), Failure)
    matching_any = |range, candidates| match parse_alternatives(range) {
        Err(_) => Err(InvalidRange)
        Ok(rules) => List.fold(candidates, Ok([]), |acc, candidate| match acc {
            Err(problem) => Err(problem)
            Ok(found) => match evaluate_any(rules, candidate) {
                Err(problem) => Err(problem)
                Ok(Bool.True) => Ok(List.append(found, candidate))
                Ok(Bool.False) => Ok(found)
            }
        })
    }

    ## Partition once for callers displaying both results and exclusions.
    ## Preserve source order, duplicates and original build spelling.
    partition_any : Str, List(Str) -> Try(Partition, Failure)
    partition_any = |range, candidates| match parse_alternatives(range) {
        Err(_) => Err(InvalidRange)
        Ok(rules) => partition_candidates(rules, candidates)
    }

    ## Validate the range first. An over-budget list is refused before
    ## parsing candidates or constructing either output list.
    partition_bounded : Str, List(Str), U64 -> Try(Partition, CandidateBudgetFailure)
    partition_bounded = |range, candidates, maximum| match parse_alternatives(range) {
        Err(_) => Err(InvalidRange)
        Ok(rules) => if List.len(candidates) > maximum {
            Err(CandidateBudgetExceeded)
        } else {
            match partition_candidates(rules, candidates) {
                Ok(groups) => Ok(groups)
                Err(InvalidRange) => Err(InvalidRange)
                Err(InvalidVersion) => Err(InvalidVersion)
            }
        }
    }

    highest_any : Str, List(Str) -> Try(Selection, Failure)
    highest_any = |range, candidates| select_any(range, candidates, Bool.False)

    ## Select the lowest matching input, retaining the first input on a tie.
    lowest_any : Str, List(Str) -> Try(Selection, Failure)
    lowest_any = |range, candidates| select_any(range, candidates, Bool.True)
    ## Inspect at most the caller's candidate budget before choosing.
    ## As with partition_bounded, validate every range alternative first.
    highest_bounded : Str, List(Str), U64 -> Try(Selection, CandidateBudgetFailure)
    highest_bounded = |range, candidates, maximum| select_bounded(range, candidates, maximum, Bool.False)

    lowest_bounded : Str, List(Str), U64 -> Try(Selection, CandidateBudgetFailure)
    lowest_bounded = |range, candidates, maximum| select_bounded(range, candidates, maximum, Bool.True)

    ## Select the lowest matching candidate for a single range expression.
    lowest : Str, List(Str) -> Try(Selection, Failure)
    lowest = |range, candidates| match parse_range(range) {
        Err(_) => Err(InvalidRange)
        Ok(rule) => select_matching([rule], candidates, Bool.True)
    }

    ## True when the range (including " || " alternatives) parses cleanly.
    is_valid_range : Str -> Bool
    is_valid_range = |range| match parse_alternatives(range) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## Count how many candidates satisfy at least one range alternative.
    count_matching : Str, List(Str) -> Try(U64, Failure)
    count_matching = |range, candidates| match matching_any(range, candidates) {
        Ok(found) => Ok(List.len(found))
        Err(problem) => Err(problem)
    }

    ## True when at least one candidate satisfies the range expression.
    has_match : Str, List(Str) -> Try(Bool, Failure)
    has_match = |range, candidates| match highest_any(range, candidates) {
        Ok(Found(_)) => Ok(Bool.True)
        Ok(NoMatch) => Ok(Bool.False)
        Err(problem) => Err(problem)
    }

    ## True when the range parses cleanly and every candidate satisfies at least one branch.
    all_match : Str, List(Str) -> Try(Bool, Failure)
    all_match = |range, candidates| match partition_any(range, candidates) {
        Ok(groups) => Ok(List.is_empty(groups.excluded))
        Err(problem) => Err(problem)
    }

    ## Return every valid candidate excluded by the range in original input order.
    excluding_any : Str, List(Str) -> Try(List(Str), Failure)
    excluding_any = |range, candidates| match partition_any(range, candidates) {
        Ok(groups) => Ok(groups.excluded)
        Err(problem) => Err(problem)
    }

    ## Return the number of " || " alternatives (1..8) in a valid range expression.
    alternative_count : Str -> Try(U64, [InvalidRange])
    alternative_count = |range| match parse_alternatives(range) {
        Ok(rules) => Ok(List.len(rules))
        Err(InvalidRange) => Err(InvalidRange)
    }

    ## Validate range and candidate budget first, then return matching candidates in input order.
    matching_bounded : Str, List(Str), U64 -> Try(List(Str), CandidateBudgetFailure)
    matching_bounded = |range, candidates, maximum| match partition_bounded(range, candidates, maximum) {
        Ok(groups) => Ok(groups.matching)
        Err(problem) => Err(problem)
    }

    ## Validate range and candidate budget first, then return excluded candidates in input order.
    excluding_bounded : Str, List(Str), U64 -> Try(List(Str), CandidateBudgetFailure)
    excluding_bounded = |range, candidates, maximum| match partition_bounded(range, candidates, maximum) {
        Ok(groups) => Ok(groups.excluded)
        Err(problem) => Err(problem)
    }

    ## Count matching candidates after enforcing the range syntax and candidate budget.
    count_matching_bounded : Str, List(Str), U64 -> Try(U64, CandidateBudgetFailure)
    count_matching_bounded = |range, candidates, maximum| match partition_bounded(range, candidates, maximum) {
        Ok(groups) => Ok(List.len(groups.matching))
        Err(problem) => Err(problem)
    }

    ## True when `before` and `after` accept the exact same subset of `candidates` within `maximum`.
    ranges_agree_bounded : Str, Str, List(Str), U64 -> Try(Bool, CompareFailure)
    ranges_agree_bounded = |before, after, candidates, maximum| match compare_counts_bounded(before, after, candidates, maximum) {
        Ok(counts) => Ok(counts.added == 0 and counts.removed == 0)
        Err(reason) => Err(reason)
    }

    ## True when `after` adds zero candidates compared to `before` over the bounded candidate set.
    is_narrowing_bounded : Str, Str, List(Str), U64 -> Try(Bool, CompareFailure)
    is_narrowing_bounded = |before, after, candidates, maximum| match compare_counts_bounded(before, after, candidates, maximum) {
        Ok(counts) => Ok(counts.added == 0)
        Err(reason) => Err(reason)
    }

    ## True when `after` removes zero candidates compared to `before` over the bounded candidate set.
    is_widening_bounded : Str, Str, List(Str), U64 -> Try(Bool, CompareFailure)
    is_widening_bounded = |before, after, candidates, maximum| match compare_counts_bounded(before, after, candidates, maximum) {
        Ok(counts) => Ok(counts.removed == 0)
        Err(reason) => Err(reason)
    }

    ## Bounded counterpart to `has_match`: enforce range syntax and candidate budget first.
    has_match_bounded : Str, List(Str), U64 -> Try(Bool, CandidateBudgetFailure)
    has_match_bounded = |range, candidates, maximum| match highest_bounded(range, candidates, maximum) {
        Ok(Found(_)) => Ok(Bool.True)
        Ok(NoMatch) => Ok(Bool.False)
        Err(problem) => Err(problem)
    }

    ## Bounded counterpart to `all_match`: enforce range syntax and candidate budget first.
    all_match_bounded : Str, List(Str), U64 -> Try(Bool, CandidateBudgetFailure)
    all_match_bounded = |range, candidates, maximum| match partition_bounded(range, candidates, maximum) {
        Ok(groups) => Ok(List.is_empty(groups.excluded))
        Err(problem) => Err(problem)
    }

    ## Count excluded candidates after enforcing the range syntax and candidate budget.
    count_excluding_bounded : Str, List(Str), U64 -> Try(U64, CandidateBudgetFailure)
    count_excluding_bounded = |range, candidates, maximum| match partition_bounded(range, candidates, maximum) {
        Ok(groups) => Ok(List.len(groups.excluded))
        Err(problem) => Err(problem)
    }

    ExplanationCounts := { matched : U64, outside_range : U64, prerelease_excluded : U64 }.{}

    ## Summarize `explain_bounded` outcomes into per-category counts in one pass.
    explain_counts_bounded : Str, List(Str), U64 -> Try(ExplanationCounts, CandidateBudgetFailure)
    explain_counts_bounded = |range, candidates, maximum| match explain_bounded(range, candidates, maximum) {
        Err(problem) => Err(problem)
        Ok(rows) => {
            zero : ExplanationCounts
            zero = { matched: 0, outside_range: 0, prerelease_excluded: 0 }
            Ok(List.fold(rows, zero, |counts, row| match row.explanation {
                Explanation.Matched => { ..counts, matched: counts.matched + 1 }
                Explanation.OutsideRange => { ..counts, outside_range: counts.outside_range + 1 }
                Explanation.PrereleaseExcluded => { ..counts, prerelease_excluded: counts.prerelease_excluded + 1 }
            }))
        }
    }
}

classify : List(Rule), Version -> VersionRange.Explanation
classify = |rules, version|
    if List.any(rules, |rule| matches_rule(rule, version)) { VersionRange.Explanation.Matched }
    else if List.any(rules, |rule| matches_bounds(rule, version)) { VersionRange.Explanation.PrereleaseExcluded }
    else { VersionRange.Explanation.OutsideRange }

partition_candidates : List(Rule), List(Str) -> Try(Partition, Failure)
partition_candidates = |rules, candidates|
    List.fold_until(candidates, Ok({ matching: [], excluded: [] }), |acc, candidate| match acc {
        Err(problem) => Break(Err(problem))
        Ok(groups) => match evaluate_any(rules, candidate) {
            Err(problem) => Break(Err(problem))
            Ok(Bool.True) => Continue(Ok({ ..groups, matching: List.append(groups.matching, candidate) }))
            Ok(Bool.False) => Continue(Ok({ ..groups, excluded: List.append(groups.excluded, candidate) }))
        }
    })

wildcard : Str -> Bool
wildcard = |text| text == "*" or text == "x" or text == "X"

make_bound : Str -> Try(Bound, [InvalidRange])
make_bound = |text| match Semver.parse(text) {
    Ok(version) => Ok({ version, parts: 3 })
    Err(_) => {
        fields = Str.split_on(text, ".")
        major = List.get(fields, 0) ?? ""
        minor = List.get(fields, 1) ?? "*"
        patch = List.get(fields, 2) ?? "*"
        if List.len(fields) > 3 or major == "" or minor == "" or patch == ""
            or (wildcard(major) and !wildcard(minor)) or !wildcard(patch) {
            Err(InvalidRange)
        } else {
            parts = if wildcard(major) { 0 } else if wildcard(minor) { 1 } else { 2 }
            normalized = Str.join_with([
                if parts >= 1 { major } else { "0" },
                if parts >= 2 { minor } else { "0" },
                "0",
            ], ".")
            match Semver.parse(normalized) {
                Ok(version) => if List.is_empty(version.prerelease) and !Str.contains(normalized, "+") {
                    Ok({ version, parts })
                } else { Err(InvalidRange) }
                Err(_) => Err(InvalidRange)
            }
        }
    }
}

caret_width : Bound -> U64
caret_width = |bound| {
    if bound.parts == 0 { 0 }
    else if bound.version.major != "0" or bound.parts == 1 { 1 }
    else if bound.version.minor != "0" or bound.parts == 2 { 2 }
    else { 3 }
}

parse_single : Str -> Try(Rule, [InvalidRange])
parse_single = |text| {
    caret = Str.starts_with(text, "^")
    tilde = Str.starts_with(text, "~")
    operand = if caret or tilde { Str.from_utf8_lossy(List.drop_first(Str.to_utf8(text), 1)) } else { text }
    match make_bound(operand) {
        Err(_) => Err(InvalidRange)
        Ok(bound) => if caret { Ok(AtLeast(bound, caret_width(bound))) }
        else if tilde { Ok(AtLeast(bound, if bound.parts < 2 { bound.parts } else { 2 })) }
        else if bound.parts == 3 { Ok(Exact(bound)) }
        else { Ok(Prefix(bound)) }
    }
}

starts_comparator : Str -> Bool
starts_comparator = |text| Str.starts_with(text, "<") or Str.starts_with(text, ">") or Str.starts_with(text, "=")

parse_comparator : Str -> Try(Comparator, [InvalidRange])
parse_comparator = |text| {
    if !starts_comparator(text) {
        Err(InvalidRange)
    } else {
        (comparison, width) =
            if Str.starts_with(text, "<=") { (AtOrBelow, 2) }
            else if Str.starts_with(text, ">=") { (AtOrAbove, 2) }
            else if Str.starts_with(text, "<") { (Below, 1) }
            else if Str.starts_with(text, ">") { (Above, 1) }
            else { (EqualTo, 1) }
        operand = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(text), width))
        match Semver.parse(operand) {
            Ok(version) => Ok({ comparison, bound: { version, parts: 3 } })
            Err(_) => Err(InvalidRange)
        }
    }
}

parse_intersection : Str -> Try(Rule, [InvalidRange])
parse_intersection = |text| {
    pieces = Str.split_on(text, " ")
    if List.len(pieces) > 8 {
        Err(InvalidRange)
    } else {
        result = List.fold(pieces, Ok([]), |acc, piece| match (acc, parse_comparator(piece)) {
            (Ok(comparators), Ok(comparator)) => Ok(List.append(comparators, comparator))
            _ => Err(InvalidRange)
        })
        match result {
            Ok(comparators) => Ok(Intersection(comparators))
            Err(_) => Err(InvalidRange)
        }
    }
}

parse_range : Str -> Try(Rule, [InvalidRange])
parse_range = |text| {
    if List.len(Str.to_utf8(text)) > 1027 {
        Err(InvalidRange)
    } else if starts_comparator(text) {
        parse_intersection(text)
    } else {
        ranges = Str.split_on(text, " - ")
        match List.len(ranges) {
            1 => parse_single(text)
            2 => match (make_bound(List.get(ranges, 0) ?? ""), make_bound(List.get(ranges, 1) ?? "")) {
                (Ok(lower), Ok(upper)) => Ok(Between(lower, upper))
                _ => Err(InvalidRange)
            }
            _ => Err(InvalidRange)
        }
    }
}


parse_alternatives : Str -> Try(List(Rule), [InvalidRange])
parse_alternatives = |text| {
    if List.len(Str.to_utf8(text)) > 4096 {
        Err(InvalidRange)
    } else {
        parts = Str.split_on(text, " || ")
        if List.is_empty(parts) or List.len(parts) > 8 {
            Err(InvalidRange)
        } else {
            List.fold(parts, Ok([]), |acc, part| match (acc, parse_range(part)) {
                (Ok(rules), Ok(rule)) => Ok(List.append(rules, rule))
                _ => Err(InvalidRange)
            })
        }
    }
}

same_prefix : Version, Version, U64 -> Bool
same_prefix = |a, b, width| {
    (width < 1 or a.major == b.major) and (width < 2 or a.minor == b.minor) and (width < 3 or a.patch == b.patch)
}

permits_prerelease : Bound, Version -> Bool
permits_prerelease = |bound, version| {
    !List.is_empty(bound.version.prerelease) and same_prefix(bound.version, version, 3)
}

is_at_least : Version, Bound -> Bool
is_at_least = |version, lower| match Semver.compare_parsed(version, lower.version) {
    Same | Newer => Bool.True
    Older => Bool.False
}

is_at_most : Version, Bound -> Bool
is_at_most = |version, upper| {
    if upper.parts < 3 and same_prefix(version, upper.version, upper.parts) {
        Bool.True
    } else {
        match Semver.compare_parsed(version, upper.version) {
            Older | Same => Bool.True
            Newer => Bool.False
        }
    }
}

matches_comparator : Comparator, Version -> Bool
matches_comparator = |item, version| match Semver.compare_parsed(version, item.bound.version) {
    Older => item.comparison == Below or item.comparison == AtOrBelow
    Same => item.comparison == EqualTo or item.comparison == AtOrBelow or item.comparison == AtOrAbove
    Newer => item.comparison == Above or item.comparison == AtOrAbove
}

matches_bounds : Rule, Version -> Bool
matches_bounds = |rule, version| match rule {
    Exact(bound) => Semver.compare_parsed(version, bound.version) == Same
    Prefix(bound) => same_prefix(version, bound.version, bound.parts)
    AtLeast(bound, width) => same_prefix(version, bound.version, width) and is_at_least(version, bound)
    Between(lower, upper) => is_at_least(version, lower) and is_at_most(version, upper)
    Intersection(comparators) => !List.any(comparators, |item| !matches_comparator(item, version))
}

matches_rule : Rule, Version -> Bool
matches_rule = |rule, version| {
    allowed = if List.is_empty(version.prerelease) { Bool.True }
        else { match rule {
            Exact(_) => Bool.True
            Prefix(_) => Bool.False
            AtLeast(bound, _) => permits_prerelease(bound, version)
            Between(lower, upper) => permits_prerelease(lower, version) or permits_prerelease(upper, version)
            Intersection(comparators) => List.any(comparators, |item| permits_prerelease(item.bound, version))
        } }
    allowed and matches_bounds(rule, version)
}

evaluate : Rule, Str -> Try(Bool, Failure)
evaluate = |rule, text| match Semver.parse(text) {
    Err(_) => Err(InvalidVersion)
    Ok(version) => Ok(matches_rule(rule, version))
}

evaluate_any : List(Rule), Str -> Try(Bool, Failure)
evaluate_any = |rules, text| match Semver.parse(text) {
    Err(_) => Err(InvalidVersion)
    Ok(version) => Ok(List.any(rules, |rule| matches_rule(rule, version)))
}

select_any : Str, List(Str), Bool -> Try(Selection, Failure)
select_any = |range, candidates, prefer_older| match parse_alternatives(range) {
    Err(_) => Err(InvalidRange)
    Ok(rules) => select_matching(rules, candidates, prefer_older)
}

select_bounded : Str, List(Str), U64, Bool -> Try(Selection, CandidateBudgetFailure)
select_bounded = |range, candidates, maximum, prefer_older| match parse_alternatives(range) {
    Err(_) => Err(InvalidRange)
    Ok(rules) => if List.len(candidates) > maximum {
        Err(CandidateBudgetExceeded)
    } else {
        match select_matching(rules, candidates, prefer_older) {
            Ok(found) => Ok(found)
            Err(InvalidRange) => Err(InvalidRange)
            Err(InvalidVersion) => Err(InvalidVersion)
        }
    }
}

select_matching : List(Rule), List(Str), Bool -> Try(Selection, Failure)
select_matching = |rules, candidates, prefer_older| {
    preferred = if prefer_older { Older } else { Newer }
    result : Try(Best, Failure)
    result = List.fold(candidates, Ok(Unchosen), |acc, candidate| match acc {
        Err(problem) => Err(problem)
        Ok(best) => match Semver.parse(candidate) {
            Err(_) => Err(InvalidVersion)
            Ok(version) => {
                if !List.any(rules, |rule| matches_rule(rule, version)) {
                    Ok(best)
                } else {
                    match best {
                        Unchosen => Ok(Chosen({ text: candidate, version }))
                        Chosen(previous) =>
                            if Semver.compare_parsed(version, previous.version) == preferred {
                                Ok(Chosen({ text: candidate, version }))
                            } else {
                                Ok(best)
                            }
                    }
                }
            }
        }
    })
    match result {
        Err(problem) => Err(problem)
        Ok(Unchosen) => Ok(NoMatch)
        Ok(Chosen(best)) => Ok(Found(best.text))
    }
}

expect VersionRange.is_valid_range("^1.2.0 || ~2.0.0") == Bool.True
expect VersionRange.is_valid_range("not-a-range") == Bool.False
expect VersionRange.lowest("^1.2.0", ["1.9.0", "1.2.1", "2.0.0"]) == Ok(Found("1.2.1"))
expect VersionRange.count_matching("^1.0.0", ["0.9.0", "1.0.0", "1.5.2", "2.0.0"]) == Ok(2)
expect VersionRange.has_match("^2.0.0", ["1.0.0", "1.9.9"]) == Ok(Bool.False)
expect VersionRange.has_match("^2.0.0", ["1.0.0", "2.1.0"]) == Ok(Bool.True)

expect VersionRange.all_match("^1.0.0", ["1.0.0", "1.4.2"]) == Ok(Bool.True)
expect VersionRange.all_match("^1.0.0", ["1.0.0", "2.0.0"]) == Ok(Bool.False)
expect VersionRange.all_match("^1.0.0", []) == Ok(Bool.True)
expect VersionRange.all_match("not-a-range", []) == Err(InvalidRange)
expect VersionRange.excluding_any("^1.0.0", ["0.9.0", "1.2.0", "2.0.0"]) == Ok(["0.9.0", "2.0.0"])
expect VersionRange.alternative_count("^1.0.0 || ~2.1.0 || >=3.0.0") == Ok(3)
expect VersionRange.alternative_count("bad || ^1.0.0") == Err(InvalidRange)

expect VersionRange.matching_bounded("^1.0.0", ["0.9.0", "1.2.0", "2.0.0"], 5) == Ok(["1.2.0"])
expect VersionRange.matching_bounded("^1.0.0", ["0.9.0", "1.2.0", "2.0.0"], 2) == Err(CandidateBudgetExceeded)
expect VersionRange.excluding_bounded("^1.0.0", ["0.9.0", "1.2.0", "2.0.0"], 5) == Ok(["0.9.0", "2.0.0"])
expect VersionRange.count_matching_bounded("^1.0.0", ["0.9.0", "1.0.0", "1.5.0", "2.0.0"], 5) == Ok(2)
expect match VersionRange.ranges_agree_bounded("^1.0.0", ">=1.0.0 <2.0.0", ["0.9.0", "1.0.0", "1.9.9", "2.0.0"], 10) {
    Ok(answer) => answer == Bool.True
    Err(_) => Bool.False
}
expect match VersionRange.ranges_agree_bounded("^1.0.0", "^1.2.0", ["1.0.0", "1.2.0"], 10) {
    Ok(answer) => answer == Bool.False
    Err(_) => Bool.False
}
expect match VersionRange.is_narrowing_bounded("^1.0.0", "^1.2.0", ["0.9.0", "1.0.0", "1.2.0", "2.0.0"], 10) {
    Ok(answer) => answer == Bool.True
    Err(_) => Bool.False
}
expect match VersionRange.is_widening_bounded("^1.2.0", "^1.0.0", ["0.9.0", "1.0.0", "1.2.0", "2.0.0"], 10) {
    Ok(answer) => answer == Bool.True
    Err(_) => Bool.False
}
expect match VersionRange.is_narrowing_bounded("^1.2.0", "^1.0.0", ["1.0.0", "1.2.0"], 10) {
    Ok(answer) => answer == Bool.False
    Err(_) => Bool.False
}
expect VersionRange.has_match_bounded("^1.0.0", ["0.9.0", "1.4.0"], 5) == Ok(Bool.True)
expect VersionRange.has_match_bounded("^2.0.0", ["0.9.0", "1.4.0"], 5) == Ok(Bool.False)
expect VersionRange.has_match_bounded("^1.0.0", ["1.0.0", "1.1.0"], 1) == Err(CandidateBudgetExceeded)
expect VersionRange.all_match_bounded("^1.0.0", ["1.0.0", "1.9.0"], 5) == Ok(Bool.True)
expect VersionRange.all_match_bounded("^1.0.0", ["1.0.0", "2.0.0"], 5) == Ok(Bool.False)
expect VersionRange.count_excluding_bounded("^1.0.0", ["0.9.0", "1.2.0", "2.0.0"], 5) == Ok(2)
expect match VersionRange.explain_counts_bounded("^1.0.0", ["0.9.0", "1.2.0", "1.3.0-alpha.1", "2.0.0"], 10) {
    Ok(counts) => counts.matched == 1 and counts.outside_range == 2 and counts.prerelease_excluded == 1
    Err(_) => Bool.False
}
expect match VersionRange.explain_counts_bounded("^1.0.0", ["1.0.0", "1.1.0"], 1) {
    Err(CandidateBudgetExceeded) => Bool.True
    _ => Bool.False
}
