import color.Contrast

ColorBoundary1629z := {}.{}

grey : U8 -> Contrast.Color
grey = |level| { r: level, g: level, b: level }

# Luminance and contrast symmetry at extrema and mid-grey boundaries.
expect Contrast.luminance_scaled(grey(0)) == 0
    and Contrast.luminance_scaled(grey(255)) == 100000000000000

expect {
    fwd = Contrast.evaluate(grey(118), grey(255))
    rev = Contrast.evaluate(grey(255), grey(118))
    self_dark = Contrast.evaluate(grey(0), grey(0))
    self_light = Contrast.evaluate(grey(255), grey(255))
    fwd.ratio_hundredths == rev.ratio_hundredths
        and fwd.aa_normal and !fwd.aaa_normal
        and self_dark.ratio_hundredths == 100 and !self_dark.aa_large
        and self_light.ratio_hundredths == 100 and !self_light.aa_large
}

# Hex formatting and parsing round-trip plus malformed rejection.
expect Contrast.to_hex({ r: 0, g: 15, b: 255 }) == "#000fff"
    and Contrast.to_hex({ r: 255, g: 255, b: 255 }) == "#ffffff"

expect match (
    Contrast.from_hex("#000fff"),
    Contrast.from_hex("000FFF"),
    Contrast.from_hex("#12345"),
    Contrast.from_hex("#1234567"),
    Contrast.from_hex("#zzzzzz"),
) {
    (Ok(lower), Ok(upper), Err(InvalidHex), Err(InvalidHex), Err(InvalidHex)) =>
        lower.r == 0 and lower.g == 15 and lower.b == 255
            and upper.r == 0 and upper.g == 15 and upper.b == 255
    _ => Bool.False
}

# Candidate and surface cap enforcement for first_meeting / first_meeting_all / best_meeting.
expect match (
    Contrast.first_meeting(grey(255), List.repeat(grey(118), 64), Contrast.Target.AaNormal),
    Contrast.first_meeting(grey(255), List.repeat(grey(118), 65), Contrast.Target.AaNormal),
    Contrast.first_meeting_all([], [grey(0)], Contrast.Target.AaNormal),
    Contrast.first_meeting_all(List.repeat(grey(255), 17), [grey(0)], Contrast.Target.AaNormal),
    Contrast.first_meeting_all([grey(0), grey(255)], List.repeat(grey(118), 65), Contrast.Target.AaNormal),
    Contrast.highest_contrast(grey(0), [grey(64), grey(192), grey(255)]),
    Contrast.best_meeting(grey(0), [grey(64), grey(192)], Contrast.Target.AaaNormal),
) {
    (
        Ok(Contrast.Selection.Chosen(at_cap)),
        Err(Contrast.PaletteFailure.TooManyCandidates),
        Err(Contrast.SurfacePaletteFailure.EmptyBackgrounds),
        Err(Contrast.SurfacePaletteFailure.TooManyBackgrounds),
        Err(Contrast.SurfacePaletteFailure.TooManyCandidates),
        Ok(Contrast.Selection.Chosen(best_any)),
        Ok(Contrast.Selection.Chosen(best_aaa)),
    ) => at_cap.r == 118 and best_any.r == 255 and best_aaa.r == 192
    _ => Bool.False
}

# Ratio string formatting at exact extrema.
expect Contrast.ratio_str(Contrast.evaluate(grey(0), grey(255))) == "21.00:1"
    and Contrast.ratio_str(Contrast.evaluate(grey(0), grey(0))) == "1.00:1"
