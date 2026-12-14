## Pure 9x9 Go play phase. Captures, suicide and simple ko are implemented;
## two successive passes hand off to scoring, which is intentionally separate.
Go9 := {}.{
    Player := [Black, White].{}
    Position := { x : U64, y : U64 }.{}
    Tile := [Empty, BlackStone, WhiteStone].{}
    Status := [ToMove(Player), ScoringReady].{}
    Action := [Place({ player : Player, at : Position }), Pass(Player)].{}
    Failure := [Finished, WrongPlayer, OutOfBounds, Occupied, Suicide, Ko].{}
    State := {
        board : List(U64), previous : List(U64), status : Status,
        consecutive_passes : U64, ply : U64,
    }.{}
    Accepted := { state : State, captured : U64 }.{}
    Rejection := { ordinal : U64, reason : Failure }.{}

    ScoreFailure := [NotReady, InvalidKomi, AnchorOutOfBounds, NoStoneAtAnchor, DuplicateDeadGroup].{}
    ScoreResult := [Won(Player), Draw].{}
    Score := {
        black_stones : U64, white_stones : U64, black_territory : U64, white_territory : U64,
        neutral : U64, white_komi_half : U64, black_half : U64, white_half : U64, winner : ScoreResult,
    }.{}

    ## Area count after both sides pass, from explicit agreed dead-group
    ## anchors (one per dead group). No algorithm judges life and death.
    ## Komi is an explicit White bonus expressed in half-points, 0..162.
    score : State, List(Position), U64 -> Try(Score, ScoreFailure)
    score = |state, anchors, white_komi_half| match state.status {
        Status.ToMove(_) => Err(ScoreFailure.NotReady)
        Status.ScoringReady =>
            if white_komi_half > 162 { Err(ScoreFailure.InvalidKomi) }
            else { match adjudicate(state.board, anchors) {
                Err(reason) => Err(reason)
                Ok(dead) => {
                    board = paint(state.board, dead, 0)
                    area = tally(board, 0, [], { black_stones: 0, white_stones: 0, black_territory: 0, white_territory: 0, neutral: 0 })
                    black_half = (area.black_stones + area.black_territory) * 2
                    white_half = (area.white_stones + area.white_territory) * 2 + white_komi_half
                    winner =
                        if black_half > white_half { ScoreResult.Won(Player.Black) }
                        else if white_half > black_half { ScoreResult.Won(Player.White) }
                        else { ScoreResult.Draw }
                    Ok({
                        black_stones: area.black_stones, white_stones: area.white_stones,
                        black_territory: area.black_territory, white_territory: area.white_territory,
                        neutral: area.neutral, white_komi_half, black_half, white_half, winner,
                    })
                }
            } }
    }

    start : State
    start = { board: List.repeat(0, 81), previous: [], status: Status.ToMove(Player.Black), consecutive_passes: 0, ply: 0 }

    HandicapFailure := [WrongCount, OutOfBounds, Duplicate].{}
    HandicapReplayFailure := [InvalidSetup(HandicapFailure), RefusedTurn(Rejection)].{}

    ## Place two to nine caller-selected Black stones before the first turn.
    ## Setup is not a move, cannot contain duplicates, and leaves White to
    ## play. This does not choose standard handicap points or change komi.
    start_with_handicap : List(Position) -> Try(State, HandicapFailure)
    start_with_handicap = |points| {
        size = List.len(points)
        if size < 2 or size > 9 { Err(HandicapFailure.WrongCount) }
        else {
            validated = List.fold_until(points, Ok([]), |progress, point| match progress {
                Err(reason) => Break(Err(reason))
                Ok(indices) => {
                    if point.x >= 9 or point.y >= 9 { Break(Err(HandicapFailure.OutOfBounds)) }
                    else {
                        index = index_of(point)
                        if listed(indices, index) { Break(Err(HandicapFailure.Duplicate)) }
                        else { Continue(Ok(List.append(indices, index))) }
                    }
                }
            })
            match validated {
                Err(reason) => Err(reason)
                Ok(indices) => Ok({ ..start, board: paint(start.board, indices, 1), status: Status.ToMove(Player.White) })
            }
        }
    }

    ## Replay against explicit setup coordinates. The first played move still
    ## has ordinal 1; setup stones are not part of the turn tape.
    replay_with_handicap : List(Position), List(Action) -> Try(State, HandicapReplayFailure)
    replay_with_handicap = |points, actions| match start_with_handicap(points) {
        Err(reason) => Err(HandicapReplayFailure.InvalidSetup(reason))
        Ok(initial) => match replay_from(initial, actions, 0) {
            Err(rejected) => Err(HandicapReplayFailure.RefusedTurn(rejected))
            Ok(finished) => Ok(finished)
        }
    }

    tile : State, Position -> Try(Tile, Failure)
    tile = |state, at| {
        if at.x >= 9 or at.y >= 9 { Err(Failure.OutOfBounds) }
        else {
            value = cell(state.board, index_of(at))
            if value == 1 { Ok(Tile.BlackStone) }
            else if value == 2 { Ok(Tile.WhiteStone) }
            else { Ok(Tile.Empty) }
        }
    }

    ## Use states from start/apply/replay. A refusal does not mutate the board.
    apply : State, Action -> Try(Accepted, Failure)
    apply = |state, action| match state.status {
        Status.ScoringReady => Err(Failure.Finished)
        Status.ToMove(turn) => match action {
            Action.Pass(player) =>
                if code(player) != code(turn) { Err(Failure.WrongPlayer) }
                else { Ok(passing(state, turn)) }
            Action.Place(move) =>
                if code(move.player) != code(turn) { Err(Failure.WrongPlayer) }
                else if move.at.x >= 9 or move.at.y >= 9 { Err(Failure.OutOfBounds) }
                else { placing(state, turn, index_of(move.at)) }
        }
    }

    ## A legal placement and the number of opponent stones it would take.
    PlacementPreview := { at : Position, captured : U64 }.{}

    ## List legal placements for the current player in row-major order.
    ## Uses the same board rules as apply without changing the input state.
    ## Quiet placements have zero captures. Pass is not a placement.
    placement_previews : State -> List(PlacementPreview)
    placement_previews = |state| match state.status {
        Status.ScoringReady => []
        Status.ToMove(turn) => List.fold_with_index(state.board, [], |offers, stone, cell_index|
            if cell_index >= 81 or stone != 0 { offers }
            else match placing(state, turn, cell_index) {
                Ok(accepted) =>
                    List.append(offers, { at: { x: cell_index % 9, y: cell_index / 9 }, captured: accepted.captured })
                Err(_) => offers
            }
        )
    }

    ## List legal stone placements for the current player, top row first.
    ## Pass is not a placement. A board awaiting scoring has no placements.
    legal_placements : State -> List(Position)
    legal_placements = |state| List.map(placement_previews(state), |preview| preview.at)

    ## Deterministic one-move hint, not a strategic player. Prefer immediate
    ## captures, then closeness to the center, then row-major order.
    ## Never previews a pass or a move the rules reject.
    suggest_placement : State -> Try(PlacementPreview, [NoPlacement])
    suggest_placement = |state| List.fold(placement_previews(state), Err(NoPlacement), |best, option|
        match best {
            Err(NoPlacement) => Ok(option)
            Ok(chosen) =>
                if option.captured > chosen.captured or
                    (option.captured == chosen.captured and center_gap(option.at) < center_gap(chosen.at)) {
                    Ok(option)
                } else { best }
        }
    )

    ## Turn the simple hint policy into an ordinary, replayable action
    ## for the active player. Pass only when no stone placement is legal.
    ## Once both players pass, the bot cannot continue into scoring.
    suggest_action : State -> Try(Action, Failure)
    suggest_action = |state| match state.status {
        Status.ScoringReady => Err(Failure.Finished)
        Status.ToMove(player) => match suggest_placement(state) {
            Ok(hint) => Ok(Action.Place({ player, at: hint.at }))
            Err(NoPlacement) => Ok(Action.Pass(player))
        }
    }

    ## A second local-play policy: prefer avoiding self-atari (one liberty)
    ## when possible, then prefer captures, center proximity, and row-major
    ## order. This is one-move advice, not life-and-death analysis.
    suggest_safer_action : State -> Try(Action, Failure)
    suggest_safer_action = |state| match state.status {
        Status.ScoringReady => Err(Failure.Finished)
        Status.ToMove(player) => {
            selected = List.fold_with_index(state.board, Err(NoPlacement), |best, stone, index|
                if index >= 81 or stone != 0 { best }
                else match placing(state, player, index) {
                    Err(_) => best
                    Ok(move) => {
                        point = { x: index % 9, y: index / 9 }
                        safer = has_two_liberties(move.state.board, code(player), index)
                        candidate = { point, safer, captures: move.captured }
                        match best {
                            Err(NoPlacement) => Ok(candidate)
                            Ok(chosen) =>
                                if (safer and !chosen.safer) or
                                    (safer == chosen.safer and (candidate.captures > chosen.captures or
                                        (candidate.captures == chosen.captures and center_gap(point) < center_gap(chosen.point)))) {
                                    Ok(candidate)
                                } else { best }
                        }
                    }
                }
            )
            match selected {
                Err(NoPlacement) => Ok(Action.Pass(player))
                Ok(chosen) => Ok(Action.Place({ player, at: chosen.point }))
            }
        }
    }

    center_gap : Position -> U64
    center_gap = |point| {
        dx = if point.x < 4 { 4 - point.x } else { point.x - 4 }
        dy = if point.y < 4 { 4 - point.y } else { point.y - 4 }
        dx + dy
    }

    replay : List(Action) -> Try(State, Rejection)
    replay = |actions| replay_from(start, actions, 0)
}

code : Go9.Player -> U64
code = |side| match side {
    Go9.Player.Black => 1
    Go9.Player.White => 2
}

other : Go9.Player -> Go9.Player
other = |side| match side {
    Go9.Player.Black => Go9.Player.White
    Go9.Player.White => Go9.Player.Black
}

index_of : Go9.Position -> U64
index_of = |point| point.y * 9 + point.x

cell : List(U64), U64 -> U64
cell = |board, index| List.get(board, index) ?? 0

listed : List(U64), U64 -> Bool
listed = |indices, index| List.any(indices, |item| item == index)

neighbors : U64 -> List(U64)
neighbors = |position| {
    column = position % 9
    left = if column == 0 { [] } else { [position - 1] }
    right = if column == 8 { [] } else { [position + 1] }
    above = if position < 9 { [] } else { [position - 9] }
    below = if position >= 72 { [] } else { [position + 9] }
    List.concat(List.concat(left, right), List.concat(above, below))
}

has_two_liberties : List(U64), U64, U64 -> Bool
has_two_liberties = |board, color, origin| {
    connected = group(board, color, origin)
    found = List.fold_until(connected.stones, [], |known, stone| {
        around = List.fold(neighbors(stone), known, |acc, point|
            if cell(board, point) == 0 and !listed(acc, point) { List.append(acc, point) } else { acc }
        )
        if List.len(around) >= 2 { Break(around) } else { Continue(around) }
    })
    List.len(found) >= 2
}

paint : List(U64), List(U64), U64 -> List(U64)
paint = |board, positions, color| List.fold_with_index(board, [], |acc, value, index|
    List.append(acc, if listed(positions, index) { color } else { value })
)

same_board : List(U64), List(U64) -> Bool
same_board = |a, b| {
    List.len(a) == List.len(b) and List.fold_with_index(a, Bool.True, |same, value, index|
        same and value == cell(b, index)
    )
}

Group : { stones : List(U64), liberty : Bool }

group : List(U64), U64, U64 -> Group
group = |board, color, origin| visit(board, color, [origin], { stones: [], liberty: Bool.False })

visit : List(U64), U64, List(U64), Group -> Group
visit = |board, color, pending, seen| match List.first(pending) {
    Err(_) => seen
    Ok(point) => {
        remaining = List.drop_first(pending, 1)
        value = cell(board, point)
        if value == 0 {
            visit(board, color, remaining, { ..seen, liberty: Bool.True })
        } else if value != color or listed(seen.stones, point) {
            visit(board, color, remaining, seen)
        } else {
            visit(board, color, List.concat(remaining, neighbors(point)), { ..seen, stones: List.append(seen.stones, point) })
        }
    }
}

capture : List(U64), U64, U64 -> List(U64)
capture = |board, enemy, index| {
    result = List.fold(neighbors(index), { scanned: [], removed: [] }, |acc, point|
        if cell(board, point) != enemy or listed(acc.scanned, point) { acc }
        else {
            connected = group(board, enemy, point)
            scanned = List.concat(acc.scanned, connected.stones)
            removed = if connected.liberty { acc.removed } else { List.concat(acc.removed, connected.stones) }
            { scanned, removed }
        }
    )
    result.removed
}

passing : Go9.State, Go9.Player -> Go9.Accepted
passing = |state, player| {
    passes = state.consecutive_passes + 1
    status = if passes == 2 { Go9.Status.ScoringReady } else { Go9.Status.ToMove(other(player)) }
    { state: { ..state, previous: state.board, status, consecutive_passes: passes, ply: state.ply + 1 }, captured: 0 }
}

placing : Go9.State, Go9.Player, U64 -> Try(Go9.Accepted, Go9.Failure)
placing = |state, player, index| {
    if cell(state.board, index) != 0 {
        Err(Go9.Failure.Occupied)
    } else {
        own = code(player)
        opponent = other(player)
        with_stone = paint(state.board, [index], own)
        prisoners = capture(with_stone, code(opponent), index)
        board = paint(with_stone, prisoners, 0)
        own_group = group(board, own, index)
        if !own_group.liberty {
            Err(Go9.Failure.Suicide)
        } else if same_board(board, state.previous) {
            Err(Go9.Failure.Ko)
        } else {
            next = { board, previous: state.board, status: Go9.Status.ToMove(opponent), consecutive_passes: 0, ply: state.ply + 1 }
            Ok({ state: next, captured: List.len(prisoners) })
        }
    }
}

replay_from : Go9.State, List(Go9.Action), U64 -> Try(Go9.State, Go9.Rejection)
replay_from = |state, actions, index| match List.get(actions, index) {
    Err(_) => Ok(state)
    Ok(action) => match Go9.apply(state, action) {
        Err(reason) => Err({ ordinal: index + 1, reason })
        Ok(entry) => replay_from(entry.state, actions, index + 1)
    }
}

place : Go9.Player, U64, U64 -> Go9.Action
place = |player, x, y| Go9.Action.Place({ player, at: { x, y } })

fixture : List(U64), List(U64) -> Go9.State
fixture = |black, white| {
    black_board = paint(Go9.start.board, black, 1)
    { ..Go9.start, board: paint(black_board, white, 2) }
}

expect match Go9.tile(Go9.start, { x: 0, y: 0 }) {
    Ok(Go9.Tile.Empty) => List.len(Go9.start.board) == 81
    _ => Bool.False
}

expect match Go9.apply(Go9.start, place(Go9.Player.White, 0, 0)) {
    Err(Go9.Failure.WrongPlayer) => Bool.True
    _ => Bool.False
}

expect match Go9.apply(Go9.start, place(Go9.Player.Black, 9, 0)) {
    Err(Go9.Failure.OutOfBounds) => Bool.True
    _ => Bool.False
}

expect match Go9.replay([place(Go9.Player.Black, 0, 0), place(Go9.Player.White, 0, 0)]) {
    Err(rejected) => match rejected.reason {
        Go9.Failure.Occupied => rejected.ordinal == 2
        _ => Bool.False
    }
    _ => Bool.False
}

# Direct row-boundary oracle: the flat neighboring indexes 8 and 9 are
# opposite edges on successive rows, not adjacent columns.
expect List.len(neighbors(8)) == 2 and listed(neighbors(8), 7) and listed(neighbors(8), 17) and
    List.len(neighbors(9)) == 3 and listed(neighbors(9), 0) and listed(neighbors(9), 10) and listed(neighbors(9), 18)

# Corner capture leaves an unrelated stone on the opposite edge.
expect match Go9.apply(fixture([1], [0, 8]), place(Go9.Player.Black, 0, 1)) {
    Err(_) => Bool.False
    Ok(entry) => entry.captured == 1 and cell(entry.state.board, 0) == 0 and cell(entry.state.board, 8) == 2
}

# Two whites on the near edge share just index 2 as their last liberty.
expect match Go9.apply(fixture([9, 10], [0, 1]), place(Go9.Player.Black, 2, 0)) {
    Err(_) => Bool.False
    Ok(entry) => entry.captured == 2 and cell(entry.state.board, 0) == 0 and cell(entry.state.board, 1) == 0
}

# One placement takes both distinct adjacent groups after it fills their shared liberty.
expect match Go9.apply(fixture([0, 2, 18], [1, 9]), place(Go9.Player.Black, 1, 1)) {
    Err(_) => Bool.False
    Ok(entry) => entry.captured == 2 and cell(entry.state.board, 1) == 0 and cell(entry.state.board, 9) == 0
}

# One move touches a single bent White group twice and must count each stone once.
expect match Go9.apply(fixture([2, 11, 18, 19], [0, 1, 9]), place(Go9.Player.Black, 1, 1)) {
    Err(_) => Bool.False
    Ok(entry) => entry.captured == 3 and cell(entry.state.board, 10) == 1
}

expect match Go9.apply(fixture([], [1, 9]), place(Go9.Player.Black, 0, 0)) {
    Err(Go9.Failure.Suicide) => Bool.True
    _ => Bool.False
}

# White (1,1) is captured by Black (1,2); immediate recapture would restore
# the original board. A passing turn followed by a remote play releases ko.
ko_position : Go9.State
ko_position = fixture([1, 9, 11], [10, 18, 20, 28])

expect match Go9.apply(ko_position, place(Go9.Player.Black, 1, 2)) {
    Err(_) => Bool.False
    Ok(black) => match Go9.apply(black.state, place(Go9.Player.White, 1, 1)) {
        Err(Go9.Failure.Ko) => black.captured == 1
        _ => Bool.False
    }
}

expect match Go9.apply(ko_position, place(Go9.Player.Black, 1, 2)) {
    Err(_) => Bool.False
    Ok(black) => match Go9.apply(black.state, Go9.Action.Pass(Go9.Player.White)) {
        Err(_) => Bool.False
        Ok(white_pass) => match Go9.apply(white_pass.state, place(Go9.Player.Black, 8, 8)) {
            Err(_) => Bool.False
            Ok(remote) => match Go9.apply(remote.state, place(Go9.Player.White, 1, 1)) {
                Err(_) => Bool.False
                Ok(white) => remote.state.consecutive_passes == 0 and white.captured == 1 and cell(white.state.board, 80) == 1
            }
        }
    }
}

expect match Go9.replay([Go9.Action.Pass(Go9.Player.Black), Go9.Action.Pass(Go9.Player.White)]) {
    Err(_) => Bool.False
    Ok(state) => match state.status {
        Go9.Status.ScoringReady => state.ply == 2 and state.consecutive_passes == 2
        _ => Bool.False
    }
}

expect match Go9.replay([Go9.Action.Pass(Go9.Player.Black), Go9.Action.Pass(Go9.Player.White), place(Go9.Player.Black, 1, 1)]) {
    Err(rejected) => match rejected.reason {
        Go9.Failure.Finished => rejected.ordinal == 3
        _ => Bool.False
    }
    _ => Bool.False
}


# Resolve every anchor against the same unchanged finished board. Two anchors
# on one group are an error rather than silently counting a group twice.
adjudicate : List(U64), List(Go9.Position) -> Try(List(U64), Go9.ScoreFailure)
adjudicate = |board, anchors| List.fold(anchors, Ok([]), |result, anchor| match result {
    Err(reason) => Err(reason)
    Ok(dead) =>
        if anchor.x >= 9 or anchor.y >= 9 {
            Err(Go9.ScoreFailure.AnchorOutOfBounds)
        } else {
            index = index_of(anchor)
            value = cell(board, index)
            if value == 0 { Err(Go9.ScoreFailure.NoStoneAtAnchor) }
            else if listed(dead, index) { Err(Go9.ScoreFailure.DuplicateDeadGroup) }
            else { Ok(List.concat(dead, (group(board, value, index)).stones)) }
        }
})

Area : {
    black_stones : U64, white_stones : U64, black_territory : U64, white_territory : U64, neutral : U64,
}
Region : { spaces : List(U64), touches_black : Bool, touches_white : Bool }

empty_region : List(U64), List(U64), Region -> Region
empty_region = |board, pending, explored| match List.first(pending) {
    Err(_) => explored
    Ok(point) => {
        rest = List.drop_first(pending, 1)
        kind = cell(board, point)
        if kind == 1 {
            empty_region(board, rest, { ..explored, touches_black: Bool.True })
        } else if kind == 2 {
            empty_region(board, rest, { ..explored, touches_white: Bool.True })
        } else if listed(explored.spaces, point) {
            empty_region(board, rest, explored)
        } else {
            empty_region(
                board, List.concat(rest, neighbors(point)),
                { ..explored, spaces: List.append(explored.spaces, point) },
            )
        }
    }
}

tally : List(U64), U64, List(U64), Area -> Area
tally = |board, index, visited, area| {
    if index >= 81 { area }
    else {
        value = cell(board, index)
        if value == 1 {
            tally(board, index + 1, visited, { ..area, black_stones: area.black_stones + 1 })
        } else if value == 2 {
            tally(board, index + 1, visited, { ..area, white_stones: area.white_stones + 1 })
        } else if listed(visited, index) {
            tally(board, index + 1, visited, area)
        } else {
            region = empty_region(board, [index], { spaces: [], touches_black: Bool.False, touches_white: Bool.False })
            size = List.len(region.spaces)
            updated =
                if region.touches_black and !region.touches_white { { ..area, black_territory: area.black_territory + size } }
                else if region.touches_white and !region.touches_black { { ..area, white_territory: area.white_territory + size } }
                else { { ..area, neutral: area.neutral + size } }
            tally(board, index + 1, List.concat(visited, region.spaces), updated)
        }
    }
}

scoring_state : Go9.State, List(U64) -> Go9.State
scoring_state = |state, board| { ..state, board, status: Go9.Status.ScoringReady, consecutive_passes: 2 }

area_total : Go9.Score -> U64
area_total = |score| score.black_stones + score.white_stones + score.black_territory + score.white_territory + score.neutral

expect match Go9.score(Go9.start, [], 15) {
    Err(Go9.ScoreFailure.NotReady) => Bool.True
    _ => Bool.False
}

expect match Go9.score(scoring_state(Go9.start, Go9.start.board), [], 0) {
    Err(_) => Bool.False
    Ok(result) => match result.winner {
        Go9.ScoreResult.Draw => result.neutral == 81 and result.black_half == 0 and result.white_half == 0
        _ => Bool.False
    }
}

expect match Go9.score(scoring_state(Go9.start, Go9.start.board), [], 163) {
    Err(Go9.ScoreFailure.InvalidKomi) => Bool.True
    _ => Bool.False
}

expect match Go9.score(scoring_state(Go9.start, Go9.start.board), [{ x: 0, y: 0 }], 0) {
    Err(Go9.ScoreFailure.NoStoneAtAnchor) => Bool.True
    _ => Bool.False
}

expect match Go9.score(scoring_state(Go9.start, Go9.start.board), [{ x: 0, y: 9 }], 0) {
    Err(Go9.ScoreFailure.AnchorOutOfBounds) => Bool.True
    _ => Bool.False
}

# Each corner eye occupies its own one-point territory despite nearby
# opponent stones outside the eye boundary.
eyes_board : List(U64)
eyes_board = paint(paint(List.repeat(1, 81), [0, 80], 0), [71, 79], 2)

expect match Go9.score(scoring_state(Go9.start, eyes_board), [], 15) {
    Err(_) => Bool.False
    Ok(result) => match result.winner {
        Go9.ScoreResult.Won(Go9.Player.Black) => result.black_stones == 77 and result.white_stones == 2 and
            result.black_territory == 1 and result.white_territory == 1 and result.neutral == 0 and
            result.black_half == 156 and result.white_half == 21 and result.white_komi_half == 15 and area_total(result) == 81
        _ => Bool.False
    }
}

# One connected empty region borders both sides and stays neutral.
mixed_board : Go9.State
mixed_board = fixture([0], [80])

expect match Go9.score(scoring_state(mixed_board, mixed_board.board), [], 1) {
    Err(_) => Bool.False
    Ok(result) => match result.winner {
        Go9.ScoreResult.Won(Go9.Player.White) => result.neutral == 79 and result.black_territory == 0 and result.white_territory == 0 and
            result.black_half == 2 and result.white_half == 3 and area_total(result) == 81
        _ => Bool.False
    }
}

dead_fixture : Go9.State
dead_fixture = fixture([2, 9, 10], [0, 1])

expect match Go9.score(scoring_state(dead_fixture, dead_fixture.board), [{ x: 1, y: 0 }], 0) {
    Err(_) => Bool.False
    Ok(result) => result.black_stones == 3 and result.white_stones == 0 and result.black_territory == 78 and area_total(result) == 81
}

expect match Go9.score(scoring_state(dead_fixture, dead_fixture.board), [{ x: 0, y: 0 }, { x: 1, y: 0 }], 0) {
    Err(Go9.ScoreFailure.DuplicateDeadGroup) => Bool.True
    _ => Bool.False
}

has_offer = |available, col, row| List.any(available, |offer| offer.x == col and offer.y == row)

expect {
    options = Go9.legal_placements(Go9.start)
    List.len(options) == 81 and
        match (List.first(options), List.get(options, 9), List.get(options, 80)) {
            (Ok(first), Ok(next_row), Ok(last)) =>
                first.x == 0 and first.y == 0 and next_row.x == 0 and next_row.y == 1 and last.x == 8 and last.y == 8
            _ => Bool.False
        }
}

expect {
    surrounded = Go9.legal_placements(fixture([], [1, 9]))
    capture_options = Go9.legal_placements(fixture([1], [0, 8]))
    !has_offer(surrounded, 0, 0) and !has_offer(surrounded, 1, 0) and
        has_offer(capture_options, 0, 1)
}

expect match Go9.apply(ko_position, place(Go9.Player.Black, 1, 2)) {
    Err(_) => Bool.False
    Ok(taken_stone) => {
        recapture_options = Go9.legal_placements(taken_stone.state)
        !has_offer(recapture_options, 1, 1) and has_offer(recapture_options, 8, 8)
    }
}

expect match Go9.replay([Go9.Action.Pass(Go9.Player.Black), Go9.Action.Pass(Go9.Player.White)]) {
    Err(_) => Bool.False
    Ok(legal_placements_finished_board) => List.is_empty(Go9.legal_placements(legal_placements_finished_board))
}


expect {
    tactical = fixture([3, 9, 11], [0, 2])
    hints = Go9.placement_previews(tactical)
    List.any(hints, |hint| hint.at.x == 1 and hint.at.y == 0 and hint.captured == 2) and
        List.any(hints, |hint| hint.at.x == 8 and hint.at.y == 8 and hint.captured == 0) and
        List.all(hints, |hint| match Go9.apply(tactical, Go9.Action.Place({ player: Go9.Player.Black, at: hint.at })) {
            Ok(taken) => taken.captured == hint.captured
            Err(_) => Bool.False
        }) and
        tactical.ply == 0 and cell(tactical.board, 0) == 2 and cell(tactical.board, 2) == 2
}

expect match Go9.apply(ko_position, place(Go9.Player.Black, 1, 2)) {
    Err(_) => Bool.False
    Ok(ko_preview_taken) => {
        offers_after_take = Go9.placement_previews(ko_preview_taken.state)
        !List.any(offers_after_take, |hint| hint.at.x == 1 and hint.at.y == 1) and
            List.any(offers_after_take, |hint| hint.at.x == 8 and hint.at.y == 8 and hint.captured == 0)
    }
}

expect match Go9.replay([Go9.Action.Pass(Go9.Player.Black), Go9.Action.Pass(Go9.Player.White)]) {
    Err(_) => Bool.False
    Ok(tactical_finished) => List.is_empty(Go9.placement_previews(tactical_finished))
}


hint_is = |result, x, y, captures| match result {
    Ok(hint) => hint.at.x == x and hint.at.y == y and hint.captured == captures
    Err(NoPlacement) => Bool.False
}

expect hint_is(Go9.suggest_placement(Go9.start), 4, 4, 0)

expect hint_is(Go9.suggest_placement(fixture([40], [])), 4, 3, 0)

expect hint_is(Go9.suggest_placement(fixture([3, 9, 11], [0, 2])), 1, 0, 2)

expect match Go9.replay([Go9.Action.Pass(Go9.Player.Black), Go9.Action.Pass(Go9.Player.White)]) {
    Err(_) => Bool.False
    Ok(hint_finished) => match Go9.suggest_placement(hint_finished) {
        Err(NoPlacement) => Bool.True
        Ok(_) => Bool.False
    }
}


collect_auto_actions : Go9.State, U64, List(Go9.Action) -> Try(List(Go9.Action), [Unavailable])
collect_auto_actions = |position, left, trace| {
    if left == 0 { Ok(trace) }
    else {
        match Go9.suggest_action(position) {
            Err(_) => Err(Unavailable)
            Ok(action) => match Go9.apply(position, action) {
                Err(_) => Err(Unavailable)
                Ok(applied) => collect_auto_actions(applied.state, left - 1, List.append(trace, action))
            }
        }
    }
}

expect match collect_auto_actions(Go9.start, 12, []) {
    Err(_) => Bool.False
    Ok(trace) => match (List.first(trace), List.get(trace, 1), Go9.replay(trace), collect_auto_actions(Go9.start, 12, [])) {
        (Ok(Go9.Action.Place(first)), Ok(Go9.Action.Place(second)), Ok(done), Ok(repeated)) =>
            code(first.player) == 1 and first.at.x == 4 and first.at.y == 4 and
            code(second.player) == 2 and second.at.x == 4 and second.at.y == 3 and
            done.ply == 12 and List.len(trace) == 12 and
            match Go9.replay(repeated) {
                Ok(again) => same_board(done.board, again.board) and same_board(done.previous, again.previous)
                Err(_) => Bool.False
            }
        _ => Bool.False
    }
}

expect {
    saturated = { ..Go9.start, board: List.repeat(1, 81) }
    match Go9.suggest_action(saturated) {
        Ok(Go9.Action.Pass(side)) =>
            code(side) == 1 and
            match Go9.apply(saturated, Go9.Action.Pass(side)) {
                Ok(passed) => passed.state.consecutive_passes == 1 and passed.state.ply == 1
                Err(_) => Bool.False
            }
        _ => Bool.False
    }
}

expect match Go9.replay([Go9.Action.Pass(Go9.Player.Black), Go9.Action.Pass(Go9.Player.White)]) {
    Err(_) => Bool.False
    Ok(auto_finished) => match Go9.suggest_action(auto_finished) {
        Err(Go9.Failure.Finished) => Bool.True
        _ => Bool.False
    }
}

expect match Go9.suggest_safer_action(Go9.start) {
    Ok(Go9.Action.Place(move)) => move.at.x == 4 and move.at.y == 4
    _ => Bool.False
}

expect {
    surrounded = fixture([], [31, 39, 41])
    match (Go9.suggest_action(surrounded), Go9.suggest_safer_action(surrounded)) {
        (Ok(Go9.Action.Place(greedy)), Ok(Go9.Action.Place(safer))) => {
            applied = match Go9.apply(surrounded, Go9.Action.Place(safer)) {
                Ok(entry) => entry.state.ply == surrounded.ply + 1
                Err(_) => Bool.False
            }
            greedy.at.x == 4 and greedy.at.y == 4 and safer.at.x == 4 and safer.at.y == 5 and applied
        }
        _ => Bool.False
    }
}

expect match Go9.replay([Go9.Action.Pass(Go9.Player.Black), Go9.Action.Pass(Go9.Player.White)]) {
    Err(_) => Bool.False
    Ok(done) => match Go9.suggest_safer_action(done) {
        Err(Go9.Failure.Finished) => Bool.True
        _ => Bool.False
    }
}

small_handicap : List(Go9.Position)
small_handicap = [{ x: 2, y: 2 }, { x: 6, y: 6 }]

expect match Go9.start_with_handicap(small_handicap) {
    Err(_) => Bool.False
    Ok(initial) => match (initial.status, Go9.tile(initial, { x: 2, y: 2 }), Go9.tile(initial, { x: 6, y: 6 })) {
        (Go9.Status.ToMove(Go9.Player.White), Ok(Go9.Tile.BlackStone), Ok(Go9.Tile.BlackStone)) =>
            initial.ply == 0 and initial.consecutive_passes == 0 and List.is_empty(initial.previous)
        _ => Bool.False
    }
}

expect match (
    Go9.start_with_handicap([{ x: 2, y: 2 }]),
    Go9.start_with_handicap([{ x: 2, y: 2 }, { x: 2, y: 2 }]),
    Go9.start_with_handicap([{ x: 2, y: 2 }, { x: 9, y: 0 }]),
) {
    (Err(Go9.HandicapFailure.WrongCount), Err(Go9.HandicapFailure.Duplicate), Err(Go9.HandicapFailure.OutOfBounds)) => Bool.True
    _ => Bool.False
}

expect match Go9.replay_with_handicap(small_handicap, [Go9.Action.Pass(Go9.Player.Black)]) {
    Err(Go9.HandicapReplayFailure.RefusedTurn(turn)) => match turn.reason {
        Go9.Failure.WrongPlayer => turn.ordinal == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Go9.replay_with_handicap(small_handicap, [place(Go9.Player.White, 4, 4), Go9.Action.Pass(Go9.Player.Black), Go9.Action.Pass(Go9.Player.White)]) {
    Err(_) => Bool.False
    Ok(finished) => match (finished.status, Go9.tile(finished, { x: 4, y: 4 }), Go9.tile(finished, { x: 6, y: 6 })) {
        (Go9.Status.ScoringReady, Ok(Go9.Tile.WhiteStone), Ok(Go9.Tile.BlackStone)) => finished.ply == 3
        _ => Bool.False
    }
}
