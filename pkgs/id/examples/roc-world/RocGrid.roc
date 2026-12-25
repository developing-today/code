## Bounded row-major grids for portable world programs.
##
## A grid is a width, a height, and a row-major list of cells. `get` and `set`
## are bounds-checked and never trap: a read outside the grid returns
## `fallback`, and a write outside it returns the grid unchanged. Game and data
## programs build their boards, canvases, and inventories on this instead of
## re-deriving index arithmetic in every app.
##
## ABI contract (`ABI.md`, Capability protocol): `RocGrid` is a pure
## platform module exposed to Roc source, not a runtime capability
## provider. Exposed by `platform.roc`, `platform-pure.roc`,
## `platform-no-caps.roc`, and `package.roc`; mirrored for Zig guests
## in `../zig-sdk/src/grid.zig`.
RocGrid := {
	width : U64,
	height : U64,
	cells : List(U8),
}.{
	## A `width` by `height` grid with every cell set to `fill`.
	new : U64, U64, U8 -> RocGrid
	new = |width, height, fill| {
		width: width,
		height: height,
		cells: List.repeat(fill, width * height),
	}

	## Whether either dimension is zero.
	is_empty : RocGrid -> Bool
	is_empty = |grid| grid.width == 0 or grid.height == 0

	## Return a grid of the same dimensions with every cell set to `value`.
	fill : RocGrid, U8 -> RocGrid
	fill = |grid, value| new(grid.width, grid.height, value)

	## Whether (`x`, `y`) is inside the grid.
	in_bounds : RocGrid, U64, U64 -> Bool
	in_bounds = |grid, x, y| x < grid.width and y < grid.height

	## The row-major index of (`x`, `y`). Only meaningful inside the grid.
	index : RocGrid, U64, U64 -> U64
	index = |grid, x, y| y * grid.width + x

	## The cell at (`x`, `y`), or `fallback` outside the grid.
	get : RocGrid, U64, U64, U8 -> U8
	get = |grid, x, y, fallback|
		if in_bounds(grid, x, y) {
			match List.get(grid.cells, index(grid, x, y)) {
				Ok(cell) => cell
				Err(_) => fallback
			}
		} else {
			fallback
		}

	## The grid with (`x`, `y`) set to `cell`; unchanged outside the grid.
	set : RocGrid, U64, U64, U8 -> RocGrid
	set = |grid, x, y, cell|
		if in_bounds(grid, x, y) {
			match List.set(grid.cells, index(grid, x, y), cell) {
				Ok(cells) => { width: grid.width, height: grid.height, cells: cells }
				Err(_) => grid
			}
		} else {
			grid
		}

	## How many cells hold `value`.
	count : RocGrid, U8 -> U64
	count = |grid, value| List.len(List.keep_if(grid.cells, |cell| cell == value))

	## Whether the grid has zero cells (`width == 0` or `height == 0`).
	is_empty : RocGrid -> Bool
	is_empty = |grid| grid.width == 0 or grid.height == 0

	## The four orthogonal neighbours of (`x`, `y`) that are inside the grid:
	## up, down, left, right, in that order. A neighbour outside the grid is
	## left out, so edge, corner, and out-of-bounds coordinates never yield
	## out-of-bounds neighbours.
	neighbors4 : RocGrid, U64, U64 -> List({ x : U64, y : U64 })
	neighbors4 = |grid, x, y| {
		up = if y > 0 and in_bounds(grid, x, y - 1) { [{ x: x, y: y - 1 }] } else { [] }
		down = if in_bounds(grid, x, y + 1) { [{ x: x, y: y + 1 }] } else { [] }
		left = if x > 0 and in_bounds(grid, x - 1, y) { [{ x: x - 1, y: y }] } else { [] }
		right = if in_bounds(grid, x + 1, y) { [{ x: x + 1, y: y }] } else { [] }
		List.concat(List.concat(List.concat(up, down), left), right)
	}
	## up, down, left, right, in that order. Returns `[]` when (`x`, `y`) is
	## outside the grid; edge and corner cells yield fewer than four.
	neighbors4 : RocGrid, U64, U64 -> List({ x : U64, y : U64 })
	neighbors4 = |grid, x, y|
		if !in_bounds(grid, x, y) {
			[]
		} else {
			up = if y > 0 { [{ x: x, y: y - 1 }] } else { [] }
			down = if y + 1 < grid.height { [{ x: x, y: y + 1 }] } else { [] }
			left = if x > 0 { [{ x: x - 1, y: y }] } else { [] }
			right = if x + 1 < grid.width { [{ x: x + 1, y: y }] } else { [] }
			List.concat(List.concat(List.concat(up, down), left), right)
		}

	## The up to eight orthogonal and diagonal neighbours of (`x`, `y`) inside
	## the grid, in row-major order (top row, middle row, bottom row). Returns
	## `[]` when (`x`, `y`) is outside the grid.
	neighbors8 : RocGrid, U64, U64 -> List({ x : U64, y : U64 })
	neighbors8 = |grid, x, y|
		if !in_bounds(grid, x, y) {
			[]
		} else {
			has_up = y > 0
			has_down = y + 1 < grid.height
			has_left = x > 0
			has_right = x + 1 < grid.width
			ul = if has_up and has_left { [{ x: x - 1, y: y - 1 }] } else { [] }
			u = if has_up { [{ x: x, y: y - 1 }] } else { [] }
			ur = if has_up and has_right { [{ x: x + 1, y: y - 1 }] } else { [] }
			l = if has_left { [{ x: x - 1, y: y }] } else { [] }
			r = if has_right { [{ x: x + 1, y: y }] } else { [] }
			dl = if has_down and has_left { [{ x: x - 1, y: y + 1 }] } else { [] }
			d = if has_down { [{ x: x, y: y + 1 }] } else { [] }
			dr = if has_down and has_right { [{ x: x + 1, y: y + 1 }] } else { [] }
			List.concat(
				List.concat(List.concat(ul, u), List.concat(ur, l)),
				List.concat(List.concat(r, dl), List.concat(d, dr)),
			)
		}

	## The up to eight Moore neighbours (orthogonal and diagonal) of (`x`, `y`)
	## strictly inside the grid, in row-major order.
	neighbors8 : RocGrid, U64, U64 -> List({ x : U64, y : U64 })
	neighbors8 = |grid, x, y| {
		ul = if x > 0 and y > 0 and in_bounds(grid, x - 1, y - 1) { [{ x: x - 1, y: y - 1 }] } else { [] }
		u = if y > 0 and in_bounds(grid, x, y - 1) { [{ x: x, y: y - 1 }] } else { [] }
		ur = if y > 0 and in_bounds(grid, x + 1, y - 1) { [{ x: x + 1, y: y - 1 }] } else { [] }
		l = if x > 0 and in_bounds(grid, x - 1, y) { [{ x: x - 1, y: y }] } else { [] }
		r = if in_bounds(grid, x + 1, y) { [{ x: x + 1, y: y }] } else { [] }
		dl = if x > 0 and in_bounds(grid, x - 1, y + 1) { [{ x: x - 1, y: y + 1 }] } else { [] }
		d = if in_bounds(grid, x, y + 1) { [{ x: x, y: y + 1 }] } else { [] }
		dr = if in_bounds(grid, x + 1, y + 1) { [{ x: x + 1, y: y + 1 }] } else { [] }
		List.concat(
			List.concat(List.concat(ul, u), List.concat(ur, l)),
			List.concat(List.concat(r, dl), List.concat(d, dr)),
		)
	}

	## Cells of one row, left to right; an empty list for `y` outside the grid.
	row : RocGrid, U64 -> List(U8)
	row = |grid, y|
		if y < grid.height {
			List.sublist(grid.cells, { start: y * grid.width, len: grid.width })
		} else {
			[]
		}

	## Cells of one column, top to bottom; an empty list for `x` outside the grid.
	col : RocGrid, U64 -> List(U8)
	col = |grid, x|
		if x < grid.width and grid.height > 0 {
			col_walk(grid, x, 0, [])
		} else {
			[]
		}

	col_walk : RocGrid, U64, U64, List(U8) -> List(U8)
	col_walk = |grid, x, y, acc|
		if y >= grid.height {
			acc
		} else {
			col_walk(grid, x, y + 1, List.append(acc, get(grid, x, y, 0)))
		}

	## Every cell, row-major, as a byte list (a reference, not a copy).
	bytes : RocGrid -> List(U8)
	bytes = |grid| grid.cells

	## The grid's size.
	dimensions : RocGrid -> { width : U64, height : U64 }
	dimensions = |grid| { width: grid.width, height: grid.height }

	## A grid of `width` by `height` from up to that many bytes of `cells`,
	## padding short input with `fill` and ignoring extra input.
	from_cells : U64, U64, List(U8), U8 -> RocGrid
	from_cells = |width, height, cells, fill| {
		taken = List.take_first(cells, width * height)
		padded = List.concat(taken, List.repeat(fill, width * height - List.len(taken)))
		{ width: width, height: height, cells: padded }
	}

	## Cells of one column, top to bottom; an empty list for `x` outside the grid.
	col : RocGrid, U64 -> List(U8)
	col = |grid, x|
		if x < grid.width {
			col_loop(grid, x, 0, [])
		} else {
			[]
		}

	col_loop : RocGrid, U64, U64, List(U8) -> List(U8)
	col_loop = |grid, x, y, acc|
		if y >= grid.height {
			acc
		} else {
			col_loop(grid, x, y + 1, List.append(acc, get(grid, x, y, 0)))
		}

	## Fill a `w` by `h` rectangle starting at (`x`, `y`) with `value`, clipping
	## cleanly to grid bounds.
	fill_rect : RocGrid, U64, U64, U64, U64, U8 -> RocGrid
	fill_rect = |grid, x, y, w, h, value|
		if w == 0 or h == 0 or x >= grid.width or y >= grid.height {
			grid
		} else {
			x_end = if x + w > grid.width { grid.width } else { x + w }
			y_end = if y + h > grid.height { grid.height } else { y + h }
			fill_rect_rows(grid, x, x_end, y, y_end, value)
		}

	fill_rect_rows : RocGrid, U64, U64, U64, U64, U8 -> RocGrid
	fill_rect_rows = |grid, x_start, x_end, y, y_end, value|
		if y >= y_end {
			grid
		} else {
			updated = fill_rect_cols(grid, x_start, x_end, y, value)
			fill_rect_rows(updated, x_start, x_end, y + 1, y_end, value)
		}

	fill_rect_cols : RocGrid, U64, U64, U64, U8 -> RocGrid
	fill_rect_cols = |grid, x, x_end, y, value|
		if x >= x_end {
			grid
		} else {
			fill_rect_cols(set(grid, x, y, value), x + 1, x_end, y, value)
		}

	## Row-major search for the first cell equal to `value`.
	find_first : RocGrid, U8 -> { found : Bool, x : U64, y : U64 }
	find_first = |grid, value|
		if is_empty(grid) {
			{ found: Bool.False, x: 0, y: 0 }
		} else {
			find_first_loop(grid, value, 0)
		}

	find_first_loop : RocGrid, U8, U64 -> { found : Bool, x : U64, y : U64 }
	find_first_loop = |grid, value, idx|
		if idx >= List.len(grid.cells) {
			{ found: Bool.False, x: 0, y: 0 }
		} else {
			match List.get(grid.cells, idx) {
				Ok(cell) =>
					if cell == value {
						{ found: Bool.True, x: idx % grid.width, y: idx / grid.width }
					} else {
						find_first_loop(grid, value, idx + 1)
					}
				Err(_) => { found: Bool.False, x: 0, y: 0 }
			}
		}
}

# --- Inline expect tests ---

expect RocGrid.is_empty(RocGrid.new(0, 3, 0))
expect !RocGrid.is_empty(RocGrid.new(3, 3, 0))
expect List.len(RocGrid.neighbors4(RocGrid.new(3, 3, 0), 1, 1)) == 4
expect List.len(RocGrid.neighbors4(RocGrid.new(3, 3, 0), 0, 0)) == 2
expect List.is_empty(RocGrid.neighbors4(RocGrid.new(3, 3, 0), 10, 1))
expect List.is_empty(RocGrid.neighbors4(RocGrid.new(0, 3, 0), 0, 1))
expect List.len(RocGrid.neighbors8(RocGrid.new(3, 3, 0), 1, 1)) == 8
expect List.len(RocGrid.neighbors8(RocGrid.new(3, 3, 0), 0, 0)) == 3
expect List.is_empty(RocGrid.neighbors8(RocGrid.new(3, 3, 0), 10, 10))
expect RocGrid.col(RocGrid.from_cells(2, 3, [1, 2, 3, 4, 5, 6], 0), 1) == [2, 4, 6]
expect RocGrid.col(RocGrid.from_cells(2, 3, [1, 2, 3, 4, 5, 6], 0), 5) == []
expect {
	filled = RocGrid.fill_rect(RocGrid.new(4, 3, 0), 2, 1, 5, 5, 9)
	RocGrid.count(filled, 9) == 4 and RocGrid.get(filled, 2, 1, 0) == 9 and RocGrid.get(filled, 1, 1, 0) == 0
}
expect {
	found = RocGrid.find_first(RocGrid.from_cells(3, 2, [0, 0, 0, 0, 7, 7], 0), 7)
	found.found and found.x == 1 and found.y == 1
}
expect !RocGrid.find_first(RocGrid.new(2, 2, 0), 7).found
expect !RocGrid.find_first(RocGrid.new(0, 2, 0), 0).found

expect RocGrid.is_empty(RocGrid.new(0, 3, 0)) == Bool.True
expect RocGrid.is_empty(RocGrid.new(3, 0, 0)) == Bool.True
expect RocGrid.is_empty(RocGrid.new(2, 2, 1)) == Bool.False
expect RocGrid.get(RocGrid.set(RocGrid.new(3, 2, 0), 2, 1, 7), 2, 1, 99) == 7
expect RocGrid.get(RocGrid.new(3, 2, 0), 3, 0, 99) == 99
expect RocGrid.count(RocGrid.fill(RocGrid.new(2, 3, 1), 5), 5) == 6
expect RocGrid.row(RocGrid.from_cells(3, 2, [1, 2, 3, 4, 5], 9), 1) == [4, 5, 9]
expect RocGrid.col(RocGrid.from_cells(3, 2, [1, 2, 3, 4, 5, 6], 0), 1) == [2, 5]
expect RocGrid.col(RocGrid.new(3, 2, 0), 3) == []
expect RocGrid.neighbors4(RocGrid.new(3, 3, 0), 1, 1) == [{ x: 1, y: 0 }, { x: 1, y: 2 }, { x: 0, y: 1 }, { x: 2, y: 1 }]
expect RocGrid.neighbors4(RocGrid.new(3, 3, 0), 0, 0) == [{ x: 0, y: 1 }, { x: 1, y: 0 }]
expect RocGrid.neighbors4(RocGrid.new(3, 3, 0), 10, 0) == []
expect RocGrid.neighbors4(RocGrid.new(0, 3, 0), 0, 1) == []
expect RocGrid.neighbors8(RocGrid.new(3, 3, 0), 0, 0) == [{ x: 1, y: 0 }, { x: 0, y: 1 }, { x: 1, y: 1 }]
expect List.len(RocGrid.neighbors8(RocGrid.new(3, 3, 0), 1, 1)) == 8
expect RocGrid.neighbors8(RocGrid.new(3, 3, 0), 5, 5) == []
