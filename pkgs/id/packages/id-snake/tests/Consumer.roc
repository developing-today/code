import snake.Transcript
import snake.SnakeText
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

expect match SnakeText.replay(4, 4, 1, ["keep", "south"]) {
    Ok(state) => SnakeText.render(state) == "Snake 4x4\n.*..\n.ooo\n...H\n....\nTicks: 2 | Length: 4 | Growth: 1 | Facing: south | Running"
    Err(_) => Bool.False
}

portable_snake : Str -> Bool
portable_snake = |wire| match Transcript.decode(wire) {
    Err(_) => Bool.False
    Ok(decoded) => match (decoded.state.status, Transcript.export(decoded.trace)) {
        (Snake.Status.Wall, Ok(encoded)) =>
            encoded == wire and decoded.trace.seed == 1 and decoded.trace.commands == ["keep", "east"] and
            decoded.state.ticks == 2 and List.len(decoded.state.body) == 4
        _ => Bool.False
    }
}
expect portable_snake("snake-v1|4|4|1|keep,east")
