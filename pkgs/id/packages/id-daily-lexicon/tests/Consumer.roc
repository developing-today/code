import lex.Daily

Consumer := {}.{}

codes : List(Daily.Mark) -> List(U64)
codes = |marks| List.map(marks, |mark| match mark {
    Daily.Mark.Exact => 2
    Daily.Mark.Present => 1
    Daily.Mark.Absent => 0
})

expect match Daily.grade("apple", "allee") {
    Ok(result) => codes(result) == [2, 1, 0, 0, 2]
    Err(_) => Bool.False
}

expect match Daily.grade("eerie", "eeeee") {
    Ok(result) => codes(result) == [2, 2, 0, 0, 2]
    Err(_) => Bool.False
}

expect match (Daily.grade("stone", "notes"), Daily.grade("stone", "stone"), Daily.grade("stone", "alpha")) {
    (Ok(present), Ok(exact), Ok(absent)) =>
        codes(present) == [1, 1, 1, 1, 1] and codes(exact) == [2, 2, 2, 2, 2] and codes(absent) == [0, 0, 0, 0, 0]
    _ => Bool.False
}

expect match (Daily.grade("Apple", "apple"), Daily.grade("apple", "APPle"),
    Daily.grade("apple", "applé"), Daily.grade("apple", " app")) {
    (Err(Daily.Failure.BadAnswer), Err(Daily.Failure.BadGuess), Err(Daily.Failure.BadGuess), Err(Daily.Failure.BadGuess)) => Bool.True
    _ => Bool.False
}

expect Daily.solution(0) == "amber" and Daily.solution(1) == "apart" and
    Daily.solution(32) == "amber" and Daily.solution(18446744073709551615) == "woven"

expect {
    start = Daily.start(0)
    match (Daily.guess(start, "12345"), Daily.guess(start, "crane")) {
        (Err(Daily.Failure.BadGuess), Ok(step)) => step.remaining == 5 and step.state.attempts == ["crane"] and
            List.len(start.attempts) == 0
        _ => Bool.False
    }
}

expect match Daily.guess(Daily.start(0), "amber") {
    Ok(winning) => match (winning.state.status, Daily.guess(winning.state, "amber")) {
        (Daily.Status.Won, Err(Daily.Failure.Finished)) => winning.remaining == 5 and codes(winning.marks) == [2, 2, 2, 2, 2]
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Daily.replay(0, List.repeat("crane", 6)) {
    Ok(lost) => match (lost.status, Daily.guess(lost, "amber")) {
        (Daily.Status.Lost, Err(Daily.Failure.Finished)) => List.len(lost.attempts) == 6
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Daily.replay(0, ["crane", "plume", "amber"]) {
    Ok(done) => match done.status {
        Daily.Status.Won => done.day == 0 and done.attempts == ["crane", "plume", "amber"]
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (Daily.replay(0, ["amber", "maple"]), Daily.replay(0, ["a bcd"]),
    Daily.replay(0, List.repeat("crane", 7))) {
    (Err(Daily.Failure.Finished), Err(Daily.Failure.BadGuess), Err(Daily.Failure.Finished)) => Bool.True
    _ => Bool.False
}
