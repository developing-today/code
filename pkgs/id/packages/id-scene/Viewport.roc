## Fit an integer-scaled canvas and map between logical cells and physical pixels.
Viewport := {}.{
    Size := { width : U64, height : U64 }.{}
    Point := { x : U64, y : U64 }.{}
    Fit := { canvas : Size, scale : U64, left : U64, top : U64 }.{}
    Rect := { left : U64, top : U64, width : U64, height : U64 }.{}

    ## Center with any odd extra pixel on the right or bottom.
    fit : Size, Size -> Try(Fit, [EmptyCanvas, TooSmall])
    fit = |canvas, surface| {
        if canvas.width == 0 or canvas.height == 0 {
            Err(EmptyCanvas)
        } else {
            sx = surface.width / canvas.width
            sy = surface.height / canvas.height
            scale = if sx < sy { sx } else { sy }
            if scale == 0 {
                Err(TooSmall)
            } else {
                left = (surface.width - scale * canvas.width) / 2
                top = (surface.height - scale * canvas.height) / 2
                Ok({ canvas, scale, left, top })
            }
        }
    }

    Contain := { canvas : Size, pixels : Size, left : U64, top : U64 }.{}

    ## Fit with a rational scale; floor the non-limiting pixel extent.
    ## Center, biasing any odd extra margin toward right or bottom.
    contain : Size, Size -> Try(Contain, [EmptyCanvas, TooSmall, ExtentTooLarge])
    contain = |canvas, surface| {
        if canvas.width == 0 or canvas.height == 0 { Err(EmptyCanvas) }
        else if !bounded(canvas) or !bounded(surface) { Err(ExtentTooLarge) }
        else {
            # Cross-products stay in U64 because all extents fit U32.
            width_product = surface.width * canvas.height
            height_product = surface.height * canvas.width
            pixels = if width_product <= height_product {
                { width: surface.width, height: width_product / canvas.width }
            } else {
                { width: height_product / canvas.height, height: surface.height }
            }
            if pixels.width == 0 or pixels.height == 0 { Err(TooSmall) }
            else { Ok({ canvas, pixels, left: (surface.width - pixels.width) / 2,
                top: (surface.height - pixels.height) / 2 }) }
        }
    }

    ## In a downscaled view, a pixel picks the first logical cell it covers.
    ## Letterbox pixels and the right/bottom edges are outside.
    pick_contained : Contain, Point -> Try(Point, [Outside])
    pick_contained = |view, pixel| {
        if !bounded(view.canvas) or !bounded(view.pixels) or view.canvas.width == 0 or view.canvas.height == 0 or
            pixel.x < view.left or pixel.y < view.top { Err(Outside) }
        else {
            x = pixel.x - view.left
            y = pixel.y - view.top
            if x >= view.pixels.width or y >= view.pixels.height { Err(Outside) }
            else { Ok({ x: x * view.canvas.width / view.pixels.width,
                y: y * view.canvas.height / view.pixels.height }) }
        }
    }

    ## Letterbox margins are outside, including the first pixel past the canvas.
    pick : Fit, Point -> Try(Point, [Outside])
    pick = |view, pixel| {
        if view.scale == 0 or pixel.x < view.left or pixel.y < view.top {
            Err(Outside)
        } else {
            x = (pixel.x - view.left) / view.scale
            y = (pixel.y - view.top) / view.scale
            if x >= view.canvas.width or y >= view.canvas.height {
                Err(Outside)
            } else {
                Ok({ x, y })
            }
        }
    }

    ## Find the top-left pixel of a logical cell, refusing an unrepresentable coordinate.
    project : Fit, Point -> Try(Point, [Outside])
    project = |view, cell| {
        if view.scale == 0 or cell.x >= view.canvas.width or cell.y >= view.canvas.height {
            Err(Outside)
        } else if cell.x > (18446744073709551615 - view.left) / view.scale or
            cell.y > (18446744073709551615 - view.top) / view.scale {
            Err(Outside)
        } else {
            Ok({ x: view.left + cell.x * view.scale, y: view.top + cell.y * view.scale })
        }
    }

    ## Physical pixel bounding box of the fitted canvas, rejecting U64 overflow.
    bounds : Fit -> Try(Rect, [Overflow])
    bounds = |view| {
        if view.scale == 0 {
            Ok({ left: view.left, top: view.top, width: 0, height: 0 })
        } else if view.canvas.width > (18446744073709551615 - view.left) / view.scale or
            view.canvas.height > (18446744073709551615 - view.top) / view.scale {
            Err(Overflow)
        } else {
            Ok({
                left: view.left,
                top: view.top,
                width: view.canvas.width * view.scale,
                height: view.canvas.height * view.scale,
            })
        }
    }

    ## True when a physical pixel lies inside the fitted canvas (excluding letterbox margins).
    contains_pixel : Fit, Point -> Bool
    contains_pixel = |view, pixel| match pick(view, pixel) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## Physical pixel rectangle occupied by a single logical cell, rejecting out-of-bounds or U64 overflow.
    cell_rect : Fit, Point -> Try(Rect, [Outside])
    cell_rect = |view, cell| match project(view, cell) {
        Err(Outside) => Err(Outside)
        Ok(origin) => {
            if view.scale > 18446744073709551615 - origin.x or
                view.scale > 18446744073709551615 - origin.y {
                Err(Outside)
            } else {
                Ok({ left: origin.x, top: origin.y, width: view.scale, height: view.scale })
            }
        }
    }

    ## Physical pixel bounding box of a contained canvas, rejecting U64 overflow.
    contain_bounds : Contain -> Try(Rect, [Overflow])
    contain_bounds = |view| {
        if view.pixels.width > 18446744073709551615 - view.left or
            view.pixels.height > 18446744073709551615 - view.top {
            Err(Overflow)
        } else {
            Ok({
                left: view.left,
                top: view.top,
                width: view.pixels.width,
                height: view.pixels.height,
            })
        }
    }

    ## True when a physical pixel lies inside a contained canvas (excluding letterbox margins).
    contains_contained_pixel : Contain, Point -> Bool
    contains_contained_pixel = |view, pixel| match pick_contained(view, pixel) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## True when the fitted canvas leaves horizontal or vertical letterbox margin on the surface.
    has_letterbox : Fit, Size -> Bool
    has_letterbox = |view, surface| match bounds(view) {
        Err(Overflow) => Bool.False
        Ok(rect) => view.left > 0 or view.top > 0 or rect.width < surface.width or rect.height < surface.height
    }

    ## Map a logical cell inside a contained canvas to its top-left physical pixel.
    project_contained : Contain, Point -> Try(Point, [Outside])
    project_contained = |view, cell| {
        if !bounded(view.canvas) or !bounded(view.pixels) or view.canvas.width == 0 or view.canvas.height == 0 or
            cell.x >= view.canvas.width or cell.y >= view.canvas.height {
            Err(Outside)
        } else {
            dx = cell.x * view.pixels.width / view.canvas.width
            dy = cell.y * view.pixels.height / view.canvas.height
            if dx > 18446744073709551615 - view.left or dy > 18446744073709551615 - view.top {
                Err(Outside)
            } else {
                Ok({ x: view.left + dx, y: view.top + dy })
            }
        }
    }

    ## Clamp an arbitrary surface pixel into the fitted canvas's inclusive pixel bounds.
    clamp_pixel : Fit, Point -> Try(Point, [EmptyCanvas])
    clamp_pixel = |view, pixel| match bounds(view) {
        Err(Overflow) => Err(EmptyCanvas)
        Ok(rect) => {
            if rect.width == 0 or rect.height == 0 {
                Err(EmptyCanvas)
            } else {
                max_x = rect.left + rect.width - 1
                max_y = rect.top + rect.height - 1
                x = if pixel.x < rect.left { rect.left } else if pixel.x > max_x { max_x } else { pixel.x }
                y = if pixel.y < rect.top { rect.top } else if pixel.y > max_y { max_y } else { pixel.y }
                Ok({ x, y })
            }
        }
    }

    ## True when a contained canvas leaves horizontal or vertical letterbox margin on the surface.
    has_contain_letterbox : Contain, Size -> Bool
    has_contain_letterbox = |view, surface| match contain_bounds(view) {
        Err(Overflow) => Bool.False
        Ok(rect) => view.left > 0 or view.top > 0 or rect.width < surface.width or rect.height < surface.height
    }
}

bounded : Viewport.Size -> Bool
bounded = |size| size.width <= 4_294_967_295 and size.height <= 4_294_967_295

expect match Viewport.contain({ width: 4, height: 2 }, { width: 7, height: 7 }) {
    Ok(view) => match Viewport.contain_bounds(view) {
        Ok(rect) => rect.left == 0 and rect.top == 2 and rect.width == 7 and rect.height == 3
            and Viewport.contains_contained_pixel(view, { x: 0, y: 2 }) == Bool.True
            and Viewport.contains_contained_pixel(view, { x: 6, y: 4 }) == Bool.True
            and Viewport.contains_contained_pixel(view, { x: 0, y: 1 }) == Bool.False
            and Viewport.contains_contained_pixel(view, { x: 7, y: 4 }) == Bool.False
        Err(_) => Bool.False
    }
    Err(_) => Bool.False
}

expect match Viewport.contain_bounds({
    canvas: { width: 1, height: 1 },
    pixels: { width: 10, height: 10 },
    left: 18446744073709551610,
    top: 0,
}) {
    Err(Overflow) => Bool.True
    _ => Bool.False
}

expect match (Viewport.fit({ width: 4, height: 3 }, { width: 8, height: 6 }),
    Viewport.fit({ width: 4, height: 3 }, { width: 9, height: 6 })) {
    (Ok(exact), Ok(letterboxed)) =>
        Viewport.has_letterbox(exact, { width: 8, height: 6 }) == Bool.False
            and Viewport.has_letterbox(letterboxed, { width: 9, height: 6 }) == Bool.True
            and Viewport.contains_pixel(exact, { x: 7, y: 5 }) == Bool.True
            and Viewport.contains_pixel(exact, { x: 8, y: 5 }) == Bool.False
    _ => Bool.False
}

expect match Viewport.contain({ width: 4, height: 2 }, { width: 8, height: 6 }) {
    Ok(view) =>
        (match Viewport.project_contained(view, { x: 2, y: 1 }) { Ok(p__) => p__.x == 4 and p__.y == 3, _ => Bool.False })
            and (match Viewport.project_contained(view, { x: 4, y: 0 }) { Err(Outside) => Bool.True, _ => Bool.False })
            and Viewport.has_contain_letterbox(view, { width: 8, height: 6 }) == Bool.True
            and Viewport.has_contain_letterbox(view, { width: 8, height: 4 }) == Bool.True
    Err(_) => Bool.False
}

expect match Viewport.fit({ width: 4, height: 3 }, { width: 10, height: 8 }) {
    Ok(view) =>
        (match Viewport.clamp_pixel(view, { x: 0, y: 0 }) { Ok(p__) => p__.x == 1 and p__.y == 1, _ => Bool.False })
            and (match Viewport.clamp_pixel(view, { x: 99, y: 99 }) { Ok(p__) => p__.x == 8 and p__.y == 6, _ => Bool.False })
            and (match Viewport.clamp_pixel(view, { x: 4, y: 3 }) { Ok(p__) => p__.x == 4 and p__.y == 3, _ => Bool.False })
    Err(_) => Bool.False
}
