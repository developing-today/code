import scene.Camera
import scene.SpringEase

CameraEase0110z := {}.{}

# Camera.follow: centered tracking, left/right world clamping, and oversized window clamping.
expect {
    mid = Camera.follow(100, 30, 50)
    left = Camera.follow(100, 30, 5)
    right = Camera.follow(100, 30, 95)
    wide = Camera.follow(40, 100, 20)
    mid.start == 35
        and mid.end == 65
        and left.start == 0
        and left.end == 30
        and right.start == 70
        and right.end == 100
        and wide.start == 0
        and wide.end == 40
}

# Camera.tiles and Camera.clip: partial tile inclusion, empty spans, and error guards.
expect match (
    Camera.tiles({ start: 16, end: 49 }, 16),
    Camera.tiles({ start: 16, end: 16 }, 16),
    Camera.tiles({ start: 20, end: 10 }, 16),
    Camera.tiles({ start: 0, end: 10 }, 0),
) {
    (Ok(t), Ok(empty_t), Err(InvalidSpan), Err(ZeroTile)) =>
        t.start == 1 and t.end == 4 and empty_t.start == 1 and empty_t.end == 1
    _ => Bool.False
}

expect match (
    Camera.clip({ start: 10, end: 50 }, { start: 0, end: 25 }),
    Camera.clip({ start: 10, end: 50 }, { start: 50, end: 80 }),
    Camera.to_local({ start: 10, end: 50 }, 35),
    Camera.from_local({ start: 10, end: 50 }, 25),
) {
    (Ok(c), Err(Invisible), Ok(25), Ok(35)) => c.start == 10 and c.end == 25
    _ => Bool.False
}

# Camera.pad, Camera.shift, Camera.union, and overflow-safe center.
expect {
    padded = Camera.pad({ start: 10, end: 20 }, 5, 100)
    sh_left = Camera.shift({ start: 10, end: 20 }, -20, 100)
    sh_right = Camera.shift({ start: 90, end: 100 }, 20, 100)
    merged = Camera.union({ start: 5, end: 12 }, { start: 20, end: 30 })
    padded.start == 5
        and padded.end == 25
        and sh_left.start == 0
        and sh_left.end == 10
        and sh_right.start == 90
        and sh_right.end == 100
        and merged.start == 5
        and merged.end == 30
        and Camera.center({ start: 18446744073709551605, end: 18446744073709551615 }) == 18446744073709551610
}

# SpringEase: fixed-point easing curves, negative interpolation, stepping, and settle epsilon.
expect SpringEase.ease_in_quad(250) == 62
    and SpringEase.ease_out_quad(250) == 438
    and SpringEase.ease_in_out_quad(250) == 125
    and SpringEase.ease_in_out_quad(750) == 875
    and SpringEase.smoothstep(250) == 156
    and SpringEase.lerp_i64(-200, 200, 250) == -100
    and SpringEase.step_towards(-10, -25, 8) == -18
    and SpringEase.step_towards(-18, -25, 10) == -25
    and SpringEase.is_settled(-18, -20, 2)
    and !SpringEase.is_settled(-17, -20, 2)
