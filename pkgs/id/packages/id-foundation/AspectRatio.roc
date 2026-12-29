## Pure deterministic integer aspect-ratio scaling and viewport fitting portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Preserves proportions using exact `U64` arithmetic without floating-point rounding drift.
AspectRatio := {}.{
    Size : {
        width : U64,
        height : U64,
    }

    ## Create a positive size specification (`width > 0` and `height > 0`).
    init : U64, U64 -> Try(Size, [InvalidSize])
    init = |width, height| {
        if width == 0 or height == 0 {
            Err(InvalidSize)
        } else {
            Ok({
                width: width,
                height: height,
            })
        }
    }

    ## True when width is strictly greater than height.
    is_landscape : Size -> Bool
    is_landscape = |size| size.width > size.height

    ## True when height is strictly greater than width.
    is_portrait : Size -> Bool
    is_portrait = |size| size.height > size.width

    ## True when width equals height.
    is_square : Size -> Bool
    is_square = |size| size.width == size.height

    ## Scale `size` to `target_width`, flooring height to at least `1`.
    scale_to_width : Size, U64 -> Try(Size, [InvalidTarget])
    scale_to_width = |size, target_width| {
        if target_width == 0 {
            Err(InvalidTarget)
        } else {
            scaled_h = (size.height * target_width) // size.width
            clamped_h = if scaled_h == 0 { 1 } else { scaled_h }
            Ok({
                width: target_width,
                height: clamped_h,
            })
        }
    }

    ## Scale `size` to `target_height`, flooring width to at least `1`.
    scale_to_height : Size, U64 -> Try(Size, [InvalidTarget])
    scale_to_height = |size, target_height| {
        if target_height == 0 {
            Err(InvalidTarget)
        } else {
            scaled_w = (size.width * target_height) // size.height
            clamped_w = if scaled_w == 0 { 1 } else { scaled_w }
            Ok({
                width: clamped_w,
                height: target_height,
            })
        }
    }

    ## Fit `size` inside `bounds` (contain/letterbox) while preserving aspect ratio.
    fit_within : Size, Size -> Size
    fit_within = |size, bounds| {
        if size.width * bounds.height >= bounds.width * size.height {
            scaled_h = (size.height * bounds.width) // size.width
            clamped_h = if scaled_h == 0 { 1 } else { scaled_h }
            {
                width: bounds.width,
                height: clamped_h,
            }
        } else {
            scaled_w = (size.width * bounds.height) // size.height
            clamped_w = if scaled_w == 0 { 1 } else { scaled_w }
            {
                width: clamped_w,
                height: bounds.height,
            }
        }
    }
}

expect AspectRatio.init(0, 1080) == Err(InvalidSize)
expect AspectRatio.init(1920, 0) == Err(InvalidSize)
expect {
    match AspectRatio.init(16, 9) {
        Ok(wide) => {
            AspectRatio.is_landscape(wide) == Bool.True
                and AspectRatio.is_portrait(wide) == Bool.False
                and AspectRatio.is_square(wide) == Bool.False
                and AspectRatio.scale_to_width(wide, 0) == Err(InvalidTarget)
                and AspectRatio.scale_to_width(wide, 1600) == Ok({ width: 1600, height: 900 })
                and AspectRatio.scale_to_height(wide, 450) == Ok({ width: 800, height: 450 })
                and AspectRatio.fit_within(wide, { width: 800, height: 600 }) == { width: 800, height: 450 }
                and AspectRatio.fit_within(wide, { width: 2000, height: 900 }) == { width: 1600, height: 900 }
        }
        Err(_) => Bool.False
    }
}
expect {
    match AspectRatio.init(10, 10) {
        Ok(sq) => AspectRatio.is_square(sq) == Bool.True
        Err(_) => Bool.False
    }
}
