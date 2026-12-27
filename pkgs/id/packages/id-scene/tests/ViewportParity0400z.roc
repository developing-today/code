import scene.Viewport

ViewportParity0400z := {}.{}

size : U64, U64 -> Viewport.Size
size = |width, height| { width, height }

point : U64, U64 -> Viewport.Point
point = |x, y| { x, y }

# Viewport.fit error guards for empty canvas and undersized surface.
expect match (
    Viewport.fit(size(0, 8), size(16, 16)),
    Viewport.fit(size(8, 0), size(16, 16)),
    Viewport.fit(size(10, 8), size(9, 16)),
    Viewport.fit(size(8, 10), size(16, 9)),
) {
    (Err(EmptyCanvas), Err(EmptyCanvas), Err(TooSmall), Err(TooSmall)) => Bool.True
    _ => Bool.False
}

# Fit centering, bounds calculation, contains_pixel, and pick/project round-trip.
expect match Viewport.fit(size(4, 3), size(11, 8)) {
    Ok(view) =>
        view.scale == 2
            and view.left == 1
            and view.top == 1
            and Viewport.bounds(view) == Ok({ left: 1, top: 1, width: 8, height: 6 })
            and !Viewport.contains_pixel(view, point(0, 1))
            and !Viewport.contains_pixel(view, point(1, 0))
            and Viewport.contains_pixel(view, point(1, 1))
            and Viewport.contains_pixel(view, point(8, 6))
            and !Viewport.contains_pixel(view, point(9, 6))
            and !Viewport.contains_pixel(view, point(8, 7))
            and Viewport.project(view, point(0, 0)) == Ok(point(1, 1))
            and Viewport.project(view, point(3, 2)) == Ok(point(7, 5))
            and Viewport.project(view, point(4, 2)) == Err(Outside)
            and Viewport.pick(view, point(7, 5)) == Ok(point(3, 2))
            and Viewport.pick(view, point(8, 6)) == Ok(point(3, 2))
            and Viewport.pick(view, point(9, 6)) == Err(Outside)
    Err(_) => Bool.False
}

# Zero-scale Fit degrades cleanly in bounds, pick, project, and contains_pixel.
expect {
    degenerate = { canvas: size(4, 4), scale: 0, left: 2, top: 3 }
    Viewport.bounds(degenerate) == Ok({ left: 2, top: 3, width: 0, height: 0 })
        and Viewport.pick(degenerate, point(2, 3)) == Err(Outside)
        and Viewport.project(degenerate, point(0, 0)) == Err(Outside)
        and !Viewport.contains_pixel(degenerate, point(2, 3))
}

# U64 overflow guard in Viewport.bounds and Viewport.project.
expect {
    huge = { canvas: size(4, 4), scale: 18446744073709551615, left: 1, top: 0 }
    Viewport.bounds(huge) == Err(Overflow)
        and Viewport.project(huge, point(1, 0)) == Err(Outside)
}
