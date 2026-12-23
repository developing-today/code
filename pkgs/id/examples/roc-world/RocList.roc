## Small list builders for portable world programs.
##
## Many apps need the list of board indices or a run of integers, and the
## pinned Roc nightly's own range helpers are not used here, so apps had each
## written the same two lines. Use these instead.
RocList := {}.{
	## The indices 0 to n - 1, in order. Empty when n is 0.
	indices : U64 -> List(U64)
	indices = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)

	## The integers from `start` up to, but not including, `end`, in order.
	## Empty when `end` is not past `start`.
	range : U64, U64 -> List(U64)
	range = |start, end| if end <= start { [] } else { List.map_with_index(List.repeat(0, end - start), |_z, i| start + i) }
}

expect RocList.indices(0) == [] and RocList.indices(4) == [0, 1, 2, 3]
expect RocList.range(3, 6) == [3, 4, 5] and RocList.range(5, 5) == [] and RocList.range(6, 3) == []
expect List.len(RocList.indices(1000)) == 1000 and List.last(RocList.range(10, 1000)) == Ok(999)
