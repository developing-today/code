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
}

bounded : Viewport.Size -> Bool
bounded = |size| size.width <= 4_294_967_295 and size.height <= 4_294_967_295
