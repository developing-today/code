## Fit an integer-scaled canvas and map between logical cells and physical pixels.
Viewport := {}.{
    Size := { width : U64, height : U64 }.{}
    Point := { x : U64, y : U64 }.{}
    Fit := { canvas : Size, scale : U64, left : U64, top : U64 }.{}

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
}
