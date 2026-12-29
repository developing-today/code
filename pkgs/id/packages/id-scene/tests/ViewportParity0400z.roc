import scene.Viewport

ViewportParity0400z := {}.{}

size : U64, U64 -> Viewport.Size
size = |width, height| { width, height }

point : U64, U64 -> Viewport.Point
point = |x, y| { x, y }

lands_at : Try(Viewport.Point, [Outside]), U64, U64 -> Bool
lands_at = |result, x, y| match result {
    Ok(pixel) => pixel.x == x and pixel.y == y
    Err(_) => Bool.False
}

outside = |result| match result {
    Err(Outside) => Bool.True
    _ => Bool.False
}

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
            and (match Viewport.bounds(view) {
                Ok({ left: 1, top: 1, width: 8, height: 6 }) => Bool.True
                _ => Bool.False
            })
            and !Viewport.contains_pixel(view, point(0, 1))
            and !Viewport.contains_pixel(view, point(1, 0))
            and Viewport.contains_pixel(view, point(1, 1))
            and Viewport.contains_pixel(view, point(8, 6))
            and !Viewport.contains_pixel(view, point(9, 6))
            and !Viewport.contains_pixel(view, point(8, 7))
            and lands_at(Viewport.project(view, point(0, 0)), 1, 1)
            and lands_at(Viewport.project(view, point(3, 2)), 7, 5)
            and outside(Viewport.project(view, point(4, 2)))
            and lands_at(Viewport.pick(view, point(7, 5)), 3, 2)
            and lands_at(Viewport.pick(view, point(8, 6)), 3, 2)
            and outside(Viewport.pick(view, point(9, 6)))
    Err(_) => Bool.False
}

# Zero-scale Fit degrades cleanly in bounds, pick, project, and contains_pixel.
expect {
    degenerate = { canvas: size(4, 4), scale: 0, left: 2, top: 3 }
    (match Viewport.bounds(degenerate) {
        Ok({ left: 2, top: 3, width: 0, height: 0 }) => Bool.True
        _ => Bool.False
    })
        and outside(Viewport.pick(degenerate, point(2, 3)))
        and outside(Viewport.project(degenerate, point(0, 0)))
        and !Viewport.contains_pixel(degenerate, point(2, 3))
}

# U64 overflow guard in Viewport.bounds and Viewport.project.
expect {
    huge = { canvas: size(4, 4), scale: 18446744073709551615, left: 1, top: 0 }
    (match Viewport.bounds(huge) {
        Err(Overflow) => Bool.True
        _ => Bool.False
    })
        and outside(Viewport.project(huge, point(1, 0)))
}
