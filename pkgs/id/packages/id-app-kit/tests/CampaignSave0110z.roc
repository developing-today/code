import kit.Campaign

CampaignSave0110z := {}.{}

base_model = {
    label: "calc",
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 1,
    game_hints: 0,
    game_streak: 0,
    game_status: 0,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_pick: 1,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    has_prev: Bool.False,
}

# Campaign: started, save_prev, undone, and score_text across all four statuses.
expect {
    s0 = Campaign.cleared(base_model)
    s1 = Campaign.started(s0)
    s2 = { ..Campaign.save_prev(s1), game_level: 3, game_score: 450, game_streak: 2, game_pick: 4 }
    reverted = Campaign.undone(s2)
    win = { ..s2, game_status: 2 }
    loss = { ..s2, game_status: 3 }
    s1.game_level == 1
        and s1.game_status == 1
        and !s1.has_prev
        and s2.has_prev
        and reverted.game_level == 1
        and reverted.game_score == 0
        and !reverted.has_prev
        and Campaign.score_text(s0) == "No game running. Type play to start the 8-job challenge."
        and Campaign.score_text(s2) == "Score: 450  Job: 3/8  Lives: 3  Tries: 3  Streak: 2"
        and Campaign.score_text(win) == "YOU WIN! Final score: 450. Type next to play again."
        and Campaign.score_text(loss) == "GAME OVER. Final score: 450. Type next to retry."
}

# Campaign: attach (empty, single-line, multi-line, inactive), split, valid_words, and from_words round-trip.
expect {
    inactive = Campaign.cleared(base_model)
    active = { ..Campaign.save_prev(Campaign.started(inactive)), game_level: 4, game_score: 820, game_pick: 3, game_hints: 1, game_streak: 3 }
    saved_single = Campaign.attach("mode=deg", active)
    saved_multi = Campaign.attach("line1\nline2", active)
    parts_single = Campaign.split(saved_single)
    parts_multi = Campaign.split(saved_multi)
    restored = Campaign.from_words(inactive, parts_single.game_words)
    Campaign.attach("mode=deg", inactive) == "mode=deg"
        and Campaign.attach("", active) == Campaign.text(active)
        and parts_single.base == "mode=deg"
        and parts_multi.base == "line1\nline2"
        and Campaign.valid_words(parts_single.game_words, 6)
        and !Campaign.valid_words(parts_single.game_words, 2)
        and restored.game_level == 4
        and restored.game_score == 820
        and restored.game_pick == 3
        and restored.game_hints == 1
        and restored.game_streak == 3
        and restored.prev_level == 1
        and restored.has_prev
}

# Campaign.restore: valid save restores model, corrupt campaign line yields fallback.
expect {
    inactive = Campaign.cleared(base_model)
    active = { ..Campaign.started(inactive), game_level: 2, game_score: 120 }
    saved = Campaign.attach("base", active)
    good = Campaign.restore(
        saved,
        |b| { ..inactive, label: b },
        |words| Campaign.valid_words(words, 6),
        |m, words| Campaign.from_words(m, words),
        { ..inactive, label: "fallback" },
    )
    bad = Campaign.restore(
        "base game 99 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0",
        |b| { ..inactive, label: b },
        |words| Campaign.valid_words(words, 6),
        |m, words| Campaign.from_words(m, words),
        { ..inactive, label: "fallback" },
    )
    good.label == "base"
        and good.game_level == 2
        and good.game_score == 120
        and bad.label == "fallback"
        and bad.game_status == 0
}
