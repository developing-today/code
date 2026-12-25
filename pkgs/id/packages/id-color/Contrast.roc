## Opaque sRGB contrast using the existing color utility's integer lookup table.
Contrast := {}.{
    Color := { r : U8, g : U8, b : U8 }.{}
    Report := {
        ratio_hundredths : U64,
        aa_normal : Bool,
        aa_large : Bool,
        aaa_normal : Bool,
        aaa_large : Bool,
    }.{}

    ## Relative luminance times 10^14, using the app's rounded sRGB table.
    luminance_scaled : Color -> U64
    luminance_scaled = |c| 2126 * channel(c.r) + 7152 * channel(c.g) + 722 * channel(c.b)

    ## Display ratio rounds to hundredths. Pass/fail uses the unrounded
    ## table ratio; a rounded ratio must not be reused to decide thresholds.
    evaluate : Color, Color -> Report
    evaluate = |foreground, background| {
        front = luminance_scaled(foreground) + 5000000000000
        back = luminance_scaled(background) + 5000000000000
        (hi, lo) = if front >= back { (front, back) } else { (back, front) }
        four_and_half = hi * 2 >= lo * 9
        {
            ratio_hundredths: (hi * 1000 / lo + 5) / 10,
            aa_normal: four_and_half,
            aa_large: hi >= lo * 3,
            aaa_normal: hi >= lo * 7,
            aaa_large: four_and_half,
        }
    }

    ## True when black text achieves higher contrast against `c` than white text.
    ## Exact WCAG midpoint on the 10^14 luminance scale: sqrt(0.0525) - 0.05.
    is_light : Color -> Bool
    is_light = |c| luminance_scaled(c) >= 17912878474780

    ## Choose black or white foreground text for maximum contrast on `background`.
    best_text_color : Color -> Color
    best_text_color = |background| if is_light(background) {
        { r: 0, g: 0, b: 0 }
    } else {
        { r: 255, g: 255, b: 255 }
    }

    ## Convenience predicate for WCAG AA contrast (3:1 large text, 4.5:1 normal).
    meets_aa : Color, Color, Bool -> Bool
    meets_aa = |foreground, background, large_text| {
        report = evaluate(foreground, background)
        if large_text { report.aa_large } else { report.aa_normal }
    }

    ## Convenience predicate for WCAG AAA contrast (4.5:1 large text, 7:1 normal).
    meets_aaa : Color, Color, Bool -> Bool
    meets_aaa = |foreground, background, large_text| {
        report = evaluate(foreground, background)
        if large_text { report.aaa_large } else { report.aaa_normal }
    }

    Target := [AaNormal, AaLarge, AaaNormal, AaaLarge].{}
    Selection := [NoMatch, Chosen(Color)].{}
    PaletteFailure := [TooManyCandidates].{}

    ## Pick in preference order, with no fallback outside the supplied palette.
    ## Empty palettes return NoMatch; at most 64 opaque colors are accepted.
    first_meeting : Color, List(Color), Target -> Try(Selection, PaletteFailure)
    first_meeting = |background, candidates, target| {
        if List.len(candidates) > 64 { Err(PaletteFailure.TooManyCandidates) }
        else {
            Ok(List.fold(candidates, Selection.NoMatch, |selected, front| match selected {
                Selection.Chosen(_) => selected
                Selection.NoMatch => {
                    if meets_target(front, background, target) { Selection.Chosen(front) } else { Selection.NoMatch }
                }
            }))
        }
    }

    SurfacePaletteFailure := [EmptyBackgrounds, TooManyBackgrounds, TooManyCandidates].{}

    ## Pick the first preferred foreground that passes on every background.
    ## Accept 1–16 backgrounds and up to 64 preferred foregrounds.
    first_meeting_all : List(Color), List(Color), Target -> Try(Selection, SurfacePaletteFailure)
    first_meeting_all = |backgrounds, candidates, target| {
        if List.is_empty(backgrounds) { Err(SurfacePaletteFailure.EmptyBackgrounds) }
        else if List.len(backgrounds) > 16 { Err(SurfacePaletteFailure.TooManyBackgrounds) }
        else if List.len(candidates) > 64 { Err(SurfacePaletteFailure.TooManyCandidates) }
        else {
            Ok(List.fold(candidates, Selection.NoMatch, |selected, front| match selected {
                Selection.Chosen(_) => selected
                Selection.NoMatch =>
                    if List.all(backgrounds, |back| meets_target(front, back, target)) {
                        Selection.Chosen(front)
                    } else { Selection.NoMatch }
            }))
        }
    }

    ## Pick the candidate with the highest WCAG contrast against `background`.
    ## Ties keep the earliest candidate; empty palettes return NoMatch.
    ## At most 64 opaque colors are accepted.
    highest_contrast : Color, List(Color) -> Try(Selection, PaletteFailure)
    highest_contrast = |background, candidates| {
        if List.len(candidates) > 64 {
            Err(PaletteFailure.TooManyCandidates)
        } else {
            best = List.fold(candidates, { chosen: Selection.NoMatch, score: 0.U64 }, |acc, front| {
                score = contrast_score(front, background)
                match acc.chosen {
                    Selection.NoMatch => { chosen: Selection.Chosen(front), score }
                    Selection.Chosen(_) => if score > acc.score {
                        { chosen: Selection.Chosen(front), score }
                    } else {
                        acc
                    }
                }
            })
            Ok(best.chosen)
        }
    }

    ## Pick the highest-contrast candidate that also meets `target` on `background`.
    ## Uses exact unrounded threshold checks; ties keep the earliest candidate.
    ## Empty or non-qualifying palettes return NoMatch; at most 64 candidates accepted.
    best_meeting : Color, List(Color), Target -> Try(Selection, PaletteFailure)
    best_meeting = |background, candidates, target| {
        if List.len(candidates) > 64 {
            Err(PaletteFailure.TooManyCandidates)
        } else {
            best = List.fold(candidates, { chosen: Selection.NoMatch, score: 0.U64 }, |acc, front| {
                if !meets_target(front, background, target) {
                    acc
                } else {
                    score = contrast_score(front, background)
                    match acc.chosen {
                        Selection.NoMatch => { chosen: Selection.Chosen(front), score }
                        Selection.Chosen(_) => if score > acc.score {
                            { chosen: Selection.Chosen(front), score }
                        } else {
                            acc
                        }
                    }
                }
            })
            Ok(best.chosen)
        }
    }

    contrast_score : Color, Color -> U64
    contrast_score = |foreground, background| {
        front = luminance_scaled(foreground) + 5000000000000
        back = luminance_scaled(background) + 5000000000000
        (hi, lo) = if front >= back { (front, back) } else { (back, front) }
        (hi * 100000) / lo
    }

    meets_target : Color, Color, Target -> Bool
    meets_target = |foreground, background, target| {
        report = evaluate(foreground, background)
        match target {
            Target.AaNormal => report.aa_normal
            Target.AaLarge => report.aa_large
            Target.AaaNormal => report.aaa_normal
            Target.AaaLarge => report.aaa_large
        }
    }

    ## Format a report's rounded contrast ratio as `"R.CC:1"` (e.g. `"4.48:1"`).
    ratio_str : Report -> Str
    ratio_str = |report| {
        whole = report.ratio_hundredths / 100
        frac = report.ratio_hundredths % 100
        frac_str = if frac < 10 {
            Str.concat("0", U64.to_str(frac))
        } else {
            U64.to_str(frac)
        }
        Str.join_with([U64.to_str(whole), ".", frac_str, ":1"], "")
    }

    ## Format an opaque sRGB color as lowercase `"#rrggbb"`.
    to_hex : Color -> Str
    to_hex = |c| Str.from_utf8_lossy([
        35,
        hex_digit(U8.shr_zf_wrap(c.r, 4)),
        hex_digit(U8.bitwise_and(c.r, 15)),
        hex_digit(U8.shr_zf_wrap(c.g, 4)),
        hex_digit(U8.bitwise_and(c.g, 15)),
        hex_digit(U8.shr_zf_wrap(c.b, 4)),
        hex_digit(U8.bitwise_and(c.b, 15)),
    ])

    ## Parse a 6-digit hex color (`"#rrggbb"` or `"rrggbb"`, case-insensitive).
    from_hex : Str -> Try(Color, [InvalidHex])
    from_hex = |text| {
        raw = Str.to_utf8(text)
        digits = if List.len(raw) == 7 and (List.get(raw, 0) ?? 0) == 35 {
            List.drop_first(raw, 1)
        } else {
            raw
        }
        if List.len(digits) != 6 {
            Err(InvalidHex)
        } else {
            match (
                parse_hex_byte(digits, 0),
                parse_hex_byte(digits, 2),
                parse_hex_byte(digits, 4),
            ) {
                (Ok(r), Ok(g), Ok(b)) => Ok({ r, g, b })
                _ => Err(InvalidHex)
            }
        }
    }

    ## Opaque black (`#000000`).
    black : Color
    black = { r: 0, g: 0, b: 0 }

    ## Opaque white (`#ffffff`).
    white : Color
    white = { r: 255, g: 255, b: 255 }

    ## Construct an opaque sRGB color from 8-bit channel values.
    rgb : U8, U8, U8 -> Color
    rgb = |r, g, b| { r, g, b }

    ## Complement of `is_light`: true when white text contrasts better than black.
    is_dark : Color -> Bool
    is_dark = |c| !is_light(c)

    ## Check whether an evaluated report satisfies a named WCAG `Target`.
    ## (`meets_target` takes the two colours instead.)
    report_meets_target : Report, Target -> Bool
    report_meets_target = |report, target| match target {
        Target.AaNormal => report.aa_normal
        Target.AaLarge => report.aa_large
        Target.AaaNormal => report.aaa_normal
        Target.AaaLarge => report.aaa_large
    }

    ## Pick the candidate with the highest contrast ratio against `background`,
    ## preserving preference order on ties. Enforces the 64-candidate palette cap.
    best_contrast : Color, List(Color) -> Try(Selection, PaletteFailure)
    best_contrast = |background, candidates| {
        if List.len(candidates) > 64 {
            Err(PaletteFailure.TooManyCandidates)
        } else {
            best = List.fold(candidates, { chosen: Selection.NoMatch, ratio: 0.U64 }, |acc, front| {
                ratio = evaluate(front, background).ratio_hundredths
                match acc.chosen {
                    Selection.NoMatch => { chosen: Selection.Chosen(front), ratio }
                    Selection.Chosen(_) => if ratio > acc.ratio { { chosen: Selection.Chosen(front), ratio } } else { acc }
                }
            })
            Ok(best.chosen)
        }
    }

    ## Channel-wise sRGB complement (`255 - channel`).
    invert : Color -> Color
    invert = |c| { r: 255 - c.r, g: 255 - c.g, b: 255 - c.b }

    ## Format an opaque sRGB color as uppercase `"#RRGGBB"`.
    to_hex_upper : Color -> Str
    to_hex_upper = |c| Str.from_utf8_lossy([
        35,
        hex_digit_upper(U8.shr_zf_wrap(c.r, 4)),
        hex_digit_upper(U8.bitwise_and(c.r, 15)),
        hex_digit_upper(U8.shr_zf_wrap(c.g, 4)),
        hex_digit_upper(U8.bitwise_and(c.g, 15)),
        hex_digit_upper(U8.shr_zf_wrap(c.b, 4)),
        hex_digit_upper(U8.bitwise_and(c.b, 15)),
    ])

    ## True when `foreground` satisfies `target` against every background in `backgrounds`.
    meets_all : Color, List(Color), Target -> Bool
    meets_all = |foreground, backgrounds, target|
        List.all(backgrounds, |back| meets_target(foreground, back, target))

    ## Filter up to 64 candidate foregrounds against `background` for `target`,
    ## preserving caller preference order.
    all_meeting : Color, List(Color), Target -> Try(List(Color), PaletteFailure)
    all_meeting = |background, candidates, target| {
        if List.len(candidates) > 64 {
            Err(PaletteFailure.TooManyCandidates)
        } else {
            Ok(List.keep_if(candidates, |front| meets_target(front, background, target)))
        }
    }

    ## Construct an opaque neutral grayscale color (`r = g = b = level`).
    grayscale : U8 -> Color
    grayscale = |level| { r: level, g: level, b: level }

    ## True when `text` is a valid 6-digit hex color (`"#rrggbb"` or `"rrggbb"`).
    is_valid_hex : Str -> Bool
    is_valid_hex = |text| match from_hex(text) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## Strongest WCAG contrast tier satisfied by `(foreground, background)`.
    highest_target : Color, Color -> [None, AaLarge, AaNormal, AaaNormal]
    highest_target = |foreground, background| {
        report = evaluate(foreground, background)
        if report.aaa_normal {
            AaaNormal
        } else if report.aa_normal {
            AaNormal
        } else if report.aa_large {
            AaLarge
        } else {
            None
        }
    }

    ## Count how many of up to 64 candidate foregrounds meet `target` on `background`.
    count_meeting : Color, List(Color), Target -> Try(U64, PaletteFailure)
    count_meeting = |background, candidates, target| match all_meeting(background, candidates, target) {
        Ok(matches) => Ok(List.len(matches))
        Err(reason) => Err(reason)
    }
}

hex_digit : U8 -> U8
hex_digit = |n| if n < 10 { 48 + n } else { 87 + n }

hex_digit_upper : U8 -> U8
hex_digit_upper = |n| if n < 10 { 48 + n } else { 55 + n }

parse_nibble : U8 -> Try(U8, [InvalidHex])
parse_nibble = |b| if b >= 48 and b <= 57 {
    Ok(b - 48)
} else if b >= 97 and b <= 102 {
    Ok(b - 87)
} else if b >= 65 and b <= 70 {
    Ok(b - 55)
} else {
    Err(InvalidHex)
}

parse_hex_byte : List(U8), U64 -> Try(U8, [InvalidHex])
parse_hex_byte = |bytes, offset| {
    hi_b = List.get(bytes, offset) ?? 0
    lo_b = List.get(bytes, offset + 1) ?? 0
    match (parse_nibble(hi_b), parse_nibble(lo_b)) {
        (Ok(hi), Ok(lo)) => Ok(hi * 16 + lo)
        _ => Err(InvalidHex)
    }
}

channel : U8 -> U64
channel = |value| List.get(linear, U8.to_u64(value)) ?? 0

linear : List(U64)
linear = [
    0, 3035270, 6070540, 9105810, 12141079, 15176349, 18211619, 21246889,
    24282159, 27317429, 30352698, 33465358, 36765073, 40247170, 43914420, 47769535,
    51815167, 56053916, 60488330, 65120908, 69954102, 74990320, 80231930, 85681256,
    91340587, 97212173, 103298230, 109600940, 116122452, 122864884, 129830323, 137020830,
    144438436, 152085144, 159962934, 168073758, 176419545, 185002201, 193823610, 202885631,
    212190104, 221738848, 231533662, 241576324, 251868596, 262412219, 273208916, 284260395,
    295568344, 307134437, 318960331, 331047666, 343398068, 356013149, 368894504, 382043716,
    395462353, 409151969, 423114106, 437350293, 451862044, 466650863, 481718242, 497065660,
    512694584, 528606470, 544802764, 561284900, 578054302, 595112382, 612460542, 630100177,
    648032667, 666259386, 684781698, 703600957, 722718507, 742135684, 761853815, 781874218,
    802198203, 822827071, 843762115, 865004620, 886555863, 908417112, 930589628, 953074666,
    975873471, 998987282, 1022417331, 1046164841, 1070231030, 1094617108, 1119324278, 1144353738,
    1169706678, 1195384280, 1221387722, 1247718176, 1274376804, 1301364767, 1328683216, 1356333297,
    1384316150, 1412632911, 1441284709, 1470272665, 1499597898, 1529261520, 1559264637, 1589608351,
    1620293756, 1651321945, 1682694002, 1714411007, 1746474037, 1778884160, 1811642442, 1844749945,
    1878207723, 1912016827, 1946178304, 1980693196, 2015562538, 2050787364, 2086368701, 2122307574,
    2158605001, 2195261997, 2232279573, 2269658735, 2307400485, 2345505822, 2383975738, 2422811225,
    2462013267, 2501582847, 2541520943, 2581828529, 2622506575, 2663556048, 2704977910, 2746773121,
    2788942635, 2831487404, 2874408377, 2917706498, 2961382708, 3005437944, 3049873141, 3094689228,
    3139887134, 3185467781, 3231432091, 3277780981, 3324515363, 3371636150, 3419144249, 3467040564,
    3515325995, 3564001441, 3613067798, 3662525956, 3712376805, 3762621230, 3813260114, 3864294338,
    3915724777, 3967552307, 4019777798, 4072402119, 4125426135, 4178850708, 4232676700, 4286904966,
    4341536362, 4396571738, 4452011945, 4507857828, 4564110232, 4620769997, 4677837961, 4735314961,
    4793201831, 4851499401, 4910208498, 4969329951, 5028864580, 5088813209, 5149176654, 5209955732,
    5271151257, 5332764040, 5394794890, 5457244614, 5520114015, 5583403896, 5647115057, 5711248295,
    5775804404, 5840784179, 5906188409, 5972017884, 6038273389, 6104955708, 6172065624, 6239603917,
    6307571363, 6375968740, 6444796820, 6514056374, 6583748173, 6653872983, 6724431570, 6795424696,
    6866853124, 6938717613, 7011018919, 7083757799, 7156935005, 7230551289, 7304607401, 7379104088,
    7454042095, 7529422168, 7605245047, 7681511472, 7758222183, 7835377915, 7912979403, 7991027380,
    8069522577, 8148465722, 8227857544, 8307698768, 8387990117, 8468732315, 8549926081, 8631572135,
    8713671192, 8796223969, 8879231179, 8962693534, 9046611744, 9130986518, 9215818563, 9301108584,
    9386857285, 9473065367, 9559733532, 9646862479, 9734452904, 9822505503, 9911020971, 10000000000,
]

expect Contrast.to_hex(Contrast.black) == "#000000"
expect Contrast.to_hex(Contrast.white) == "#ffffff"
expect Contrast.is_dark(Contrast.black) == Bool.True
expect Contrast.is_dark(Contrast.white) == Bool.False
expect Contrast.report_meets_target(Contrast.evaluate(Contrast.black, Contrast.white), Contrast.Target.AaaNormal) == Bool.True
expect Contrast.meets_target(Contrast.black, Contrast.white, Contrast.Target.AaaNormal) == Bool.True
expect Contrast.ratio_str(Contrast.evaluate(Contrast.black, Contrast.white)) == "21.00:1"
expect match Contrast.best_contrast(Contrast.white, [Contrast.rgb(128, 128, 128), Contrast.black, Contrast.white]) {
    Ok(Contrast.Selection.Chosen(c)) => Contrast.to_hex(c) == "#000000"
    _ => Bool.False
}
expect match Contrast.best_contrast(Contrast.white, []) {
    Ok(Contrast.Selection.NoMatch) => Bool.True
    _ => Bool.False
}
expect Contrast.to_hex(Contrast.invert(Contrast.black)) == "#ffffff"
expect Contrast.to_hex(Contrast.invert(Contrast.white)) == "#000000"
expect Contrast.to_hex_upper(Contrast.rgb(10, 188, 239)) == "#0ABCEF"
expect Contrast.meets_all(Contrast.black, [Contrast.white, Contrast.rgb(240, 240, 240)], Contrast.Target.AaaNormal) == Bool.True
expect Contrast.meets_all(Contrast.black, [Contrast.white, Contrast.black], Contrast.Target.AaLarge) == Bool.False
expect match Contrast.all_meeting(Contrast.white, [Contrast.white, Contrast.black, Contrast.rgb(18, 18, 18)], Contrast.Target.AaaNormal) {
    Ok(matches) => List.len(matches) == 2
    Err(_) => Bool.False
}
expect match Contrast.all_meeting(Contrast.white, List.repeat(Contrast.black, 65), Contrast.Target.AaNormal) {
    Err(Contrast.PaletteFailure.TooManyCandidates) => Bool.True
    _ => Bool.False
}
expect Contrast.to_hex(Contrast.grayscale(128)) == "#808080"
expect Contrast.is_valid_hex("#0aBcEf") == Bool.True
expect Contrast.is_valid_hex("123456") == Bool.True
expect Contrast.is_valid_hex("#12345") == Bool.False
expect Contrast.is_valid_hex("#gggggg") == Bool.False
expect Contrast.highest_target(Contrast.black, Contrast.white) == AaaNormal
expect Contrast.highest_target(Contrast.white, Contrast.white) == None
expect Contrast.highest_target(Contrast.grayscale(118), Contrast.white) == AaNormal
expect Contrast.highest_target(Contrast.grayscale(148), Contrast.white) == AaLarge
expect match Contrast.count_meeting(Contrast.white, [Contrast.white, Contrast.black, Contrast.grayscale(18)], Contrast.Target.AaaNormal) {
    Ok(n) => n == 2
    Err(_) => Bool.False
}
expect match Contrast.count_meeting(Contrast.white, List.repeat(Contrast.black, 65), Contrast.Target.AaNormal) {
    Err(Contrast.PaletteFailure.TooManyCandidates) => Bool.True
    _ => Bool.False
}
