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
