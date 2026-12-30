import color.PaletteScale
import color.Contrast

Consumer := {}.{}

grey : U8 -> Contrast.Color
grey = |level| { r: level, g: level, b: level }

expect Contrast.luminance_scaled(grey(0)) == 0 and Contrast.luminance_scaled(grey(255)) == 100000000000000
expect Contrast.luminance_scaled({ r: 255, g: 0, b: 0 }) == 21260000000000
    and Contrast.luminance_scaled({ r: 0, g: 255, b: 0 }) == 71520000000000
    and Contrast.luminance_scaled({ r: 0, g: 0, b: 255 }) == 7220000000000

expect {
    black_on_white = Contrast.evaluate(grey(0), grey(255))
    white_on_black = Contrast.evaluate(grey(255), grey(0))
    same = Contrast.evaluate(grey(128), grey(128))
    black_on_white.ratio_hundredths == 2100 and white_on_black.ratio_hundredths == 2100
        and white_on_black.aa_normal and white_on_black.aa_large
        and white_on_black.aaa_normal and white_on_black.aaa_large
        and black_on_white.aa_normal and black_on_white.aa_large
        and black_on_white.aaa_normal and black_on_white.aaa_large
        and same.ratio_hundredths == 100 and !same.aa_large
}

expect {
    lighter = Contrast.evaluate(grey(119), grey(255))
    darker = Contrast.evaluate(grey(118), grey(255))
    lighter.ratio_hundredths == 448 and !lighter.aa_normal and lighter.aa_large
        and !lighter.aaa_large and darker.aa_normal and darker.aaa_large and !darker.aaa_normal
}

expect !Contrast.is_light(grey(0))
    and Contrast.is_light(grey(255))
    and Contrast.is_light({ r: 255, g: 0, b: 0 })
    and !Contrast.is_light({ r: 0, g: 0, b: 255 })

expect {
    dark_bg = Contrast.best_text_color(grey(0))
    light_bg = Contrast.best_text_color(grey(255))
    dark_bg.r == 255 and dark_bg.g == 255 and dark_bg.b == 255
        and light_bg.r == 0 and light_bg.g == 0 and light_bg.b == 0
}

expect Contrast.meets_aa(grey(118), grey(255), Bool.False)
    and !Contrast.meets_aa(grey(119), grey(255), Bool.False)
    and Contrast.meets_aa(grey(119), grey(255), Bool.True)
    and !Contrast.meets_aaa(grey(118), grey(255), Bool.False)
    and Contrast.meets_aaa(grey(118), grey(255), Bool.True)

expect Contrast.ratio_str(Contrast.evaluate(grey(0), grey(255))) == "21.00:1"
    and Contrast.ratio_str(Contrast.evaluate(grey(119), grey(255))) == "4.48:1"
    and Contrast.ratio_str(Contrast.evaluate(grey(128), grey(128))) == "1.00:1"

expect Contrast.to_hex({ r: 0, g: 0, b: 0 }) == "#000000"
    and Contrast.to_hex({ r: 255, g: 16, b: 128 }) == "#ff1080"

expect match (
    Contrast.from_hex("#ff1080"),
    Contrast.from_hex("FF1080"),
    Contrast.from_hex("#000"),
    Contrast.from_hex("#gggggg"),
) {
    (Ok(a), Ok(b), Err(InvalidHex), Err(InvalidHex)) =>
        a.r == 255 and a.g == 16 and a.b == 128
            and b.r == 255 and b.g == 16 and b.b == 128
    _ => Bool.False
}

# Compare the selected foreground to both candidates' reports without using
# the helper's hard-coded light/dark luminance cutoff as the oracle.
expect {
    levels = [0.U8, 17, 34, 51, 68, 85, 102, 119, 136, 153, 170, 187, 204, 221, 238, 255]
    List.all(levels, |r| List.all(levels, |g| List.all(levels, |b| {
        bg : Contrast.Color
        bg = { r, g, b }
        pick = Contrast.best_text_color(bg)
        picked = Contrast.evaluate(pick, bg)
        dark = Contrast.evaluate(grey(0), bg)
        bright = Contrast.evaluate(grey(255), bg)
        pick.r == pick.g and pick.g == pick.b and (pick.r == 0 or pick.r == 255)
            and picked.ratio_hundredths >= dark.ratio_hundredths
            and picked.ratio_hundredths >= bright.ratio_hundredths and picked.aa_normal
    })))
}

expect {
    dark_text = Contrast.best_text_color(grey(118))
    light_text = Contrast.best_text_color(grey(117))
    dark = Contrast.evaluate(dark_text, grey(118))
    light = Contrast.evaluate(light_text, grey(117))
    dark_text.r == 0 and light_text.r == 255 and dark.aa_normal and light.aa_normal
}

expect {
    candidates = [grey(119), grey(118), grey(0)]
    match (
        Contrast.first_meeting(grey(255), candidates, Contrast.Target.AaLarge),
        Contrast.first_meeting(grey(255), candidates, Contrast.Target.AaNormal),
        Contrast.first_meeting(grey(255), candidates, Contrast.Target.AaaLarge),
        Contrast.first_meeting(grey(255), candidates, Contrast.Target.AaaNormal),
    ) {
        (Ok(Contrast.Selection.Chosen(large)), Ok(Contrast.Selection.Chosen(normal)),
         Ok(Contrast.Selection.Chosen(aaa_large)), Ok(Contrast.Selection.Chosen(aaa_normal))) =>
            large.r == 119 and normal.r == 118 and aaa_large.r == 118 and aaa_normal.r == 0
        _ => Bool.False
    }
}

expect match (
    Contrast.first_meeting(grey(255), [], Contrast.Target.AaNormal),
    Contrast.first_meeting(grey(255), List.repeat(grey(119), 64), Contrast.Target.AaNormal),
    Contrast.first_meeting(grey(255), List.repeat(grey(0), 65), Contrast.Target.AaNormal),
    Contrast.first_meeting(grey(255), List.append(List.repeat(grey(119), 63), grey(118)), Contrast.Target.AaNormal),
) {
    (Ok(Contrast.Selection.NoMatch), Ok(Contrast.Selection.NoMatch), Err(Contrast.PaletteFailure.TooManyCandidates),
        Ok(Contrast.Selection.Chosen(last))) => last.r == 118
    _ => Bool.False
}

expect {
    surfaces = [grey(0), grey(255)]
    candidate_palette = [grey(119), grey(118), grey(117), grey(0), grey(255)]
    match (
        Contrast.first_meeting_all(surfaces, candidate_palette, Contrast.Target.AaNormal),
        Contrast.first_meeting_all([grey(255), grey(0)], candidate_palette, Contrast.Target.AaNormal),
        Contrast.first_meeting_all(surfaces, candidate_palette, Contrast.Target.AaaNormal),
        Contrast.first_meeting_all(surfaces, [], Contrast.Target.AaNormal),
        Contrast.first_meeting_all([], candidate_palette, Contrast.Target.AaNormal),
        Contrast.first_meeting_all(List.repeat(grey(255), 17), candidate_palette, Contrast.Target.AaNormal),
        Contrast.first_meeting_all(surfaces, List.repeat(grey(118), 65), Contrast.Target.AaNormal),
        Contrast.first_meeting_all(List.repeat(grey(255), 16), List.repeat(grey(118), 64), Contrast.Target.AaNormal),
    ) {
        (Ok(Contrast.Selection.Chosen(front)), Ok(Contrast.Selection.Chosen(reordered)),
            Ok(Contrast.Selection.NoMatch), Ok(Contrast.Selection.NoMatch),
            Err(Contrast.SurfacePaletteFailure.EmptyBackgrounds), Err(Contrast.SurfacePaletteFailure.TooManyBackgrounds),
            Err(Contrast.SurfacePaletteFailure.TooManyCandidates), Ok(Contrast.Selection.Chosen(at_caps))) =>
            front.r == 118 and reordered.r == 118 and at_caps.r == 118
        _ => Bool.False
    }
}

expect {
    surfaces8 = [grey(0), grey(32), grey(96), grey(117), grey(118), grey(119), grey(192), grey(255)]
    candidate_sets = [
        [grey(119), grey(118), grey(117), grey(0), grey(255)],
        [grey(255), grey(0), grey(117), grey(118), grey(119)],
        [grey(50), grey(120), grey(200)],
    ]
    thresholds = [Contrast.Target.AaNormal, Contrast.Target.AaLarge, Contrast.Target.AaaNormal, Contrast.Target.AaaLarge]
    List.all(surfaces8, |surface_a| List.all(surfaces8, |surface_b|
        List.all(candidate_sets, |palette| List.all(thresholds, |standard| {
            qualified = List.keep_if(palette, |entry| match (
                Contrast.first_meeting(surface_a, [entry], standard),
                Contrast.first_meeting(surface_b, [entry], standard),
            ) {
                (Ok(Contrast.Selection.Chosen(_)), Ok(Contrast.Selection.Chosen(_))) => Bool.True
                _ => Bool.False
            })
            match (List.first(qualified), Contrast.first_meeting_all([surface_a, surface_b], palette, standard)) {
                (Ok(expected_front), Ok(Contrast.Selection.Chosen(picked_front))) =>
                    picked_front.r == expected_front.r and picked_front.g == expected_front.g and picked_front.b == expected_front.b
                (Err(_), Ok(Contrast.Selection.NoMatch)) => Bool.True
                _ => Bool.False
            }
        }))))
}

expect {
    palette = [grey(118), grey(64), grey(0), grey(200)]
    too_many = List.repeat(grey(0), 65)
    match (
        Contrast.highest_contrast(grey(255), palette),
        Contrast.highest_contrast(grey(255), []),
        Contrast.highest_contrast(grey(255), too_many),
        Contrast.best_meeting(grey(255), [grey(118), grey(64)], Contrast.Target.AaaNormal),
        Contrast.best_meeting(grey(255), [grey(118), grey(64)], Contrast.Target.AaNormal),
        Contrast.best_meeting(grey(255), [grey(200), grey(180)], Contrast.Target.AaLarge),
    ) {
        (
            Ok(Contrast.Selection.Chosen(strongest)),
            Ok(Contrast.Selection.NoMatch),
            Err(Contrast.PaletteFailure.TooManyCandidates),
            Ok(Contrast.Selection.Chosen(aaa_best)),
            Ok(Contrast.Selection.Chosen(aa_best)),
            Ok(Contrast.Selection.NoMatch),
        ) => strongest.r == 0 and aaa_best.r == 64 and aa_best.r == 64
        _ => Bool.False
    }
}

expect PaletteScale.ramp_step(PaletteScale.rgb(0, 20, 40), PaletteScale.rgb(20, 40, 60), 1, 3) == Ok({ r: 10, g: 30, b: 50 })
