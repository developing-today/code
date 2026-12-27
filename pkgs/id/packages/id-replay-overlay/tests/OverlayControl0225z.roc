import replay.Overlay

OverlayControl0225z := {}.{}

# Playback control toggle, speed clamping, seek_clamped, reset_playhead, and progress_permille.
expect {
    c0 = Overlay.control_init
    c_play = Overlay.play(c0)
    c_pause = Overlay.pause(c_play)
    c_toggled = Overlay.toggle_play(c_pause)
    c_low = Overlay.set_speed_x100(c0, 0)
    c_high = Overlay.set_speed_x100(c0, 999999)
    c_mid = Overlay.set_speed_x100(c0, 200)
    c_loop = Overlay.set_loop(c0, Bool.True)

    c_seek_hi = Overlay.seek_clamped(c0, 500, 100)
    c_seek_mid = Overlay.seek(c0, 50)
    c_reset = Overlay.reset_playhead(c_seek_hi)

    c_play.playing and
        !c_pause.playing and
        c_toggled.playing and
        c_low.speed_x100 == Overlay.min_speed_x100 and
        c_high.speed_x100 == Overlay.max_speed_x100 and
        c_mid.speed_x100 == 200 and
        c_loop.loop and
        Overlay.playhead_tick(c_seek_hi) == 100 and
        Overlay.is_at_end(c_seek_hi, 100) and
        Overlay.progress_permille(c_seek_hi, 100) == 1000 and
        Overlay.progress_permille(c_seek_mid, 100) == 500 and
        Overlay.playhead_tick(c_reset) == 0 and
        Overlay.progress_permille(c_reset, 100) == 0
}

# Bounded timeline capacity, cleared/failed counts, filtering, and clear_attempts.
expect {
    win_attempt : Overlay.Attempt
    win_attempt = {
        attempt_id: "w1",
        player_id: "alice",
        label: "Win",
        seed: 1,
        frames: [
            { tick: 0, x: 0, y: 0, state: "start" },
            { tick: 40, x: 100, y: 0, state: "goal" },
        ],
        outcome: Cleared,
    }

    fail_attempt : Overlay.Attempt
    fail_attempt = {
        attempt_id: "f1",
        player_id: "bob",
        label: "Fail",
        seed: 2,
        frames: [
            { tick: 0, x: 0, y: 0, state: "start" },
            { tick: 20, x: 50, y: 0, state: "hit" },
        ],
        outcome: Failed({ tick: 20, x: 50, y: 0, cause: "laser" }),
    }

    tl0 = Overlay.empty_with_cap(4)
    tl1 = Overlay.add_attempt(tl0, win_attempt)
    tl2 = Overlay.add_attempt(tl1, fail_attempt)
    winners = Overlay.filter_attempts(tl2, WinnersOnly)
    failures = Overlay.filter_attempts(tl2, FailuresOnly)
    last_one = Overlay.filter_attempts(tl2, LastN(1))
    cleared = Overlay.clear_attempts(tl2)

    Overlay.is_empty(tl0) and
        Overlay.attempt_count(tl2) == 2 and
        Overlay.cleared_count(tl2) == 1 and
        Overlay.failed_count(tl2) == 1 and
        Overlay.duration_ticks(tl2) == 40 and
        Overlay.attempt_count(winners) == 1 and
        Overlay.attempt_count(failures) == 1 and
        Overlay.attempt_count(last_one) == 1 and
        Overlay.is_empty(cleared) and
        Overlay.attempt_count(cleared) == 0
}
