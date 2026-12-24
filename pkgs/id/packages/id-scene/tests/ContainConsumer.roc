import scene.Viewport

ContainConsumer := {}.{}

size : U64, U64 -> Viewport.Size
size = |width, height| { width, height }

point : U64, U64 -> Viewport.Point
point = |x, y| { x, y }

expect match Viewport.contain(size(1920, 1080), size(853, 481)) {
    Ok(fit) => fit.pixels.width == 853 and fit.pixels.height == 479 and fit.left == 0 and fit.top == 1
    _ => Bool.False
}

expect match Viewport.contain(size(3, 5), size(11, 10)) {
    Ok(fit) => fit.pixels.width == 6 and fit.pixels.height == 10 and fit.left == 2 and fit.top == 0
    _ => Bool.False
}

expect match Viewport.contain(size(4, 2), size(7, 7)) {
    Ok(fit) => match (Viewport.pick_contained(fit, point(0, 1)), Viewport.pick_contained(fit, point(0, 2)),
        Viewport.pick_contained(fit, point(6, 4)), Viewport.pick_contained(fit, point(7, 4)),
        Viewport.pick_contained(fit, point(6, 5))) {
        (Err(Outside), Ok(first), Ok(last), Err(Outside), Err(Outside)) =>
            first.x == 0 and first.y == 0 and last.x == 3 and last.y == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Viewport.contain(size(9, 6), size(3, 2)) {
    Ok(fit) => match (Viewport.pick_contained(fit, point(0, 0)), Viewport.pick_contained(fit, point(2, 1))) {
        (Ok(first), Ok(last)) => first.x == 0 and first.y == 0 and last.x == 6 and last.y == 3
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (Viewport.contain(size(0, 1), size(1, 1)), Viewport.contain(size(1, 1), size(0, 1)),
    Viewport.contain(size(4096, 1), size(1, 1)), Viewport.contain(size(4294967296, 1), size(1, 1))) {
    (Err(EmptyCanvas), Err(TooSmall), Err(TooSmall), Err(ExtentTooLarge)) => Bool.True
    _ => Bool.False
}

expect match Viewport.contain(size(4294967295, 4294967295), size(4294967295, 4294967295)) {
    Ok(fit) => match Viewport.pick_contained(fit, point(4294967294, 4294967294)) {
        Ok(last) => last.x == 4294967294 and last.y == 4294967294
        _ => Bool.False
    }
    _ => Bool.False
}
