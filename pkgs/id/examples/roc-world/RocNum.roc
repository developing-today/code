## Exposed by `package.roc` for portable pure-Roc guests compiled against
## Plaza ABI v1 (`ABI.md`) or `roc-web-wasm` ABI v1 (`../roc-web-wasm/ABI.md`).
## Small unsigned-number helpers for portable world programs.
##
## Apps compare scores, distances and counters as U64 and had each written
## the same one-line min, max, distance and floor-at-zero subtraction. Use
## these instead.
RocNum := {}.{
	## The smaller of `a` and `b`.
	min_u64 : U64, U64 -> U64
	min_u64 = |a, b| if a < b { a } else { b }

	## The larger of `a` and `b`.
	max_u64 : U64, U64 -> U64
	max_u64 = |a, b| if a > b { a } else { b }

	## How far apart `a` and `b` are, whichever is larger.
	abs_diff : U64, U64 -> U64
	abs_diff = |a, b| if a > b { a - b } else { b - a }

	## `a - b`, or 0 when `b` is larger, so it never underflows.
	sub_floor : U64, U64 -> U64
	sub_floor = |a, b| if a > b { a - b } else { 0 }
}

expect RocNum.min_u64(3, 7) == 3 and RocNum.min_u64(7, 3) == 3 and RocNum.min_u64(5, 5) == 5
expect RocNum.max_u64(3, 7) == 7 and RocNum.max_u64(7, 3) == 7 and RocNum.max_u64(5, 5) == 5
expect RocNum.abs_diff(3, 10) == 7 and RocNum.abs_diff(10, 3) == 7 and RocNum.abs_diff(4, 4) == 0
expect RocNum.sub_floor(10, 3) == 7 and RocNum.sub_floor(3, 10) == 0 and RocNum.sub_floor(4, 4) == 0
expect RocNum.abs_diff(0, 18446744073709551615) == 18446744073709551615
