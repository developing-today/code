import spatial.RectBounds

## Public package regression tests for `spatial.RectBounds`.
RectBounds0014z := {}.{}

## Negative-origin coordinates, right/bottom edges, area, and half-open point containment.
expect {
    r = RectBounds.make(-10, -20, 15, 25)
    RectBounds.right(r) == 5
        and RectBounds.bottom(r) == 5
        and RectBounds.area(r) == 375
        and !RectBounds.is_empty(r)
        and RectBounds.contains_point(r, -10, -20)
        and RectBounds.contains_point(r, 4, 4)
        and !RectBounds.contains_point(r, 5, 4)
        and !RectBounds.contains_point(r, 4, 5)
        and !RectBounds.contains_point(r, -11, 0)
}

## Empty rectangles never contain points and never intersect.
expect {
    zero_w = RectBounds.make(0, 0, 0, 10)
    zero_h = RectBounds.make(0, 0, 10, 0)
    solid = RectBounds.make(-5, -5, 20, 20)
    RectBounds.is_empty(zero_w)
        and RectBounds.is_empty(zero_h)
        and RectBounds.area(zero_w) == 0
        and !RectBounds.contains_point(zero_w, 0, 0)
        and !RectBounds.intersects(zero_w, solid)
        and !RectBounds.intersects(solid, zero_h)
        and RectBounds.intersection(zero_w, solid) == Err(Disjoint)
}

## Commutative intersection across negative/positive quadrants and edge-touching disjointness.
expect {
    a = RectBounds.make(-8, -4, 12, 10)
    b = RectBounds.make(-2, 0, 10, 12)
    touching = RectBounds.make(4, -4, 6, 10)
    RectBounds.intersects(a, b)
        and RectBounds.intersects(b, a)
        and RectBounds.intersection(a, b) == Ok({ x: -2, y: 0, w: 6, h: 6 })
        and RectBounds.intersection(b, a) == Ok({ x: -2, y: 0, w: 6, h: 6 })
        and !RectBounds.intersects(a, touching)
        and RectBounds.intersection(a, touching) == Err(Disjoint)
}

## Inset shrinks symmetrically and saturates width/height independently at zero.
expect {
    wide = RectBounds.make(10, 20, 30, 8)
    RectBounds.inset(wide, 0) == wide
        and RectBounds.inset(wide, 3) == { x: 13, y: 23, w: 24, h: 2 }
        and RectBounds.inset(wide, 4) == { x: 14, y: 24, w: 22, h: 0 }
        and RectBounds.is_empty(RectBounds.inset(wide, 4))
        and RectBounds.inset(wide, 20) == { x: 30, y: 40, w: 0, h: 0 }
}
