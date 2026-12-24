## Pure classic five-dice scoring. No dice source, joker or repeat bonus.
Scorecard := {}.{
    Category := [
        Ones, Twos, Threes, Fours, Fives, Sixes,
        ThreeKind, FourKind, FullHouse, SmallStraight, LargeStraight, FiveAlike, Chance,
    ].{}
    Slot := { category : Category, points : U64 }.{}
    State := { used : List(Slot) }.{}
    Totals := { upper : U64, lower : U64, bonus : U64, total : U64, complete : Bool }.{}
    ScorePreview := { slot : Slot, resulting : Totals, bonus_added : U64 }.{}
    Failure := [InvalidHand, CategoryUsed].{}

    empty : State
    empty = { used: [] }

    score : Category, List(U64) -> Try(U64, Failure)
    score = |category, hand| {
        if !valid_hand(hand) {
            Err(Failure.InvalidHand)
        } else {
            Ok(points_for(category, hand))
        }
    }

    ## Preview open categories in card order without filling any slot.
    ## A score of zero is a legal choice and remains visible.
    available : State, List(U64) -> Try(List(Slot), Failure)
    available = |state, hand| {
        if !valid_hand(hand) {
            Err(Failure.InvalidHand)
        } else {
            used = List.map(state.used, |slot| category_number(slot.category))
            open = List.keep_if(all_categories, |category|
                !List.any(used, |number| number == category_number(category)))
            Ok(List.map(open, |category| { category, points: points_for(category, hand) }))
        }
    }

    ## Show the total and any newly earned upper bonus for each legal
    ## choice without scoring the hand or changing the input card.
    preview_totals : State, List(U64) -> Try(List(ScorePreview), Failure)
    preview_totals = |state, hand| match available(state, hand) {
        Err(reason) => Err(reason)
        Ok(choices) => {
            previous = totals(state)
            Ok(List.map(choices, |slot| {
                resulting = totals({ used: List.append(state.used, slot) })
                { slot, resulting, bonus_added: resulting.bonus - previous.bonus }
            }))
        }
    }

    ## Choose the greatest immediate score, keeping card order on ties.
    ## Does not account for future turns or upper-section bonus pacing.
    best_immediate : State, List(U64) -> Try([NoOpenSlot, Best(Slot)], Failure)
    best_immediate = |state, hand| match available(state, hand) {
        Err(reason) => Err(reason)
        Ok(choices) => Ok(List.fold(choices, NoOpenSlot, |best, choice| match best {
            NoOpenSlot => Best(choice)
            Best(prior) => if choice.points > prior.points { Best(choice) } else { best }
        }))
    }

    ## A zero still fills its category. Use states from empty/record.
    record : State, Category, List(U64) -> Try(State, Failure)
    record = |state, category, hand| {
        if List.any(state.used, |slot| category_number(slot.category) == category_number(category)) {
            Err(Failure.CategoryUsed)
        } else {
            match score(category, hand) {
                Err(problem) => Err(problem)
                Ok(points) => Ok({ used: List.append(state.used, { category, points }) })
            }
        }
    }

    totals : State -> Totals
    totals = |state| {
        sums = List.fold(state.used, { upper: 0, lower: 0 }, |acc, slot|
            if category_number(slot.category) <= 6 {
                { ..acc, upper: acc.upper + slot.points }
            } else {
                { ..acc, lower: acc.lower + slot.points }
            })
        bonus = if sums.upper >= 63 { 35 } else { 0 }
        {
            upper: sums.upper, lower: sums.lower, bonus,
            total: sums.upper + sums.lower + bonus, complete: List.len(state.used) == 13,
        }
    }
}

valid_hand : List(U64) -> Bool
valid_hand = |hand| List.len(hand) == 5 and List.all(hand, |face| face >= 1 and face <= 6)

faces : List(U64)
faces = [1, 2, 3, 4, 5, 6]

category_number : Scorecard.Category -> U64
category_number = |category| match category {
    Scorecard.Category.Ones => 1
    Scorecard.Category.Twos => 2
    Scorecard.Category.Threes => 3
    Scorecard.Category.Fours => 4
    Scorecard.Category.Fives => 5
    Scorecard.Category.Sixes => 6
    Scorecard.Category.ThreeKind => 7
    Scorecard.Category.FourKind => 8
    Scorecard.Category.FullHouse => 9
    Scorecard.Category.SmallStraight => 10
    Scorecard.Category.LargeStraight => 11
    Scorecard.Category.FiveAlike => 12
    Scorecard.Category.Chance => 13
}

count_face : List(U64), U64 -> U64
count_face = |hand, face| List.len(List.keep_if(hand, |rolled| rolled == face))

run_present : List(U64), List(U64) -> Bool
run_present = |hand, run| List.all(run, |needed| List.any(hand, |rolled| rolled == needed))

points_for : Scorecard.Category, List(U64) -> U64
points_for = |category, hand| {
    face = category_number(category)
    if face <= 6 {
        face * count_face(hand, face)
    } else {
        sum = List.fold(hand, 0, |total, rolled| total + rolled)
        counts = List.map(faces, |pip| count_face(hand, pip))
        match category {
            Scorecard.Category.ThreeKind =>
                if List.any(counts, |count| count >= 3) { sum } else { 0 }
            Scorecard.Category.FourKind =>
                if List.any(counts, |count| count >= 4) { sum } else { 0 }
            Scorecard.Category.FullHouse =>
                if List.any(counts, |count| count == 3) and List.any(counts, |count| count == 2) { 25 } else { 0 }
            Scorecard.Category.SmallStraight =>
                if run_present(hand, [1, 2, 3, 4]) or run_present(hand, [2, 3, 4, 5]) or run_present(hand, [3, 4, 5, 6]) { 30 } else { 0 }
            Scorecard.Category.LargeStraight =>
                if run_present(hand, [1, 2, 3, 4, 5]) or run_present(hand, [2, 3, 4, 5, 6]) { 40 } else { 0 }
            Scorecard.Category.FiveAlike =>
                if List.any(counts, |count| count == 5) { 50 } else { 0 }
            Scorecard.Category.Chance => sum
            _ => 0
        }
    }
}

all_categories : List(Scorecard.Category)
all_categories = [
    Scorecard.Category.Ones, Scorecard.Category.Twos, Scorecard.Category.Threes,
    Scorecard.Category.Fours, Scorecard.Category.Fives, Scorecard.Category.Sixes,
    Scorecard.Category.ThreeKind, Scorecard.Category.FourKind, Scorecard.Category.FullHouse,
    Scorecard.Category.SmallStraight, Scorecard.Category.LargeStraight, Scorecard.Category.FiveAlike, Scorecard.Category.Chance,
]

points_are : Try(U64, Scorecard.Failure), U64 -> Bool
points_are = |result, expected| match result {
    Ok(points) => points == expected
    Err(_) => Bool.False
}

expect List.map(List.take_first(all_categories, 6), |category|
    Scorecard.score(category, [1, 1, 2, 4, 6]) ?? 999) == [2, 2, 0, 4, 0, 6]

expect points_are(Scorecard.score(Scorecard.Category.ThreeKind, [3, 3, 3, 2, 6]), 17)
expect points_are(Scorecard.score(Scorecard.Category.ThreeKind, [3, 3, 4, 4, 6]), 0)
expect points_are(Scorecard.score(Scorecard.Category.FourKind, [4, 4, 4, 4, 5]), 21)
expect points_are(Scorecard.score(Scorecard.Category.FourKind, [4, 4, 4, 3, 3]), 0)
expect points_are(Scorecard.score(Scorecard.Category.FullHouse, [3, 5, 3, 5, 3]), 25)
expect points_are(Scorecard.score(Scorecard.Category.FullHouse, [3, 3, 3, 3, 3]), 0)
expect points_are(Scorecard.score(Scorecard.Category.FullHouse, [3, 3, 3, 3, 5]), 0)
expect points_are(Scorecard.score(Scorecard.Category.SmallStraight, [5, 2, 4, 3, 3]), 30)
expect points_are(Scorecard.score(Scorecard.Category.SmallStraight, [1, 3, 4, 5, 5]), 0)
expect points_are(Scorecard.score(Scorecard.Category.LargeStraight, [1, 3, 5, 2, 4]), 40)
expect points_are(Scorecard.score(Scorecard.Category.LargeStraight, [6, 3, 5, 2, 4]), 40)
expect points_are(Scorecard.score(Scorecard.Category.LargeStraight, [2, 3, 3, 5, 6]), 0)
expect points_are(Scorecard.score(Scorecard.Category.FiveAlike, [6, 6, 6, 6, 6]), 50)
expect points_are(Scorecard.score(Scorecard.Category.FiveAlike, [6, 6, 6, 6, 5]), 0)
expect points_are(Scorecard.score(Scorecard.Category.Chance, [1, 2, 3, 5, 6]), 17)

expect match Scorecard.score(Scorecard.Category.Chance, [1, 2, 3, 4]) {
    Err(Scorecard.Failure.InvalidHand) => Bool.True
    _ => Bool.False
}
expect match Scorecard.score(Scorecard.Category.Chance, [1, 2, 3, 4, 5, 6]) {
    Err(Scorecard.Failure.InvalidHand) => Bool.True
    _ => Bool.False
}
expect match Scorecard.score(Scorecard.Category.Chance, [1, 2, 3, 4, 0]) {
    Err(Scorecard.Failure.InvalidHand) => Bool.True
    _ => Bool.False
}
expect match Scorecard.score(Scorecard.Category.Chance, [1, 2, 3, 4, 7]) {
    Err(Scorecard.Failure.InvalidHand) => Bool.True
    _ => Bool.False
}

expect match Scorecard.record(Scorecard.empty, Scorecard.Category.FiveAlike, [1, 2, 3, 4, 5]) {
    Err(_) => Bool.False
    Ok(state) => match Scorecard.record(state, Scorecard.Category.FiveAlike, [6, 6, 6, 6, 6]) {
        Err(Scorecard.Failure.CategoryUsed) =>
            List.map(state.used, |slot| slot.points) == [0] and !Scorecard.totals(state).complete
        _ => Bool.False
    }
}

upper_card : U64 -> Try(Scorecard.State, Scorecard.Failure)
upper_card = |ones_count| List.fold(List.take_first(all_categories, 6), Ok(Scorecard.empty), |acc, category|
    match acc {
        Err(problem) => Err(problem)
        Ok(state) => {
            face = category_number(category)
            hand =
                if face == 1 and ones_count == 2 { [1, 1, 2, 2, 2] }
                else {
                    filler = if face == 1 { 2 } else { 1 }
                    [face, face, face, filler, filler]
                }
            Scorecard.record(state, category, hand)
        }
    })

expect match upper_card(2) {
    Err(_) => Bool.False
    Ok(state) => {
        tally = Scorecard.totals(state)
        tally.upper == 62 and tally.bonus == 0 and tally.total == 62 and !tally.complete
    }
}

expect match upper_card(3) {
    Err(_) => Bool.False
    Ok(state) => {
        tally = Scorecard.totals(state)
        tally.upper == 63 and tally.bonus == 35 and tally.total == 98 and !tally.complete
    }
}

record_fixture : List(Scorecard.Category) -> Try(Scorecard.State, Scorecard.Failure)
record_fixture = |categories| List.fold(categories, Ok(Scorecard.empty), |acc, category|
    match acc {
        Err(problem) => Err(problem)
        Ok(state) => Scorecard.record(state, category, [1, 1, 1, 2, 2])
    })

expect match record_fixture(List.take_first(all_categories, 12)) {
    Err(_) => Bool.False
    Ok(state) => !Scorecard.totals(state).complete and List.len(state.used) == 12
}

expect match record_fixture(all_categories) {
    Err(_) => Bool.False
    Ok(state) => {
        tally = Scorecard.totals(state)
        tally.complete and List.len(state.used) == 13 and
        tally.upper == 7 and tally.lower == 39 and tally.bonus == 0 and tally.total == 46
    }
}
