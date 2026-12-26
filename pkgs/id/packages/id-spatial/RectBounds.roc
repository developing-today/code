## Pure 2D integer axis-aligned bounding box (AABB) primitives for spatial hit-testing and culling.
RectBounds := {}.{
    Rect : {
        x : I64,
        y : I64,
        w : U64,
        h : U64,
    }

    ## Construct a rectangle from origin `(x, y)` and unsigned `(w, h)`.
    make : I64, I64, U64, U64 -> Rect
    make = |x, y, w, h| {
        x: x,
        y: y,
        w: w,
        h: h,
    }

    ## Right edge coordinate (`x + w`).
    right : Rect -> I64
    right = |r| r.x + I64.from_u64_wrap(r.w)

    ## Bottom edge coordinate (`y + h`).
    bottom : Rect -> I64
    bottom = |r| r.y + I64.from_u64_wrap(r.h)

    ## Area in square units (`w * h`).
    area : Rect -> U64
    area = |r| r.w * r.h

    ## True when either width or height is zero.
    is_empty : Rect -> Bool
    is_empty = |r| r.w == 0 or r.h == 0

    ## Half-open containment test: `x in [r.x, right)` and `y in [r.y, bottom)`.
    contains_point : Rect, I64, I64 -> Bool
    contains_point = |r, px, py| {
        if is_empty(r) {
            Bool.False
        } else {
            px >= r.x and px < right(r) and py >= r.y and py < bottom(r)
        }
    }

    ## True when two non-empty rectangles share positive overlap area.
    intersects : Rect, Rect -> Bool
    intersects = |a, b| {
        if is_empty(a) or is_empty(b) {
            Bool.False
        } else {
            a.x < right(b)
                and right(a) > b.x
                and a.y < bottom(b)
                and bottom(a) > b.y
        }
    }

    ## Compute the intersection rectangle of `a` and `b`, or `Err(Disjoint)` when they do not overlap.
    intersection : Rect, Rect -> Try(Rect, [Disjoint])
    intersection = |a, b| {
        if !intersects(a, b) {
            Err(Disjoint)
        } else {
            ix = if a.x > b.x { a.x } else { b.x }
            iy = if a.y > b.y { a.y } else { b.y }
            ir = if right(a) < right(b) { right(a) } else { right(b) }
            ib = if bottom(a) < bottom(b) { bottom(a) } else { bottom(b) }
            Ok({
                x: ix,
                y: iy,
                w: U64.from_i64_wrap(ir - ix),
                h: U64.from_i64_wrap(ib - iy),
            })
        }
    }

    ## Shrink a rectangle inward by `pad` on all four sides, saturating dimensions at 0.
    inset : Rect, U64 -> Rect
    inset = |r, pad| {
        double_pad = pad * 2
        nw = if double_pad >= r.w { 0 } else { r.w - double_pad }
        nh = if double_pad >= r.h { 0 } else { r.h - double_pad }
        {
            x: r.x + I64.from_u64_wrap(pad),
            y: r.y + I64.from_u64_wrap(pad),
            w: nw,
            h: nh,
        }
    }
}

expect RectBounds.area(RectBounds.make(0, 0, 10, 20)) == 200
expect RectBounds.is_empty(RectBounds.make(5, 5, 0, 10))
expect RectBounds.contains_point(RectBounds.make(10, 20, 5, 5), 10, 20)
expect !RectBounds.contains_point(RectBounds.make(10, 20, 5, 5), 15, 20)
expect RectBounds.intersects(RectBounds.make(0, 0, 10, 10), RectBounds.make(5, 5, 10, 10))
expect !RectBounds.intersects(RectBounds.make(0, 0, 10, 10), RectBounds.make(10, 0, 5, 5))
expect RectBounds.intersection(RectBounds.make(0, 0, 10, 10), RectBounds.make(4, 6, 10, 10)) == Ok({ x: 4, y: 6, w: 6, h: 4 })
expect RectBounds.intersection(RectBounds.make(0, 0, 5, 5), RectBounds.make(5, 5, 5, 5)) == Err(Disjoint)
expect RectBounds.inset(RectBounds.make(10, 20, 30, 40), 5) == { x: 15, y: 25, w: 20, h: 30 }
expect RectBounds.inset(RectBounds.make(0, 0, 6, 4), 5) == { x: 5, y: 5, w: 0, h: 0 }
