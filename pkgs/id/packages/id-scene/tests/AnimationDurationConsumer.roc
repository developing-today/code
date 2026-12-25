import scene.Animation

AnimationDurationConsumer := {}.{}

expect match (
    Animation.total_duration(4, 100, Animation.Mode.Once),
    Animation.total_duration(4, 100, Animation.Mode.Loop),
    Animation.total_duration(4, 100, Animation.Mode.PingPong),
    Animation.total_duration(1, 100, Animation.Mode.PingPong),
) {
    (Ok(400), Ok(400), Ok(600), Ok(100)) => Bool.True
    _ => Bool.False
}

expect match (
    Animation.total_duration(0, 100, Animation.Mode.Loop),
    Animation.total_duration(4, 0, Animation.Mode.Loop),
    Animation.total_duration(18446744073709551615, 2, Animation.Mode.Once),
    Animation.total_duration(9223372036854775809, 1, Animation.Mode.PingPong),
) {
    (Err(EmptyClip), Err(ZeroDuration), Err(DurationOverflow), Err(DurationOverflow)) => Bool.True
    _ => Bool.False
}

expect match (
    Animation.timed_total([50, 120, 30]),
    Animation.timed_total([]),
    Animation.timed_total([50, 0, 30]),
    Animation.timed_total([18446744073709551615, 1]),
) {
    (Ok(200), Err(EmptyClip), Err(ZeroDuration), Err(DurationOverflow)) => Bool.True
    _ => Bool.False
}

expect match (
    Animation.frame_remaining(3, 100, Animation.Mode.Once, 0),
    Animation.frame_remaining(3, 100, Animation.Mode.Once, 99),
    Animation.frame_remaining(3, 100, Animation.Mode.Once, 299),
    Animation.frame_remaining(3, 100, Animation.Mode.Once, 300),
    Animation.frame_remaining(3, 100, Animation.Mode.Loop, 300),
    Animation.frame_remaining(3, 100, Animation.Mode.PingPong, 325),
    Animation.frame_remaining(0, 100, Animation.Mode.Loop, 0),
    Animation.frame_remaining(3, 0, Animation.Mode.Loop, 0),
) {
    (Ok(100), Ok(1), Ok(1), Ok(0), Ok(100), Ok(75), Err(EmptyClip), Err(ZeroDuration)) => Bool.True
    _ => Bool.False
}
