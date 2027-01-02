import primitives.Primitives
import transclude.Transclude
import lib.RocNum
import lib.Line
import lib.RocJson
import lib.Ui
import lib.RocText

## Local-first flashcards with portable deck content and private progress.
## The scheduler is an explicit-day Leitner box model with fixed intervals.

AnswerMode : [ReferenceOnly, RetainedCopy]
SourceRelation : { source_id : Str, revision_id : Str, provenance_id : Str, sha256 : Str, selector_exact_sha256 : Str, selector_prefix_sha256 : Str, selector_suffix_sha256 : Str }
Card : { id : Str, front : Str, back : Str, answer_mode : AnswerMode, source_relation : [None, Some(SourceRelation)] }
Review : { card_id : Str, box : U64, due_day : U64, interval : U64 }
Progress : { day : U64, reviews : List(Review) }

Model : {
    cards : List(Card),
    reviews : List(Review),
    day : U64,
    selected : U64,
    revealed : Bool,
    next_id : U64,
    front_input : Str,
    back_input : Str,
    import_input : Str,
    progress_input : Str,
    steps : U64,
    last_msg : Str,
    quiz_active : Bool,
    quiz_over : Bool,
    quiz_won : Bool,
    quiz_round : U64,
    quiz_rounds_total : U64,
    quiz_needed : U64,
    quiz_score : U64,
    quiz_lives : U64,
    quiz_streak : U64,
    quiz_correct : U64,
    quiz_answered : Bool,
    quiz_hint_used : Bool,
    quiz_front : Str,
    quiz_back : Str,
    quiz_deck_cursor : U64,
    quiz_use_deck : Bool,
    quiz_best : U64,
    quiz_quarters : U64,
}

max_cards : U64
max_cards = 100.U64
max_text_bytes : U64
max_text_bytes = 2048.U64
max_day : U64
max_day = 365000.U64
max_box : U64
max_box = 5.U64
quiz_max_rounds : U64
quiz_max_rounds = 5.U64
quiz_start_score : U64
quiz_start_score = 100.U64
quiz_start_lives : U64
quiz_start_lives = 3.U64
buttons_row : Str
buttons_row = "Buttons: challenge, answer, hint, reveal, next, restart, status, help, quit"

App := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot: kept_snapshot, restore: kept_restore }

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = { init, update: |m, line| update(m, 1, line), view: stdio_view }
}

init : U64 -> Model
init = |_seed| {
    cards: [],
    reviews: [],
    day: 0,
    selected: 0,
    revealed: Bool.False,
    next_id: 1,
    front_input: "",
    back_input: "",
    import_input: "",
    progress_input: "",
    steps: 0,
    last_msg: "READY study day=0 cards=0",
    quiz_active: Bool.False,
    quiz_over: Bool.False,
    quiz_won: Bool.False,
    quiz_round: 0,
    quiz_rounds_total: 0,
    quiz_needed: 0,
    quiz_score: 0,
    quiz_lives: 0,
    quiz_streak: 0,
    quiz_correct: 0,
    quiz_answered: Bool.False,
    quiz_hint_used: Bool.False,
    quiz_front: "",
    quiz_back: "",
    quiz_deck_cursor: 0,
    quiz_use_deck: Bool.False,
    quiz_best: 0,
    quiz_quarters: 0,
}

wants : Model -> Str
wants = |_model| "{}"

update : Model, U64, Str -> Model
update = |model, pid, raw| {
    base = { ..model, steps: model.steps + 1 }
    if pid == 0 {
        base
    } else {
        match RocJson.decode(raw) {
            Ok(doc) => apply_json_event(base, doc)
            Err(_) => update_line(base, raw)
        }
    }
}

apply_json_event : Model, RocJson -> Model
apply_json_event = |model, doc| {
    action = RocJson.get_string_or(doc, "action_id", "")
    kind = RocJson.get_string_or(doc, "kind", "")
    values = json_value_or(doc, "values")
    if action == "add_card" or kind == "add_card" {
        front = RocJson.get_string_or(values, "front", "")
        back = RocJson.get_string_or(values, "back", "")
        add_card({ ..model, front_input: front, back_input: back }, front, back)
    } else if action == "import_deck" or kind == "import_deck" {
        raw = RocJson.get_string_or(values, "deck", "")
        import_deck(model, raw)
    } else if action == "restore_progress" or kind == "restore_progress" {
        raw = RocJson.get_string_or(values, "progress", "")
        restore_progress(model, raw)
    } else if action == "answer" or kind == "answer" {
        guess = RocJson.get_string_or(values, "guess", "")
        update_line(model, "answer ${guess}")
    } else if action == "next" or action == "show" or action == "remember" or action == "miss" or action == "deck" or action == "progress"
        or action == "challenge" or action == "quiz" or action == "start" or action == "play" or action == "hint"
        or action == "reveal" or action == "restart" or action == "reset" or action == "undo" or action == "status" or action == "help" {
        update_line(model, action)
    } else {
        model
    }
}

update_line : Model, Str -> Model
update_line = |model, raw| {
    parsed = Line.parse_line(raw)
    cmd = parsed.command
    rest = tail_after_first_space(parsed.raw)
    base = model
    if cmd == "challenge" or cmd == "quiz" or cmd == "start" or cmd == "play" {
        if model.quiz_active and !model.quiz_over {
            { ..base, last_msg: "ERR challenge_already_active answer, hint, reveal, or restart (restart wipes score)" }
        } else {
            start_quiz(base)
        }
    } else if cmd == "restart" or cmd == "reset" {
        ## A fresh quarter always wipes score, streak, correct count and lives;
        ## there is no way to keep points and replay an easy round.
        start_quiz(base)
    } else if cmd == "undo" {
        { ..base, last_msg: "ERR undo_unavailable_no_farming score=${U64.to_str(model.quiz_score)} lives=${U64.to_str(model.quiz_lives)}" }
    } else if cmd == "study" {
        { ..base, quiz_active: Bool.False, quiz_over: Bool.False, quiz_won: Bool.False, quiz_round: 0, quiz_rounds_total: 0, quiz_needed: 0,
            quiz_score: 0, quiz_lives: 0, quiz_streak: 0, quiz_correct: 0, quiz_answered: Bool.False, quiz_hint_used: Bool.False,
            quiz_front: "", quiz_back: "", quiz_deck_cursor: 0, quiz_use_deck: Bool.False, revealed: Bool.False,
            last_msg: "STUDY_MODE challenge_forfeited_or_closed best=${U64.to_str(model.quiz_best)}" }
    } else if cmd == "answer" or cmd == "guess" {
        answer_quiz(base, rest)
    } else if cmd == "hint" {
        hint_quiz(base)
    } else if model.quiz_active and !model.quiz_over
        and (cmd == "add" or cmd == "day" or cmd == "deck" or cmd == "import" or cmd == "progress" or cmd == "restore" or cmd == "remember" or cmd == "miss") {
        { ..base, last_msg: "ERR quiz_locked DANGER deck/progress/grading are locked during a challenge; answer, hint, reveal, next, restart, or study" }
    } else if cmd == "add" {
        pair = split_front_back(rest)
        if pair.ok {
            add_card(base, pair.front, pair.back)
        } else {
            { ..base, last_msg: "ERR usage: add <front> | <back>" }
        }
    } else if cmd == "show" or cmd == "reveal" {
        if model.quiz_active and !model.quiz_over {
            reveal_quiz(base)
        } else {
            match selected_card(model) {
                None => { ..base, last_msg: "ERR no_cards" }
                Some(card) => if has_answer(card) {
                    next = !model.revealed
                    { ..base, revealed: next, last_msg: if next { "ANSWER_REVEALED" } else { "ANSWER_HIDDEN" } }
                } else {
                    unavailable(base)
                }
            }
        }
    } else if cmd == "remember" {
        grade(base, Bool.True)
    } else if cmd == "miss" {
        grade(base, Bool.False)
    } else if cmd == "day" {
        requested = parse_u64_or(rest, model.day)
        clamped = if requested > max_day { max_day } else { requested }
        next_day = if clamped < model.day { model.day } else { clamped }
        { ..base, day: next_day, last_msg: "DAY ${U64.to_str(next_day)}" }
    } else if cmd == "next" {
        due = due_count(model.cards, model.reviews, model.day)
        if model.quiz_active and model.quiz_over {
            { ..base, last_msg: "ERR game_over restart for a new quarter or study to return to flashcards" }
        } else if model.quiz_active and !model.quiz_answered {
            { ..base, last_msg: "ERR answer_first DANGER next cannot skip a round; answer, hint, or reveal (reveal loses a life)" }
        } else if model.quiz_active {
            advance_quiz(base)
        } else if List.len(model.cards) == 0 {
            { ..base, last_msg: "NO_CARDS" }
        } else if due == 0 {
            { ..base, last_msg: "NO_DUE day=${U64.to_str(model.day)}" }
        } else {
            index = first_due_index(model.cards, model.reviews, model.day, 0, Bool.True)
            if index == List.len(model.cards) {
                first = first_due_index(model.cards, model.reviews, model.day, 0, Bool.False)
                unavailable({ ..base, selected: first })
            } else {
                { ..base, selected: index, revealed: Bool.False, last_msg: "NEXT due=${U64.to_str(due)}" }
            }
        }
    } else if cmd == "deck" {
        { ..base, last_msg: "DECK_JSON ${deck_export(model.cards)}" }
    } else if cmd == "import" {
        import_deck(base, rest)
    } else if cmd == "progress" {
        { ..base, last_msg: "PROGRESS_JSON ${progress_export(model.day, model.reviews)}" }
    } else if cmd == "restore" {
        restore_progress(base, rest)
    } else if cmd == "status" {
        { ..base, last_msg: status_line(model) }
    } else if cmd == "help" {
        { ..base, last_msg: "COMMANDS challenge | answer <text> | hint | reveal | next | restart | study | add <front> | <back> | show | remember | miss | day <n> | deck | import <json> | progress | restore <json> | status | help | quit GOAL clear the rounds with the needed correct answers DANGER wrong/reveal loses a life, hint costs points, restart wipes score ${buttons_row}" }
    } else if cmd == "quit" {
        { ..base, last_msg: "BYE" }
    } else if cmd == "" {
        model
    } else {
        { ..base, last_msg: "ERR unknown_command try help ${buttons_row}" }
    }
}

## Arcade Quarter challenge. A run uses distinct retained-answer deck cards
## when at least three exist; otherwise a built-in five-card bank makes the
## game completable from an empty deck. Quiz play never grades or mutates
## deck/progress: those commands are locked until the run ends or is forfeited.
start_quiz : Model -> Model
start_quiz = |model| {
    eligible = eligible_count(model.cards, 0, 0)
    use_deck = eligible >= 3
    rounds_total = if use_deck and eligible < quiz_max_rounds { eligible } else { quiz_max_rounds }
    needed = rounds_total - 1
    first_idx = first_eligible_from(model.cards, 0)
    question = if use_deck {
        match List.get(model.cards, first_idx) {
            Ok(card) => { front: card.front, back: card.back }
            Err(_) => builtin_question(1)
        }
    } else {
        builtin_question(1)
    }
    source = if use_deck { "deck" } else { "builtin" }
    { ..model, revealed: Bool.False, quiz_active: Bool.True, quiz_over: Bool.False, quiz_won: Bool.False,
        quiz_round: 1, quiz_rounds_total: rounds_total, quiz_needed: needed, quiz_score: quiz_start_score,
        quiz_lives: quiz_start_lives, quiz_streak: 0, quiz_correct: 0, quiz_answered: Bool.False,
        quiz_hint_used: Bool.False, quiz_front: question.front, quiz_back: question.back,
        quiz_deck_cursor: if use_deck { first_idx + 1 } else { 0 }, quiz_use_deck: use_deck,
        quiz_quarters: model.quiz_quarters + 1,
        last_msg: "INSERT_QUARTER challenge round=1/${U64.to_str(rounds_total)} goal_correct=${U64.to_str(needed)} lives=${U64.to_str(quiz_start_lives)} score=${U64.to_str(quiz_start_score)} source=${source} DANGER wrong/reveal loses a life hint_cost=${U64.to_str(hint_cost(1))} answer with: answer <text>" }
}

hint_cost : U64 -> U64
hint_cost = |round| if round <= 1 { 20 } else { 20 + (round - 1) * 10 }

round_award : Model -> U64
round_award = |model| 100 + (model.quiz_round - 1) * 50 + model.quiz_streak * 10

hint_quiz : Model -> Model
hint_quiz = |model| {
    cost = hint_cost(model.quiz_round)
    if !model.quiz_active or model.quiz_over {
        { ..model, last_msg: "ERR no_challenge start with challenge" }
    } else if model.quiz_answered {
        { ..model, last_msg: "ERR already_answered enter next or restart" }
    } else if model.quiz_hint_used {
        { ..model, last_msg: "ERR hint_already_used hint is paid once per round and cannot be farmed" }
    } else if model.quiz_score < cost {
        { ..model, last_msg: "ERR hint_cost_${U64.to_str(cost)}_score_too_low hint is never free" }
    } else {
        score = model.quiz_score - cost
        { ..model, quiz_score: score, quiz_hint_used: Bool.True,
            last_msg: "HINT cost=${U64.to_str(cost)} score=${U64.to_str(score)} ${hint_clue(model.quiz_back)}" }
    }
}

hint_clue : Str -> Str
hint_clue = |back| {
    bytes = Str.to_utf8(back)
    if List.len(bytes) <= 2 {
        "answer_length=${U64.to_str(List.len(bytes))}"
    } else {
        first = byte_at(bytes, 0)
        initial = if (first >= 32 and first <= 126) { RocText.text_of([first]) } else { "non-ascii" }
        "starts_with=${initial} answer_length=${U64.to_str(List.len(bytes))}"
    }
}

answer_quiz : Model, Str -> Model
answer_quiz = |model, raw_guess| {
    guess = trim_text(raw_guess)
    if !model.quiz_active or model.quiz_over {
        { ..model, last_msg: "ERR no_challenge start with challenge" }
    } else if model.quiz_answered {
        { ..model, last_msg: "ERR already_answered enter next or restart; answers cannot be farmed" }
    } else if guess == "" {
        { ..model, last_msg: "ERR usage: answer <text>" }
    } else if normalize_answer(guess) == normalize_answer(model.quiz_back) {
        award = round_award(model)
        resolved = { ..model, quiz_score: model.quiz_score + award, quiz_streak: model.quiz_streak + 1,
            quiz_correct: model.quiz_correct + 1, quiz_answered: Bool.True }
        resolve_quiz(resolved, "CORRECT +${U64.to_str(award)} score=${U64.to_str(resolved.quiz_score)} streak=${U64.to_str(resolved.quiz_streak)} correct=${U64.to_str(resolved.quiz_correct)}/${U64.to_str(model.quiz_needed)}")
    } else {
        lives = if model.quiz_lives == 0 { 0 } else { model.quiz_lives - 1 }
        resolved = { ..model, quiz_lives: lives, quiz_streak: 0, quiz_answered: Bool.True }
        resolve_quiz(resolved, "WRONG DANGER lives=${U64.to_str(lives)} answer=${model.quiz_back}")
    }
}

reveal_quiz : Model -> Model
reveal_quiz = |model| {
    if model.quiz_answered {
        { ..model, last_msg: "ERR already_answered enter next or restart" }
    } else {
        lives = if model.quiz_lives == 0 { 0 } else { model.quiz_lives - 1 }
        resolved = { ..model, quiz_lives: lives, quiz_streak: 0, quiz_answered: Bool.True }
        resolve_quiz(resolved, "REVEALED_COUNTS_AS_MISS DANGER lives=${U64.to_str(lives)} answer=${model.quiz_back}")
    }
}

resolve_quiz : Model, Str -> Model
resolve_quiz = |model, prefix| {
    if model.quiz_lives == 0 {
        { ..model, quiz_over: Bool.True, quiz_won: Bool.False, quiz_best: RocNum.max_u64(model.quiz_best, model.quiz_score),
            last_msg: "${prefix} GAME_OVER LOSE score=${U64.to_str(model.quiz_score)} correct=${U64.to_str(model.quiz_correct)}/${U64.to_str(model.quiz_needed)} restart for a new quarter or study" }
    } else if model.quiz_round >= model.quiz_rounds_total {
        won = model.quiz_correct >= model.quiz_needed
        outcome = if won { "WIN" } else { "LOSE" }
        { ..model, quiz_over: Bool.True, quiz_won: won, quiz_best: RocNum.max_u64(model.quiz_best, model.quiz_score),
            last_msg: "${prefix} GAME_OVER ${outcome} score=${U64.to_str(model.quiz_score)} correct=${U64.to_str(model.quiz_correct)}/${U64.to_str(model.quiz_needed)} best=${U64.to_str(RocNum.max_u64(model.quiz_best, model.quiz_score))} restart for a new quarter or study" }
    } else {
        { ..model, last_msg: "${prefix} enter next for round ${U64.to_str(model.quiz_round + 1)}" }
    }
}

advance_quiz : Model -> Model
advance_quiz = |model| {
    round = model.quiz_round + 1
    next_idx = first_eligible_from(model.cards, model.quiz_deck_cursor)
    question = if model.quiz_use_deck {
        match List.get(model.cards, next_idx) {
            Ok(card) => { front: card.front, back: card.back }
            Err(_) => { front: "", back: "" }
        }
    } else {
        builtin_question(round)
    }
    if question.front == "" or question.back == "" {
        { ..model, quiz_over: Bool.True, quiz_won: Bool.False, last_msg: "GAME_OVER LOSE no_more_questions restart for a new quarter or study" }
    } else {
        award = 100 + (round - 1) * 50 + model.quiz_streak * 10
        danger = if model.quiz_lives == 1 { " DANGER one life left" } else { "" }
        { ..model, quiz_round: round, quiz_answered: Bool.False, quiz_hint_used: Bool.False,
            quiz_front: question.front, quiz_back: question.back,
            quiz_deck_cursor: if model.quiz_use_deck { next_idx + 1 } else { model.quiz_deck_cursor },
            last_msg: "ROUND ${U64.to_str(round)}/${U64.to_str(model.quiz_rounds_total)} award=${U64.to_str(award)} hint_cost=${U64.to_str(hint_cost(round))} lives=${U64.to_str(model.quiz_lives)} score=${U64.to_str(model.quiz_score)}${danger}" }
    }
}

eligible_count : List(Card), U64, U64 -> U64
eligible_count = |cards, idx, acc| match List.get(cards, idx) {
    Err(_) => acc
    Ok(card) => eligible_count(cards, idx + 1, if has_answer(card) and card.back != "" { acc + 1 } else { acc })
}

first_eligible_from : List(Card), U64 -> U64
first_eligible_from = |cards, idx| match List.get(cards, idx) {
    Err(_) => List.len(cards)
    Ok(card) => if has_answer(card) and card.back != "" { idx } else { first_eligible_from(cards, idx + 1) }
}

builtin_question : U64 -> { front : Str, back : Str }
builtin_question = |round| {
    if round == 1 {
        { front: "Arcade 1: What is the capital of France?", back: "Paris" }
    } else if round == 2 {
        { front: "Arcade 2: What is the chemical symbol for gold?", back: "Au" }
    } else if round == 3 {
        { front: "Arcade 3: Which planet is called the Red Planet?", back: "Mars" }
    } else if round == 4 {
        { front: "Arcade 4: What is the square root of 144?", back: "12" }
    } else {
        { front: "Arcade 5: What is the surname of the author of Pride and Prejudice?", back: "Austen" }
    }
}

normalize_answer : Str -> Str
normalize_answer = |raw| RocText.text_of(List.map(Str.to_utf8(trim_text(raw)), |byte| if byte >= 65 and byte <= 90 { byte + 32 } else { byte }))

add_card : Model, Str, Str -> Model
add_card = |model, front, back| {
    if List.len(model.cards) >= max_cards {
        { ..model, last_msg: "ERR deck_limit" }
    } else if front == "" or back == "" or text_bytes(front) > max_text_bytes or text_bytes(back) > max_text_bytes {
        { ..model, last_msg: "ERR card_text" }
    } else {
        chosen = fresh_id(model.cards, model.next_id)
        card = { id: chosen.id, front: front, back: back, answer_mode: RetainedCopy, source_relation: None }
        review = { card_id: chosen.id, box: 0, due_day: model.day, interval: 0 }
        cards = List.append(model.cards, card)
        reviews = List.append(model.reviews, review)
        if deck_fits(cards) {
            { ..model, cards: cards, reviews: reviews, selected: List.len(cards) - 1, revealed: Bool.False, next_id: chosen.next, front_input: "", back_input: "", last_msg: "ADDED ${chosen.id} due=${U64.to_str(model.day)}" }
        } else {
            { ..model, last_msg: "ERR deck_size" }
        }
    }
}

## Bound the serialized content and every possible future grade before accepting
## a deck. The shared JSON codec permits 64 KiB per document. Reserve 16 KiB
## for the selected card, exchange status and other host record fields.
deck_fits : List(Card) -> Bool
deck_fits = |cards| {
    deck = deck_export(cards)
    worst_reviews = List.map(cards, |card| { card_id: card.id, box: max_box, due_day: max_day, interval: 14 })
    progress = progress_export(max_day, worst_reviews)
    if deck == "{}" or progress == "{}" { Bool.False } else {
        match RocJson.encode(RocJson.Array([RocJson.String(deck), RocJson.String(progress)])) {
            Ok(wire) => text_bytes(wire) <= 49152
            Err(_) => Bool.False
        }
    }
}

fresh_id : List(Card), U64 -> { id : Str, next : U64 }
fresh_id = |cards, candidate| {
    id = "card-${U64.to_str(candidate)}"
    if List.any(cards, |card| card.id == id) {
        fresh_id(cards, candidate + 1)
    } else {
        { id: id, next: candidate + 1 }
    }
}

## Only an explicitly retained answer is available to the offline guest.
## A citation records identity but cannot authorize a read.
has_answer : Card -> Bool
has_answer = |card| match card.answer_mode {
    ReferenceOnly => Bool.False
    RetainedCopy => Bool.True
}

unavailable : Model -> Model
unavailable = |model| { ..model, revealed: Bool.False, last_msg: "ERR source_unavailable" }

grade : Model, Bool -> Model
grade = |model, remembered| {
    match selected_card(model) {
        None => { ..model, last_msg: "ERR no_cards" }
        Some(card) => if !has_answer(card) {
            unavailable(model)
        } else if !model.revealed {
            { ..model, last_msg: "ERR reveal_first" }
        } else if review_for(model.reviews, card.id).due_day > model.day {
            { ..model, last_msg: "ERR card_not_due" }
        } else {
            old = review_for(model.reviews, card.id)
            new_box = if remembered {
                if old.box >= max_box { max_box } else { old.box + 1 }
            } else {
                0
            }
            interval = if remembered { interval_for_box(new_box) } else { 1 }
            due = add_day_bounded(model.day, interval)
            changed = { card_id: card.id, box: new_box, due_day: due, interval: interval }
            reviews = put_review(model.reviews, changed)
            msg = if remembered { "REMEMBERED box=${U64.to_str(new_box)} interval=${U64.to_str(interval)} due=${U64.to_str(due)}" } else { "MISSED box=0 interval=1 due=${U64.to_str(due)}" }
            { ..model, reviews: reviews, revealed: Bool.False, last_msg: msg }
        }
    }
}

interval_for_box : U64 -> U64
interval_for_box = |box| {
    if box <= 1 { 1 } else if box == 2 { 2 } else if box == 3 { 4 } else if box == 4 { 7 } else { 14 }
}

add_day_bounded : U64, U64 -> U64
add_day_bounded = |day, interval| if day >= max_day - interval { max_day } else { day + interval }

put_review : List(Review), Review -> List(Review)
put_review = |reviews, changed| {
    if List.any(reviews, |r| r.card_id == changed.card_id) {
        List.map(reviews, |r| if r.card_id == changed.card_id { changed } else { r })
    } else {
        List.append(reviews, changed)
    }
}

review_for : List(Review), Str -> Review
review_for = |reviews, card_id| find_review(reviews, card_id, 0)

find_review : List(Review), Str, U64 -> Review
find_review = |reviews, card_id, idx| {
    if idx >= List.len(reviews) {
        { card_id: card_id, box: 0, due_day: 0, interval: 0 }
    } else {
        item = List.get(reviews, idx) ?? { card_id: "", box: 0, due_day: 0, interval: 0 }
        if item.card_id == card_id { item } else { find_review(reviews, card_id, idx + 1) }
    }
}

selected_card : Model -> [None, Some(Card)]
selected_card = |model| {
    if model.selected >= List.len(model.cards) {
        None
    } else {
        match List.get(model.cards, model.selected) {
            Ok(card) => Some(card)
            Err(_) => None
        }
    }
}

## Return the deck length when there is no match. Next may skip a blocked
## reference without moving its due date or modifying the imported order.
first_due_index : List(Card), List(Review), U64, U64, Bool -> U64
first_due_index = |cards, reviews, day, idx, require_answer| match List.get(cards, idx) {
    Err(_) => List.len(cards)
    Ok(card) => if (!require_answer or has_answer(card)) and review_for(reviews, card.id).due_day <= day {
        idx
    } else {
        first_due_index(cards, reviews, day, idx + 1, require_answer)
    }
}

due_count : List(Card), List(Review), U64 -> U64
due_count = |cards, reviews, day| List.len(List.keep_if(cards, |card| review_for(reviews, card.id).due_day <= day))

import_deck : Model, Str -> Model
import_deck = |model, raw| match decode_deck(raw) {
    Err(reason) => { ..model, last_msg: "ERR import_${reason}" }
    Ok(cards) => {
        kept_reviews = List.keep_if(model.reviews, |r| List.any(cards, |card| card.id == r.card_id and List.any(model.cards, |previous| previous == card)))
        first = first_due_index(cards, kept_reviews, model.day, 0, Bool.False)
        selected = if first == List.len(cards) { 0 } else { first }
        { ..model, cards: cards, reviews: kept_reviews, selected: selected, revealed: Bool.False, import_input: "", last_msg: "IMPORTED cards=${U64.to_str(List.len(cards))}" }
    }
}

decode_deck = |raw| match RocJson.decode(raw) {
    Err(_) => Err("invalid_json")
    Ok(doc) => {
        version = json_u64_or(doc, "v", 0)
        if version != 1 and version != 2 {
            Err("version")
        } else if !json_has_exact_fields(doc, ["v", "cards"], []) {
            Err("deck_fields")
        } else {
            match RocJson.get(doc, "cards") {
                Err(_) => Err("cards_missing")
                Ok(value) => match RocJson.as_array(value) {
                    Err(_) => Err("cards_type")
                    Ok(items) => if List.len(items) > max_cards {
                        Err("deck_limit")
                    } else {
                        parse_cards(items, 0, [], version)
                    }
                }
            }
        }
    }
}

parse_cards : List(RocJson), U64, List(Card), U64 -> [Ok(List(Card)), Err(Str)]
parse_cards = |items, idx, acc, version| {
    if idx >= List.len(items) {
        if deck_fits(acc) { Ok(acc) } else { Err("deck_size") }
    } else {
        item = List.get(items, idx) ?? RocJson.Null
        match parse_card(item, version) {
            Err(reason) => Err(reason)
            Ok(card) => if List.any(acc, |previous| previous.id == card.id) {
                Err("duplicate_id")
            } else {
                parse_cards(items, idx + 1, List.append(acc, card), version)
            }
        }
    }
}

parse_card : RocJson, U64 -> [Ok(Card), Err(Str)]
parse_card = |item, version| {
    id = RocJson.get_string_or(item, "id", "")
    front = RocJson.get_string_or(item, "front", "")
    back = RocJson.get_string_or(item, "back", "")
    if version == 1 {
        if !json_has_exact_fields(item, ["id", "front", "back"], []) {
            Err("card_fields")
        } else if id == "" or front == "" or back == "" or text_bytes(id) > 128 or text_bytes(front) > max_text_bytes or text_bytes(back) > max_text_bytes {
            Err("card_fields")
        } else {
            Ok({ id: id, front: front, back: back, answer_mode: RetainedCopy, source_relation: None })
        }
    } else {
        has_mode = match RocJson.get(item, "answer_mode") { Ok(_) => Bool.True, Err(_) => Bool.False }
        has_relation = match RocJson.get(item, "source_relation") { Ok(_) => Bool.True, Err(_) => Bool.False }
        has_back = match RocJson.get(item, "back") { Ok(_) => Bool.True, Err(_) => Bool.False }
        mode = RocJson.get_string_or(item, "answer_mode", "reference-only")
        fields_ok = if mode == "reference-only" {
            has_relation and !has_back and json_has_exact_fields(item, ["id", "front", "source_relation"], ["answer_mode"])
        } else if mode == "retained-copy" {
            has_mode and has_back and json_has_exact_fields(item, ["id", "front", "answer_mode", "back"], ["source_relation"])
        } else {
            Bool.False
        }
        relation = if has_relation { parse_source_relation(json_value_or(item, "source_relation")) } else { Ok(None) }
        if !fields_ok or id == "" or front == "" or text_bytes(id) > 128 or text_bytes(front) > max_text_bytes {
            Err("card_fields")
        } else if mode == "retained-copy" and (back == "" or text_bytes(back) > max_text_bytes) {
            Err("card_fields")
        } else {
            match relation {
                Err(reason) => Err(reason)
                Ok(source_relation) => Ok({
                    id: id,
                    front: front,
                    back: if mode == "retained-copy" { back } else { "" },
                    answer_mode: if mode == "reference-only" { ReferenceOnly } else { RetainedCopy },
                    source_relation: source_relation,
                })
            }
        }
    }
}

parse_source_relation : RocJson -> [Ok([None, Some(SourceRelation)]), Err(Str)]
parse_source_relation = |value| {
    source = json_value_or(value, "source")
    selector = json_value_or(value, "selector")
    if !json_has_exact_fields(value, ["format", "citation_format", "source", "provenance_id", "sha256", "selector"], [])
        or RocJson.get_string_or(value, "format", "") != "id.study-source-relation.v1"
        or RocJson.get_string_or(value, "citation_format", "") != "id.atlas-quote.v1"
        or !json_has_exact_fields(source, ["source_id", "revision_id"], [])
        or !json_has_exact_fields(selector, ["type", "exact_sha256"], ["prefix_sha256", "suffix_sha256"])
        or RocJson.get_string_or(selector, "type", "") != "TextQuoteSelector"
    {
        Err("source_relation_fields")
    } else {
        source_id = RocJson.get_string_or(source, "source_id", "")
        revision_id = RocJson.get_string_or(source, "revision_id", "")
        provenance_id = RocJson.get_string_or(value, "provenance_id", "")
        sha256 = RocJson.get_string_or(value, "sha256", "")
        exact_hash = RocJson.get_string_or(selector, "exact_sha256", "")
        prefix_hash = RocJson.get_string_or(selector, "prefix_sha256", "")
        suffix_hash = RocJson.get_string_or(selector, "suffix_sha256", "")
        if !bounded_nonempty(source_id, 1024) or !bounded_nonempty(revision_id, 1024) or !bounded_nonempty(provenance_id, 1024)
            or !valid_sha256(sha256) or !valid_sha256(exact_hash)
            or (prefix_hash != "" and !valid_sha256(prefix_hash)) or (suffix_hash != "" and !valid_sha256(suffix_hash))
        {
            Err("source_relation_fields")
        } else {
            Ok(Some({ source_id: source_id, revision_id: revision_id, provenance_id: provenance_id, sha256: sha256,
                selector_exact_sha256: exact_hash, selector_prefix_sha256: prefix_hash, selector_suffix_sha256: suffix_hash }))
        }
    }
}

restore_progress : Model, Str -> Model
restore_progress = |model, raw| match decode_progress(raw) {
    Err(reason) => { ..model, last_msg: "ERR restore_${reason}" }
    Ok(progress) => if List.all(progress.reviews, |r| List.any(model.cards, |c| c.id == r.card_id)) {
        { ..model, day: progress.day, reviews: progress.reviews, selected: 0, revealed: Bool.False, progress_input: "", last_msg: "RESTORED day=${U64.to_str(progress.day)} reviews=${U64.to_str(List.len(progress.reviews))}" }
    } else {
        { ..model, last_msg: "ERR restore_unknown_card" }
    }
}

decode_progress = |raw| match RocJson.decode(raw) {
    Err(_) => Err("invalid_json")
    Ok(doc) => {
        day = json_u64_or(doc, "day", max_day + 1.U64)
        if json_u64_or(doc, "v", 0) != 1 {
            Err("version")
        } else if day > max_day {
            Err("day")
        } else {
            match RocJson.get(doc, "reviews") {
                Err(_) => Err("reviews_missing")
                Ok(value) => match RocJson.as_array(value) {
                    Err(_) => Err("reviews_type")
                    Ok(items) => if List.len(items) > max_cards {
                        Err("review_limit")
                    } else {
                        match parse_reviews(items, 0, []) {
                            Err(reason) => Err(reason)
                            Ok(reviews) => Ok({ day: day, reviews: reviews })
                        }
                    }
                }
            }
        }
    }
}

parse_reviews = |items, idx, acc| {
    if idx >= List.len(items) {
        Ok(acc)
    } else {
        item = List.get(items, idx) ?? RocJson.Null
        card_id = RocJson.get_string_or(item, "card_id", "")
        box = json_u64_or(item, "box", max_box + 1.U64)
        due = json_u64_or(item, "due_day", max_day + 1.U64)
        interval = json_u64_or(item, "interval", 15)
        if card_id == "" or text_bytes(card_id) > 128.U64 or box > max_box or due > max_day or interval > 14.U64 {
            Err("review_fields")
        } else if List.any(acc, |r| r.card_id == card_id) {
            Err("duplicate_review")
        } else {
            review = { card_id: card_id, box: box, due_day: due, interval: interval }
            parse_reviews(items, idx + 1, List.append(acc, review))
        }
    }
}

json_has_exact_fields : RocJson, List(Str), List(Str) -> Bool
json_has_exact_fields = |value, required, optional| match RocJson.as_object(value) {
    Err(_) => Bool.False
    Ok(fields) => {
        allowed = List.concat(required, optional)
        List.len(fields) >= List.len(required) and List.len(fields) <= List.len(allowed)
            and List.all(required, |key| json_field_count(fields, key) == 1)
            and List.all(fields, |field| json_field_count(fields, field.key) == 1 and List.any(allowed, |key| key == field.key))
    }
}

json_field_count : List({ key : Str, value : RocJson }), Str -> U64
json_field_count = |fields, key| List.len(List.keep_if(fields, |field| field.key == key))

bounded_nonempty : Str, U64 -> Bool
bounded_nonempty = |text, limit| text != "" and text_bytes(text) <= limit

valid_sha256 : Str -> Bool
valid_sha256 = |text| {
    bytes = Str.to_utf8(text)
    List.len(bytes) == 64 and List.all(bytes, |byte| (byte >= 48 and byte <= 57) or (byte >= 97 and byte <= 102))
}

source_relation_json : SourceRelation -> RocJson
source_relation_json = |relation| RocJson.Object([
    { key: "format", value: RocJson.String("id.study-source-relation.v1") },
    { key: "citation_format", value: RocJson.String("id.atlas-quote.v1") },
    { key: "source", value: RocJson.Object([
        { key: "source_id", value: RocJson.String(relation.source_id) },
        { key: "revision_id", value: RocJson.String(relation.revision_id) },
    ]) },
    { key: "provenance_id", value: RocJson.String(relation.provenance_id) },
    { key: "sha256", value: RocJson.String(relation.sha256) },
    { key: "selector", value: RocJson.Object(List.concat(
        [
            { key: "type", value: RocJson.String("TextQuoteSelector") },
            { key: "exact_sha256", value: RocJson.String(relation.selector_exact_sha256) },
        ],
        List.concat(
            if relation.selector_prefix_sha256 == "" { [] } else { [{ key: "prefix_sha256", value: RocJson.String(relation.selector_prefix_sha256) }] },
            if relation.selector_suffix_sha256 == "" { [] } else { [{ key: "suffix_sha256", value: RocJson.String(relation.selector_suffix_sha256) }] },
        ),
    )) },
])

deck_card_json : Card -> RocJson
deck_card_json = |card| {
    is_reference_only = match card.answer_mode { ReferenceOnly => Bool.True, RetainedCopy => Bool.False }
    base = [
        { key: "id", value: RocJson.String(card.id) },
        { key: "front", value: RocJson.String(card.front) },
        { key: "answer_mode", value: RocJson.String(if is_reference_only { "reference-only" } else { "retained-copy" }) },
    ]
    fields = if is_reference_only {
        List.concat(base, match card.source_relation {
            None => []
            Some(relation) => [{ key: "source_relation", value: source_relation_json(relation) }]
        })
    } else {
        List.concat(
            List.concat(base, [{ key: "back", value: RocJson.String(card.back) }]),
            match card.source_relation {
                None => []
                Some(relation) => [{ key: "source_relation", value: source_relation_json(relation) }]
            },
        )
    }
    RocJson.Object(fields)
}

deck_export : List(Card) -> Str
deck_export = |cards| RocJson.encode_or(RocJson.Object([
    { key: "v", value: RocJson.Number("2") },
    { key: "cards", value: RocJson.Array(List.map(cards, deck_card_json)) },
]), "{}")

progress_export : U64, List(Review) -> Str
progress_export = |day, reviews| RocJson.encode_or(RocJson.Object([
    { key: "v", value: RocJson.Number("1") },
    { key: "day", value: RocJson.Number(U64.to_str(day)) },
    { key: "reviews", value: RocJson.Array(List.map(reviews, |r| RocJson.Object([
        { key: "card_id", value: RocJson.String(r.card_id) },
        { key: "box", value: RocJson.Number(U64.to_str(r.box)) },
        { key: "due_day", value: RocJson.Number(U64.to_str(r.due_day)) },
        { key: "interval", value: RocJson.Number(U64.to_str(r.interval)) },
    ]))) },
]), "{}")

## Host-level restart is private and must keep the author's deck. The
## public deck and the portable grades remain independently shareable.
snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "session", value: RocJson.Number("1") },
    { key: "deck", value: RocJson.String(deck_export(model.cards)) },
    { key: "progress", value: RocJson.String(progress_export(model.day, model.reviews)) },
    { key: "selected", value: RocJson.Number(U64.to_str(model.selected)) },
    { key: "revealed", value: RocJson.Bool(model.revealed) },
    { key: "quiz_active", value: RocJson.Bool(model.quiz_active) },
    { key: "quiz_over", value: RocJson.Bool(model.quiz_over) },
    { key: "quiz_won", value: RocJson.Bool(model.quiz_won) },
    { key: "quiz_round", value: RocJson.Number(U64.to_str(model.quiz_round)) },
    { key: "quiz_rounds_total", value: RocJson.Number(U64.to_str(model.quiz_rounds_total)) },
    { key: "quiz_needed", value: RocJson.Number(U64.to_str(model.quiz_needed)) },
    { key: "quiz_score", value: RocJson.Number(U64.to_str(model.quiz_score)) },
    { key: "quiz_lives", value: RocJson.Number(U64.to_str(model.quiz_lives)) },
    { key: "quiz_streak", value: RocJson.Number(U64.to_str(model.quiz_streak)) },
    { key: "quiz_correct", value: RocJson.Number(U64.to_str(model.quiz_correct)) },
    { key: "quiz_answered", value: RocJson.Bool(model.quiz_answered) },
    { key: "quiz_hint_used", value: RocJson.Bool(model.quiz_hint_used) },
    { key: "quiz_front", value: RocJson.String(model.quiz_front) },
    { key: "quiz_back", value: RocJson.String(model.quiz_back) },
    { key: "quiz_deck_cursor", value: RocJson.Number(U64.to_str(model.quiz_deck_cursor)) },
    { key: "quiz_use_deck", value: RocJson.Bool(model.quiz_use_deck) },
    { key: "quiz_best", value: RocJson.Number(U64.to_str(model.quiz_best)) },
    { key: "quiz_quarters", value: RocJson.Number(U64.to_str(model.quiz_quarters)) },
]), "{}")

restore : Str -> Model
restore = |raw| {
    fresh = init(0)
    match RocJson.decode(raw) {
        Err(_) => fresh
        Ok(doc) => if json_u64_or(doc, "session", 0) != 1 {
            fresh
        } else {
            match decode_deck(RocJson.get_string_or(doc, "deck", "")) {
                Err(_) => fresh
                Ok(cards) => match decode_progress(RocJson.get_string_or(doc, "progress", "")) {
                    Err(_) => fresh
                    Ok(progress) => {
                        selected = json_u64_or(doc, "selected", 0)
                        revealed = match RocJson.get(doc, "revealed") {
                            Ok(value) => match RocJson.as_bool(value) {
                                Ok(flag) => flag
                                Err(_) => Bool.False
                            }
                            Err(_) => Bool.False
                        }
                        can_show = match List.get(cards, selected) {
                            Ok(card) => has_answer(card)
                            Err(_) => Bool.False
                        }
                        valid = List.all(progress.reviews, |r| List.any(cards, |c| c.id == r.card_id))
                        ## Legacy session-1 snapshots have no quiz fields; defaults
                        ## restore them idle. New snapshots resume a run exactly,
                        ## so a host restart cannot refund a life or a hint.
                        quiz_active = RocJson.get_bool_or(doc, "quiz_active", Bool.False)
                        quiz_over = RocJson.get_bool_or(doc, "quiz_over", Bool.False)
                        quiz_won = RocJson.get_bool_or(doc, "quiz_won", Bool.False)
                        quiz_round = json_u64_or(doc, "quiz_round", 0)
                        quiz_rounds_total = json_u64_or(doc, "quiz_rounds_total", 0)
                        quiz_needed = json_u64_or(doc, "quiz_needed", 0)
                        quiz_score = json_u64_or(doc, "quiz_score", 0)
                        quiz_lives = json_u64_or(doc, "quiz_lives", 0)
                        quiz_streak = json_u64_or(doc, "quiz_streak", 0)
                        quiz_correct = json_u64_or(doc, "quiz_correct", 0)
                        quiz_answered = RocJson.get_bool_or(doc, "quiz_answered", Bool.False)
                        quiz_hint_used = RocJson.get_bool_or(doc, "quiz_hint_used", Bool.False)
                        quiz_front = RocJson.get_string_or(doc, "quiz_front", "")
                        quiz_back = RocJson.get_string_or(doc, "quiz_back", "")
                        quiz_deck_cursor = json_u64_or(doc, "quiz_deck_cursor", 0)
                        quiz_use_deck = RocJson.get_bool_or(doc, "quiz_use_deck", Bool.False)
                        quiz_best = json_u64_or(doc, "quiz_best", 0)
                        quiz_quarters = json_u64_or(doc, "quiz_quarters", 0)
                        quiz_bounds = quiz_round <= quiz_max_rounds and quiz_rounds_total <= quiz_max_rounds
                            and quiz_needed <= quiz_max_rounds and quiz_score <= 10000 and quiz_lives <= quiz_start_lives
                            and quiz_streak <= quiz_max_rounds and quiz_correct <= quiz_max_rounds
                            and quiz_deck_cursor <= max_cards and quiz_best <= 10000 and quiz_quarters <= 1000000
                            and text_bytes(quiz_front) <= max_text_bytes and text_bytes(quiz_back) <= max_text_bytes
                        quiz_shape = if quiz_active {
                            quiz_rounds_total >= 3 and quiz_round >= 1 and quiz_round <= quiz_rounds_total
                                and quiz_needed == quiz_rounds_total - 1 and quiz_front != "" and quiz_back != ""
                                and quiz_correct <= quiz_round and (quiz_over or quiz_lives >= 1)
                                and (!quiz_won or quiz_over)
                        } else {
                            !quiz_over and !quiz_won and quiz_round == 0 and quiz_rounds_total == 0 and quiz_needed == 0
                                and quiz_score == 0 and quiz_lives == 0 and quiz_streak == 0 and quiz_correct == 0
                                and !quiz_answered and !quiz_hint_used and quiz_front == "" and quiz_back == ""
                                and quiz_deck_cursor == 0 and !quiz_use_deck
                        }
                        if !valid or selected > List.len(cards) or !quiz_bounds or !quiz_shape {
                            fresh
                        } else {
                            { ..fresh, cards: cards, reviews: progress.reviews, day: progress.day,
                                selected: selected, revealed: revealed and can_show and !(quiz_active and !quiz_over), next_id: 1,
                                quiz_active: quiz_active, quiz_over: quiz_over, quiz_won: quiz_won, quiz_round: quiz_round,
                                quiz_rounds_total: quiz_rounds_total, quiz_needed: quiz_needed, quiz_score: quiz_score,
                                quiz_lives: quiz_lives, quiz_streak: quiz_streak, quiz_correct: quiz_correct,
                                quiz_answered: quiz_answered, quiz_hint_used: quiz_hint_used, quiz_front: quiz_front,
                                quiz_back: quiz_back, quiz_deck_cursor: quiz_deck_cursor, quiz_use_deck: quiz_use_deck,
                                quiz_best: quiz_best, quiz_quarters: quiz_quarters,
                                last_msg: if quiz_active { "RESUMED challenge round=${U64.to_str(quiz_round)}/${U64.to_str(quiz_rounds_total)} score=${U64.to_str(quiz_score)} lives=${U64.to_str(quiz_lives)}" } else { "RESUMED study" } }
                        }
                    }
                }
            }
        }
    }
}

records : Model -> Str
records = |model| {
    selected = selected_card(model)
    card_fields = match selected {
        None => [
            { key: "card_id", value: RocJson.Null },
            { key: "front", value: RocJson.String("") },
            { key: "answer", value: RocJson.String("") },
            { key: "box", value: RocJson.Number("0") },
            { key: "due_day", value: RocJson.Number("0") },
        ]
        Some(card) => [
            { key: "card_id", value: RocJson.String(card.id) },
            { key: "front", value: RocJson.String(card.front) },
            { key: "answer", value: RocJson.String(if model.revealed and !(model.quiz_active and !model.quiz_over) { card.back } else { "" }) },
            { key: "box", value: RocJson.Number(U64.to_str(review_for(model.reviews, card.id).box)) },
            { key: "due_day", value: RocJson.Number(U64.to_str(review_for(model.reviews, card.id).due_day)) },
        ]
    }
    ## During a live run the deck export would leak current and future
    ## answers, so it (and typed import/progress text) is redacted until
    ## the run ends. The quiz answer appears only once the round has
    ## been answered or revealed at the cost of a life.
    RocJson.encode_or(RocJson.Object(List.concat(
        [
            { key: "app_id", value: RocJson.String("study") },
            { key: "day", value: RocJson.Number(U64.to_str(model.day)) },
            { key: "revealed", value: RocJson.Bool(model.revealed) },
            { key: "cards", value: RocJson.Number(U64.to_str(List.len(model.cards))) },
            { key: "transclude_refs", value: RocJson.Array(List.map(study_transclude_refs(model), |s| RocJson.String(s))) },
            { key: "due_today", value: RocJson.Number(U64.to_str(due_count(model.cards, model.reviews, model.day))) },
            { key: "deck_export", value: RocJson.String(if model.quiz_active and !model.quiz_over { "" } else { deck_export(model.cards) }) },
            { key: "progress_export", value: RocJson.String(progress_export(model.day, model.reviews)) },
            { key: "import_input", value: RocJson.String(if model.quiz_active and !model.quiz_over { "" } else { model.import_input }) },
            { key: "progress_input", value: RocJson.String(if model.quiz_active and !model.quiz_over { "" } else { model.progress_input }) },
            { key: "quiz_active", value: RocJson.Bool(model.quiz_active) },
            { key: "quiz_over", value: RocJson.Bool(model.quiz_over) },
            { key: "quiz_won", value: RocJson.Bool(model.quiz_won) },
            { key: "quiz_round", value: RocJson.Number(U64.to_str(model.quiz_round)) },
            { key: "quiz_rounds_total", value: RocJson.Number(U64.to_str(model.quiz_rounds_total)) },
            { key: "quiz_needed", value: RocJson.Number(U64.to_str(model.quiz_needed)) },
            { key: "quiz_score", value: RocJson.Number(U64.to_str(model.quiz_score)) },
            { key: "quiz_lives", value: RocJson.Number(U64.to_str(model.quiz_lives)) },
            { key: "quiz_streak", value: RocJson.Number(U64.to_str(model.quiz_streak)) },
            { key: "quiz_correct", value: RocJson.Number(U64.to_str(model.quiz_correct)) },
            { key: "quiz_answered", value: RocJson.Bool(model.quiz_answered) },
            { key: "quiz_hint_used", value: RocJson.Bool(model.quiz_hint_used) },
            { key: "quiz_hint_cost", value: RocJson.Number(U64.to_str(if model.quiz_active and !model.quiz_over { hint_cost(model.quiz_round) } else { 0 })) },
            { key: "quiz_front", value: RocJson.String(model.quiz_front) },
            { key: "quiz_answer", value: RocJson.String(if model.quiz_answered or model.quiz_over { model.quiz_back } else { "" }) },
            { key: "quiz_best", value: RocJson.Number(U64.to_str(model.quiz_best)) },
            { key: "quiz_quarters", value: RocJson.Number(U64.to_str(model.quiz_quarters)) },
            { key: "buttons", value: RocJson.String(buttons_row) },
            { key: "last_msg", value: RocJson.String(if Str.starts_with(model.last_msg, "DECK_JSON ") { "DECK_READY" } else if Str.starts_with(model.last_msg, "PROGRESS_JSON ") { "PROGRESS_READY" } else { model.last_msg }) },
        ],
        card_fields,
    )), "{}")
}

view : Model -> Str
view = |model| render_semantic(model)

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| render_semantic(model)

render_semantic : Model -> Str
render_semantic = |model| {
    card_panel = match selected_card(model) {
        None => Ui.card("Study Card", [Ui.text("Add a card with: add prompt | answer")])
        Some(card) => Ui.card("Card ${U64.to_str(model.selected + 1)} of ${U64.to_str(List.len(model.cards))}", [
            Ui.heading(2.U8, "Prompt"),
            Ui.text(card.front),
            Ui.heading(2.U8, "Answer"),
            Ui.text(if model.quiz_active and !model.quiz_over { "Locked during challenge" } else if !has_answer(card) { "Source unavailable. Use Next Due Card to review saved answers." } else if model.revealed { card.back } else { "Reveal to see the answer" }),
            Ui.text("Box ${U64.to_str(review_for(model.reviews, card.id).box)} · due day ${U64.to_str(review_for(model.reviews, card.id).due_day)}"),
        ])
    }
    controls = Ui.toolbar("Study Controls", [
        Ui.button("next", "Next Due Card"),
        Ui.button("show", if model.revealed { "Hide Answer" } else { "Reveal Answer" }),
        Ui.button("remember", "Remembered"),
        Ui.button("miss", "Missed"),
    ])
    quiz_locked = model.quiz_active and !model.quiz_over
    quiz_panel = Ui.card("Arcade Quarter Challenge", [
        Ui.text("GOAL: clear the rounds with the needed correct answers before your 3 lives run out. Awards and hint costs rise each round."),
        Ui.text("DANGER: a wrong answer or reveal loses a life; a hint costs points; restart wipes score; deck and progress are locked during a run."),
        Ui.text(if model.quiz_active {
            "Round ${U64.to_str(model.quiz_round)} of ${U64.to_str(model.quiz_rounds_total)} · score ${U64.to_str(model.quiz_score)} · lives ${U64.to_str(model.quiz_lives)} · streak ${U64.to_str(model.quiz_streak)} · correct ${U64.to_str(model.quiz_correct)} of ${U64.to_str(model.quiz_needed)} needed · best ${U64.to_str(model.quiz_best)}"
        } else {
            "Insert a quarter with Challenge. With fewer than three saved-answer cards, a built-in five-card bank is used; your deck and progress are never graded by the game."
        }),
        Ui.text(if model.quiz_active { model.quiz_front } else { "No challenge running." }),
        Ui.text(if model.quiz_answered or model.quiz_over { "Answer: ${model.quiz_back}" } else if model.quiz_active { "Answer hidden until you answer or pay a life to reveal." } else { "" }),
        Ui.text(buttons_row),
    ])
    quiz_controls = Ui.toolbar("Challenge Controls", [
        Ui.button("challenge", "Insert Quarter / Challenge"),
        Ui.button("hint", "Hint (costs points)"),
        Ui.button("reveal", "Reveal (loses a life)"),
        Ui.button("restart", "Restart (wipes score)"),
        Ui.button("study", "Return to Study"),
    ])
    answer_form = Ui.form("answer", [
        Ui.field("text", "Your answer", "guess", ""),
        Ui.button("answer", "Answer"),
    ])
    add_form = Ui.form("add_card", [
        Ui.field("text", "Prompt", "front", if quiz_locked { "" } else { model.front_input }),
        Ui.field("text", "Answer", "back", if quiz_locked { "" } else { model.back_input }),
        Ui.button("add_card", "Add Card"),
    ])
    import_form = Ui.form("import_deck", [
        Ui.field("text", "Portable deck JSON", "deck", if quiz_locked { "" } else { model.import_input }),
        Ui.button("import_deck", "Import Deck"),
    ])
    progress_form = Ui.form("restore_progress", [
        Ui.field("text", "Private progress JSON", "progress", if quiz_locked { "" } else { model.progress_input }),
        Ui.button("restore_progress", "Restore Progress"),
    ])
    exchange_panel = Ui.section("Portable Exchange", [
        Ui.button("deck", "Export Deck"),
        Ui.button("progress", "Export Personal Progress"),
        import_form,
        progress_form,
    ])
    status = Ui.status_bar_text("Study Status", "Day ${U64.to_str(model.day)} · ${U64.to_str(due_count(model.cards, model.reviews, model.day))} due · ${model.last_msg}")
    Ui.render_json(Ui.doc("Study Cards", Ui.document([Ui.page("Study Cards", [quiz_controls, answer_form, quiz_panel, controls, add_form, card_panel, exchange_panel, status])]), [
        Ui.action("deck", "deck", "Export the portable deck"),
        Ui.action("progress", "progress", "Export personal progress"),
        Ui.action("next", "next", "Select the next due card or advance to the next challenge round"),
        Ui.action("show", "show", "Reveal or hide the answer"),
        Ui.action("remember", "remember", "Remembered this card"),
        Ui.action("miss", "miss", "Missed this card"),
        Ui.action("challenge", "challenge", "Insert a quarter and start the challenge"),
        Ui.action("answer", "answer", "Answer the current challenge round"),
        Ui.action("hint", "hint", "Buy a hint with points"),
        Ui.action("reveal", "reveal", "Reveal the challenge answer at the cost of a life"),
        Ui.action("restart", "restart", "Restart the challenge, wiping score"),
        Ui.action("study", "study", "Return to study mode"),
        Ui.action("status", "status", "Show status"),
        Ui.action("help", "help", "List commands"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    study_content = match selected_card(model) {
        None => ["No cards. Add one with: add prompt | answer"]
        Some(card) => [
            "CARD: ${card.id}",
            "FRONT: ${card.front}",
            if !has_answer(card) { "BACK: Source unavailable. Enter next to review saved answers." } else if model.revealed { "BACK: ${card.back}" } else { "BACK: (hidden; enter show)" },
            "BOX: ${U64.to_str(review_for(model.reviews, card.id).box)} DUE: ${U64.to_str(review_for(model.reviews, card.id).due_day)}",
        ]
    }
    quiz_content = [
        "CHALLENGE round=${U64.to_str(model.quiz_round)}/${U64.to_str(model.quiz_rounds_total)} score=${U64.to_str(model.quiz_score)} lives=${U64.to_str(model.quiz_lives)} streak=${U64.to_str(model.quiz_streak)} correct=${U64.to_str(model.quiz_correct)}/${U64.to_str(model.quiz_needed)} best=${U64.to_str(model.quiz_best)}",
        "QUESTION: ${model.quiz_front}",
        if model.quiz_answered or model.quiz_over { "ANSWER: ${model.quiz_back}" } else { "ANSWER: (hidden; answer <text>, hint costs ${U64.to_str(hint_cost(model.quiz_round))}, reveal loses a life)" },
    ]
    content = if model.quiz_active { quiz_content } else { study_content }
    Line.format_lines(List.concat(
        [
            "STUDY day=${U64.to_str(model.day)} cards=${U64.to_str(List.len(model.cards))} due=${U64.to_str(due_count(model.cards, model.reviews, model.day))}",
            "GOAL: challenge clears its rounds with the needed correct answers before 3 lives run out; awards and hint costs rise each round.",
            "DANGER: wrong/reveal loses a life, hint costs points, restart wipes score, deck/progress lock during a run.",
        ],
        List.concat(content, [buttons_row, model.last_msg]),
    ))
}

status_line : Model -> Str
status_line = |model| {
    active = if model.quiz_active { "true" } else { "false" }
    "STATUS day=${U64.to_str(model.day)} cards=${U64.to_str(List.len(model.cards))} due=${U64.to_str(due_count(model.cards, model.reviews, model.day))} challenge_active=${active} round=${U64.to_str(model.quiz_round)}/${U64.to_str(model.quiz_rounds_total)} score=${U64.to_str(model.quiz_score)} lives=${U64.to_str(model.quiz_lives)} correct=${U64.to_str(model.quiz_correct)}/${U64.to_str(model.quiz_needed)} best=${U64.to_str(model.quiz_best)}"
}

split_front_back : Str -> { ok : Bool, front : Str, back : Str }
split_front_back = |raw| {
    bytes = Str.to_utf8(raw)
    split = find_byte(bytes, 0, 124)
    if split >= List.len(bytes) {
        { ok: Bool.False, front: "", back: "" }
    } else {
        left = trim_text(RocText.text_of(List.sublist(bytes, { start: 0, len: split })))
        right = trim_text(RocText.text_of(List.sublist(bytes, { start: split + 1, len: List.len(bytes) - split - 1 })))
        { ok: left != "" and right != "", front: left, back: right }
    }
}

tail_after_first_space : Str -> Str
tail_after_first_space = |raw| {
    bytes = Str.to_utf8(raw)
    stop = find_space(bytes, 0)
    if stop >= List.len(bytes) { "" } else { RocText.text_of(List.sublist(bytes, { start: stop + 1, len: List.len(bytes) - stop - 1 })) }
}

find_space : List(U8), U64 -> U64
find_space = |bytes, idx| if idx >= List.len(bytes) { idx } else if byte_at(bytes, idx) == 32 or byte_at(bytes, idx) == 9 { idx } else { find_space(bytes, idx + 1) }

find_byte : List(U8), U64, U8 -> U64
find_byte = |bytes, idx, wanted| if idx >= List.len(bytes) { idx } else if byte_at(bytes, idx) == wanted { idx } else { find_byte(bytes, idx + 1, wanted) }

trim_text : Str -> Str
trim_text = |raw| {
    bytes = Str.to_utf8(raw)
    start = trim_start(bytes, 0)
    end = trim_end(bytes, List.len(bytes))
    if end <= start { "" } else { RocText.text_of(List.sublist(bytes, { start: start, len: end - start })) }
}

trim_start : List(U8), U64 -> U64
trim_start = |bytes, idx| if idx >= List.len(bytes) { idx } else if RocText.is_space(byte_at(bytes, idx)) { trim_start(bytes, idx + 1) } else { idx }

trim_end : List(U8), U64 -> U64
trim_end = |bytes, end| if end == 0 { 0 } else if RocText.is_space(byte_at(bytes, end - 1)) { trim_end(bytes, end - 1) } else { end }

text_bytes : Str -> U64
text_bytes = |s| List.len(Str.to_utf8(s))

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0.U8

parse_u64_or : Str, U64 -> U64
parse_u64_or = |raw, fallback| match U64.from_str(trim_text(raw)) {
    Ok(n) => n
    Err(_) => fallback
}

json_value_or : RocJson, Str -> RocJson
json_value_or = |doc, key| match RocJson.get(doc, key) {
    Ok(value) => value
    Err(_) => RocJson.Null
}

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |doc, key, fallback| match RocJson.get(doc, key) {
    Ok(value) => match RocJson.as_number(value) {
        Ok(s) => parse_u64_or(s, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
}

# Model oracle: a varied sequence of day moves preserves monotonicity and the upper bound.
expect {
    days = [0.U64, 1.U64, 2.U64, 13.U64, 365000.U64, 12.U64, 365001.U64, 14.U64]
    bounded = List.fold(days, init(0), |state, requested| update(state, 1, "day ${U64.to_str(requested)}"))
    bounded.day == max_day
        and day_sequence_is_monotone(days, 0, 0)
}

day_sequence_is_monotone : List(U64), U64, U64 -> Bool
day_sequence_is_monotone = |days, idx, current| {
    if idx >= List.len(days) {
        Bool.True
    } else {
        requested = List.get(days, idx) ?? 0
        next = if requested > max_day { max_day } else if requested < current { current } else { requested }
        next >= current and day_sequence_is_monotone(days, idx + 1, next)
    }
}

# Browser form oracle: a submitted semantic form uses the same validated card creator as stdio.
expect {
    event = "{\"kind\":\"submit\",\"action_id\":\"add_card\",\"values\":{\"front\":\"猫\",\"back\":\"cat\"}}"
    made = update(init(0), 1, event)
    List.len(made.cards) == 1
        and match List.get(made.cards, 0) {
            Ok(card) => card.id == "card-1" and card.front == "猫" and card.back == "cat"
            Err(_) => Bool.False
        }
}

# Scheduler model oracle: miss is due next day; a recall at box 0 advances to a one-day interval.
expect {
    m0 = update(init(0), 1, "add こんにちは | hello")
    m1 = update(m0, 1, "show")
    m2 = update(m1, 1, "miss")
    missed = review_for(m2.reviews, "card-1")
    m3 = update(m2, 1, "day 1")
    m4 = update(m3, 1, "next")
    m5 = update(m4, 1, "show")
    m6 = update(m5, 1, "remember")
    recalled = review_for(m6.reviews, "card-1")
    missed.due_day == 1
        and m4.selected == 0
        and recalled.box == 1
        and recalled.interval == 1
        and recalled.due_day == 2
}

# Atomic import oracle: a malformed later card cannot partially replace an existing deck.
expect {
    m0 = update(init(0), 1, "add Original | Answer")
    m1 = update(m0, 1, "import {\"v\":1,\"cards\":[{\"id\":\"ok\",\"front\":\"New\",\"back\":\"Card\"},{\"id\":\"bad\",\"front\":\"missing answer\"}]}")
    deck_export(m1.cards) == deck_export(m0.cards)
        and Str.contains(m1.last_msg, "ERR import_card_fields")
}

# Portable deck oracle: exchange JSON contains card content and no private schedule fields.
expect {
    m0 = update(init(0), 1, "add 雪 | snow")
    deck = deck_export(m0.cards)
    Str.contains(deck, "雪")
        and Str.contains(deck, "snow")
        and !Str.contains(deck, "due_day")
        and !Str.contains(deck, "\"box\"")
}

# Snapshot oracle: personal review restore changes day and grades without replacing portable card content.
expect {
    start = update(init(0), 1, "add Unicode 猫 | cat")
    revealed = update(start, 1, "show")
    remembered = update(revealed, 1, "remember")
    saved = progress_export(remembered.day, remembered.reviews)
    exchanged = update(remembered, 1, "import {\"v\":1,\"cards\":[{\"id\":\"card-1\",\"front\":\"Nouveau\",\"back\":\"New answer\"}]}")
    restored = update(exchanged, 1, "restore ${saved}")
    card = selected_card(restored)
    state = review_for(restored.reviews, "card-1")
    card_matches = match card {
        Some(c) => c.id == "card-1" and c.front == "Nouveau" and c.back == "New answer"
            and match c.answer_mode { RetainedCopy => Bool.True, ReferenceOnly => Bool.False }
            and match c.source_relation { None => Bool.True, Some(_) => Bool.False }
        None => Bool.False
    }
    card_matches and restored.day == remembered.day
        and state.box == 1
        and state.due_day == 1
}

# Host snapshot oracle: the local app snapshot round-trips both deck and progress while exports remain separate.
expect {
    start = update(init(0), 1, "add 猫 | cat")
    marked = update(update(start, 1, "show"), 1, "remember")
    round_trip = restore(snapshot(marked))
    deck_export(round_trip.cards) == deck_export(marked.cards)
        and round_trip.reviews == marked.reviews
        and round_trip.day == marked.day
        and !Str.contains(deck_export(marked.cards), "due_day")
        and Str.contains(progress_export(marked.day, marked.reviews), "\"box\"")
}

# Source-revision oracle: the strict v2 model preserves exact source identity and explicit answer mode.
expect {
    source_deck = "{\"v\":2,\"cards\":[{\"id\":\"ref\",\"front\":\"What grew in spring?\",\"answer_mode\":\"reference-only\",\"source_relation\":{\"format\":\"id.study-source-relation.v1\",\"citation_format\":\"id.atlas-quote.v1\",\"source\":{\"source_id\":\"note-a\",\"revision_id\":\"r1\"},\"provenance_id\":\"pub-r1\",\"sha256\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\",\"selector\":{\"type\":\"TextQuoteSelector\",\"exact_sha256\":\"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\"}}}]}"
    match decode_deck(source_deck) {
        Ok(cards) => deck_export(cards) == source_deck
        Err(_) => Bool.False
    }
}

# Offline review oracle: even a legacy revealed flag grants no grade.
expect {
    local = update(init(0), 1, "add orchard | spring")
    match selected_card(local) {
        None => Bool.False
        Some(card) => {
            blocked = { ..card, answer_mode: ReferenceOnly, back: "" }
            mixed = { ..local, cards: [blocked, { ..card, id: "other" }], revealed: Bool.True }
            denied = List.fold(["remember", "show", "miss", "reveal"], mixed, |m, cmd| update(m, 1, cmd))
            next = update(denied, 1, "next")
            !denied.revealed and denied.reviews == mixed.reviews
                and denied.last_msg == "ERR source_unavailable"
                and next.selected == 1 and !next.revealed
        }
    }
}

# Invalid progress restore oracle: malformed snapshots leave day and grades intact.
expect {
    m0 = update(init(0), 1, "add prompt | answer")
    m1 = update(update(m0, 1, "show"), 1, "remember")
    rejected = update(m1, 1, "restore {\"v\":1,\"day\":999999,\"reviews\":[]}")
    rejected.day == m1.day
        and rejected.reviews == m1.reviews
        and Str.contains(rejected.last_msg, "ERR restore_day")
}

# Arcade Quarter win oracle: the built-in bank plays to a completed win from an empty deck.
expect {
    m0 = update(init(0), 1, "challenge")
    m1 = update(m0, 1, "answer Paris")
    m2 = update(update(m1, 1, "next"), 1, "answer au")
    m3 = update(update(m2, 1, "next"), 1, "answer Mars")
    m4 = update(update(m3, 1, "next"), 1, "answer 12")
    m5 = update(update(m4, 1, "next"), 1, "answer Austen")
    m0.quiz_active and !m0.quiz_use_deck and m0.quiz_rounds_total == 5 and m0.quiz_needed == 4
        and m5.quiz_over and m5.quiz_won and m5.quiz_correct == 5 and m5.quiz_lives == 3
        and m5.quiz_score == 1200 and m5.quiz_best == 1200
        and Str.contains(m5.last_msg, "GAME_OVER WIN")
        and List.len(m5.cards) == 0 and List.len(m5.reviews) == 0
}

# Arcade Quarter lose oracle: three wrong answers spend all lives and end the run.
expect {
    m0 = update(init(0), 1, "challenge")
    m1 = update(m0, 1, "answer London")
    m2 = update(update(m1, 1, "next"), 1, "answer Fe")
    m3 = update(update(m2, 1, "next"), 1, "answer Venus")
    m4 = update(m3, 1, "next")
    m1.quiz_lives == 2 and m2.quiz_lives == 1
        and m3.quiz_over and !m3.quiz_won and m3.quiz_lives == 0 and m3.quiz_correct == 0
        and Str.contains(m3.last_msg, "GAME_OVER LOSE")
        and Str.contains(m4.last_msg, "ERR game_over")
}

# Hint, leak and invalid-feedback oracle: hints cost points once, the answer
# is absent from every surface before it counts, and bad moves change nothing.
expect {
    idle_answer = update(init(0), 1, "answer Paris")
    m0 = update(init(0), 1, "challenge")
    skipped = update(m0, 1, "next")
    empty = update(m0, 1, "answer")
    unknown = update(m0, 1, "frobnicate")
    hinted = update(m0, 1, "hint")
    hinted_again = update(hinted, 1, "hint")
    answered = update(hinted, 1, "answer Paris")
    Str.contains(idle_answer.last_msg, "ERR no_challenge")
        and Str.contains(skipped.last_msg, "ERR answer_first") and skipped.quiz_round == 1
        and Str.contains(empty.last_msg, "ERR usage: answer")
        and Str.contains(unknown.last_msg, "ERR unknown_command")
        and !Str.contains(stdio_view(m0), "Paris")
        and !Str.contains(records(m0), "Paris")
        and !Str.contains(view(m0), "Paris")
        and Str.contains(stdio_view(m0), buttons_row)
        and Str.contains(stdio_view(m0), "GOAL:")
        and Str.contains(stdio_view(m0), "DANGER:")
        and hinted.quiz_score == 80 and hinted.quiz_hint_used
        and Str.contains(hinted.last_msg, "HINT cost=20")
        and !Str.contains(hinted.last_msg, "Paris")
        and Str.contains(hinted_again.last_msg, "ERR hint_already_used")
        and hinted_again.quiz_score == 80
        and answered.quiz_score == 180 and answered.quiz_correct == 1
}

# Deck challenge oracle: deck answers do not leak, study commands lock,
# reveal counts as a miss, undo cannot farm, restart wipes the run, and the
# restarted deck game still wins without touching deck or progress.
expect {
    d0 = update(init(0), 1, "add Qone | secret-one")
    d1 = update(d0, 1, "add Qtwo | secret-two")
    decked = update(d1, 1, "add Qthree | secret-three")
    m0 = update(decked, 1, "challenge")
    locked = update(m0, 1, "deck")
    hinted = update(m0, 1, "hint")
    undone = update(hinted, 1, "undo")
    revealed = update(undone, 1, "reveal")
    farmed = update(revealed, 1, "answer secret-one")
    restarted = update(farmed, 1, "restart")
    w1 = update(restarted, 1, "answer secret-one")
    w2 = update(update(w1, 1, "next"), 1, "answer secret-two")
    w3 = update(update(w2, 1, "next"), 1, "answer secret-three")
    m0.quiz_use_deck and m0.quiz_rounds_total == 3 and m0.quiz_needed == 2
        and !Str.contains(records(m0), "secret-")
        and !Str.contains(stdio_view(m0), "secret-")
        and !Str.contains(view(m0), "secret-")
        and Str.contains(locked.last_msg, "ERR quiz_locked") and deck_export(locked.cards) == deck_export(decked.cards)
        and hinted.quiz_score == 80
        and Str.contains(undone.last_msg, "ERR undo_unavailable_no_farming")
        and undone.quiz_score == 80 and undone.quiz_lives == 3
        and revealed.quiz_lives == 2 and revealed.quiz_answered
        and Str.contains(revealed.last_msg, "REVEALED_COUNTS_AS_MISS")
        and Str.contains(farmed.last_msg, "ERR already_answered") and farmed.quiz_score == 80
        and restarted.quiz_score == 100 and restarted.quiz_lives == 3 and restarted.quiz_round == 1
        and restarted.quiz_correct == 0 and restarted.quiz_quarters == 2
        and w3.quiz_over and w3.quiz_won and w3.quiz_correct == 3 and w3.quiz_score == 580
        and deck_export(w3.cards) == deck_export(decked.cards) and List.len(w3.reviews) == List.len(decked.reviews) and w3.day == decked.day
}

# Snapshot oracle: a legacy session-1 snapshot restores idle, while a new
# snapshot resumes score, paid hint, lives and answered state exactly.
expect {
    legacy = restore("{\"session\":1,\"deck\":\"{\\\"v\\\":1,\\\"cards\\\":[{\\\"id\\\":\\\"card-1\\\",\\\"front\\\":\\\"猫\\\",\\\"back\\\":\\\"cat\\\"}]}\",\"progress\":\"{\\\"v\\\":1,\\\"day\\\":0,\\\"reviews\\\":[]}\",\"selected\":0,\"revealed\":false}")
    m0 = update(init(0), 1, "challenge")
    hinted = update(m0, 1, "hint")
    resumed = restore(snapshot(hinted))
    wrong = update(resumed, 1, "answer London")
    resumed_wrong = restore(snapshot(wrong))
    List.len(legacy.cards) == 1 and !legacy.quiz_active and legacy.quiz_score == 0
        and resumed.quiz_active and resumed.quiz_round == 1 and resumed.quiz_score == 80
        and resumed.quiz_hint_used and resumed.quiz_lives == 3 and resumed.quiz_front == hinted.quiz_front
        and resumed_wrong.quiz_lives == 2 and resumed_wrong.quiz_answered and resumed_wrong.quiz_score == 80
}

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry `last_msg`, so the program's snapshot
## keeps them on marker lines after the app's own snapshot, which is unchanged.
last_msg_marker : Str
last_msg_marker = "\n#status "

kept_snapshot : Model -> Str
kept_snapshot = |model| Str.concat(Str.concat(snapshot(model), last_msg_marker), model.last_msg)

kept_restore : Str -> Model
kept_restore = |text| {
    rest0 = text
    split0 = Str.split_on(rest0, last_msg_marker)
    rest1 = List.first(split0) ?? ""
    last_msg_value = List.last(split0) ?? ""
    restored = restore(rest1)
    if List.len(split0) == 2 and snapshot(restored) == rest1 {
        { ..restored, last_msg: last_msg_value }
    } else {
        restore(text)
    }
}

# --- Shared Primitives & Transclude integration -----------------------------

canonical_item_uri : Str -> Str
canonical_item_uri = |id| Primitives.canonical_uri("study", "card", id)

expect {
    u = canonical_item_uri("k-1")
    u == "id.study/v1:card:k-1"
        and Primitives.extract_refs("See [[note:index]]") == ["note:index"]
        and (match Transclude.parse_directives("@ref(target=\"${u}\")") { Ok(d) => List.len(d) == 1, Err(_) => Bool.False })
}

study_transclude_refs : Model -> List(Str)
study_transclude_refs = |model|
    List.fold(model.cards, [], |acc, c| {
        match Transclude.parse_directives(c.front) {
            Ok(dirs) => List.concat(acc, List.map(dirs, |d| d.target))
            Err(_) => acc
        }
    })

expect Str.contains(records(init(0)), "\"transclude_refs\":")
