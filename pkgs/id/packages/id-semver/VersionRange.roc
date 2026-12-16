import Semver

Version : { major : Str, minor : Str, patch : Str, prerelease : List(Str) }
Bound : { version : Version, text : Str, parts : U64 }
Rule : [Exact(Bound), Prefix(Bound), AtLeast(Bound, U64), Between(Bound, Bound)]
Failure : [InvalidRange, InvalidVersion]
Selection : [Found(Str), NoMatch]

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
        Ok(rule) => List.fold(candidates, Ok(NoMatch), |acc, candidate| keep_best(rule, acc, candidate))
    }
}

wildcard : Str -> Bool
wildcard = |text| text == "*" or text == "x" or text == "X"

make_bound : Str -> Try(Bound, [InvalidRange])
make_bound = |text| match Semver.parse(text) {
    Ok(version) => Ok({ version, text, parts: 3 })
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
                    Ok({ version, text: normalized, parts })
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

parse_range : Str -> Try(Rule, [InvalidRange])
parse_range = |text| {
    if List.len(Str.to_utf8(text)) > 1027 {
        Err(InvalidRange)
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

same_prefix : Version, Version, U64 -> Bool
same_prefix = |a, b, width| {
    (width < 1 or a.major == b.major) and (width < 2 or a.minor == b.minor) and (width < 3 or a.patch == b.patch)
}

permits_prerelease : Bound, Version -> Bool
permits_prerelease = |bound, version| {
    !List.is_empty(bound.version.prerelease) and same_prefix(bound.version, version, 3)
}

is_at_least : Str, Bound -> Bool
is_at_least = |text, lower| match Semver.compare(text, lower.text) {
    Ok(Same) => Bool.True
    Ok(Newer) => Bool.True
    _ => Bool.False
}

is_at_most : Str, Version, Bound -> Bool
is_at_most = |text, version, upper| {
    if upper.parts < 3 and same_prefix(version, upper.version, upper.parts) {
        Bool.True
    } else {
        match Semver.compare(text, upper.text) {
            Ok(Older) => Bool.True
            Ok(Same) => Bool.True
            _ => Bool.False
        }
    }
}

evaluate : Rule, Str -> Try(Bool, Failure)
evaluate = |rule, text| match Semver.parse(text) {
    Err(_) => Err(InvalidVersion)
    Ok(version) => {
        stable = List.is_empty(version.prerelease)
        accepted = match rule {
            Exact(bound) => Semver.compare(text, bound.text) == Ok(Same)
            Prefix(bound) => stable and same_prefix(version, bound.version, bound.parts)
            AtLeast(bound, width) =>
                (stable or permits_prerelease(bound, version)) and same_prefix(version, bound.version, width) and is_at_least(text, bound)
            Between(lower, upper) =>
                (stable or permits_prerelease(lower, version) or permits_prerelease(upper, version))
                    and is_at_least(text, lower) and is_at_most(text, version, upper)
        }
        Ok(accepted)
    }
}

keep_best : Rule, Try(Selection, Failure), Str -> Try(Selection, Failure)
keep_best = |rule, acc, candidate| match acc {
    Err(problem) => Err(problem)
    Ok(best) => match evaluate(rule, candidate) {
        Err(problem) => Err(problem)
        Ok(matches) => if !matches { acc } else {
            match best {
                NoMatch => Ok(Found(candidate))
                Found(previous) => if Semver.compare(candidate, previous) == Ok(Newer) { Ok(Found(candidate)) } else { acc }
            }
        }
    }
}
