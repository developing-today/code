import color.Contrast

## Public package regression tests for `color.Contrast` helpers and multi-surface filtering.
ContrastSurface0526z := {}.{}

same_rgb : Contrast.Color, Contrast.Color -> Bool
same_rgb = |a, b| a.r == b.r and a.g == b.g and a.b == b.b

# Standard black/white constants, light/dark polarity, inversion, and best text color selection.
expect Contrast.is_dark(Contrast.black)
    and !Contrast.is_light(Contrast.black)
    and Contrast.is_light(Contrast.white)
    and !Contrast.is_dark(Contrast.white)
    and same_rgb(Contrast.invert(Contrast.black), Contrast.white)
    and same_rgb(Contrast.invert(Contrast.white), Contrast.black)
    and same_rgb(Contrast.best_text_color(Contrast.black), Contrast.white)
    and same_rgb(Contrast.best_text_color(Contrast.white), Contrast.black)

# Invert involution and uppercase hex formatting / validity checks.
expect {
    accent = Contrast.rgb(18, 52, 171)
    same_rgb(Contrast.invert(Contrast.invert(accent)), accent)
        and Contrast.to_hex(accent) == "#1234ab"
        and Contrast.to_hex_upper(accent) == "#1234AB"
        and Contrast.is_valid_hex("#1234ab")
        and Contrast.is_valid_hex("1234AB")
        and !Contrast.is_valid_hex("#12345")
        and !Contrast.is_valid_hex("#12345g")
}

# Black/white is 21:1. The report rounds to hundredths and ranking uses five decimal places.
expect Contrast.highest_target(Contrast.black, Contrast.white) == AaaNormal
    and Contrast.highest_target(Contrast.black, Contrast.black) == None
    and Contrast.evaluate(Contrast.black, Contrast.white).ratio_hundredths == 2100
    and Contrast.contrast_score(Contrast.black, Contrast.white) == 2_100_000
    and Contrast.evaluate(Contrast.white, Contrast.white).ratio_hundredths == 100
    and Contrast.contrast_score(Contrast.white, Contrast.white) == 100_000
    and Contrast.meets_target(Contrast.black, Contrast.white, Contrast.Target.AaaNormal)
    and !Contrast.meets_target(Contrast.grayscale(120), Contrast.grayscale(120), Contrast.Target.AaLarge)

# Multi-surface filtering: meets_all, all_meeting, count_meeting, and best_contrast.
expect {
    bg = Contrast.white
    palette = [Contrast.black, Contrast.grayscale(64), Contrast.grayscale(220), Contrast.white]
    meets_both = Contrast.meets_all(Contrast.black, [Contrast.white, Contrast.grayscale(220)], Contrast.Target.AaNormal)
    fails_dark = !Contrast.meets_all(Contrast.black, [Contrast.white, Contrast.black], Contrast.Target.AaLarge)
    match (
        Contrast.all_meeting(bg, palette, Contrast.Target.AaaNormal),
        Contrast.count_meeting(bg, palette, Contrast.Target.AaaNormal),
        Contrast.best_contrast(bg, palette),
    ) {
        (Ok(matched), Ok(count), Ok(Contrast.Selection.Chosen(best))) =>
            meets_both and fails_dark
                and List.len(matched) == count
                and count >= 2
                and same_rgb(best, Contrast.black)
        _ => Bool.False
    }
}
