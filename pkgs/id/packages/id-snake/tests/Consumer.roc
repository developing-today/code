import snake.Snake

Consumer := {}.{}

keep_east : List(Snake.Turn)
keep_east = [Snake.Turn.Keep, Snake.Turn.Keep]

expect match Snake.replay(4, 4, 1, keep_east) {
    Err(_) => Bool.False
    Ok(state) => match state.status {
        Snake.Status.Wall => state.ticks == 2 and List.len(state.body) == 4
        _ => Bool.False
    }
}
