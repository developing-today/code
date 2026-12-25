## Bounded text helpers for portable world programs.
##
## These are thin, predictable wrappers over the string operations the pinned
## Roc nightly builds reliably. They exist so apps stop re-deriving byte-level
## trimming, casing, and prefix/suffix handling in every program.
##
## All helpers are total: invalid UTF-8 after a byte-level transform becomes
## `""` rather than a crash, and indexes outside a string read as `0`.
##
## ABI contract (`ABI.md`, Capability protocol): `RocText` is a pure
## platform module exposed to Roc source, not a runtime capability
## provider; all strings crossing the ABI remain UTF-8 byte sequences.
## Exposed by `platform.roc`, `platform-pure.roc`, `platform-no-caps.roc`,
## and `package.roc`.
RocText := {}.{
	## Remove leading and trailing ASCII space, tab, CR, and LF.
	trim : Str -> Str
	trim = |text| {
		bytes = Str.to_utf8(text)
		start = leading(bytes, 0)
		end = trailing(bytes, List.len(bytes))
		if end <= start {
			""
		} else {
			text_of(List.sublist(bytes, { start: start, len: end - start }))
		}
	}

	## Remove leading ASCII space, tab, CR, and LF.
	trim_start : Str -> Str
	trim_start = |text| {
		bytes = Str.to_utf8(text)
		start = leading(bytes, 0)
		len = List.len(bytes)
		if start >= len {
			""
		} else {
			text_of(List.sublist(bytes, { start: start, len: len - start }))
		}
	}

	## Remove trailing ASCII space, tab, CR, and LF.
	trim_end : Str -> Str
	trim_end = |text| {
		bytes = Str.to_utf8(text)
		end = trailing(bytes, List.len(bytes))
		if end == 0 {
			""
		} else {
			text_of(List.sublist(bytes, { start: 0, len: end }))
		}
	}

	## Whether `text` is empty or contains only ASCII space, tab, CR, and LF.
	is_blank : Str -> Bool
	is_blank = |text| {
		bytes = Str.to_utf8(text)
		leading(bytes, 0) == List.len(bytes)
	}

	## Map ASCII `A`..`Z` to `a`..`z`; every other byte is unchanged.
	lowercase : Str -> Str
	lowercase = |text|
		text_of(List.map(Str.to_utf8(text), |byte| if byte >= 65 and byte <= 90 { byte + 32 } else { byte }))

	## Map ASCII `a`..`z` to `A`..`Z`; every other byte is unchanged.
	uppercase : Str -> Str
	uppercase = |text|
		text_of(List.map(Str.to_utf8(text), |byte| if byte >= 97 and byte <= 122 { byte - 32 } else { byte }))

	## Whether `text` begins with `prefix` (byte comparison).
	starts_with : Str, Str -> Bool
	starts_with = |text, prefix| {
		haystack = Str.to_utf8(text)
		needle = Str.to_utf8(prefix)
		if List.len(needle) > List.len(haystack) {
			Bool.False
		} else {
			List.fold_with_index(
				needle,
				Bool.True,
				|ok, byte, index| ok and byte_at(haystack, index) == byte,
			)
		}
	}

	## `text` without `prefix` when it starts with it, otherwise `text`.
	drop_prefix : Str, Str -> Str
	drop_prefix = |text, prefix|
		if starts_with(text, prefix) {
			bytes = Str.to_utf8(text)
			start = List.len(Str.to_utf8(prefix))
			text_of(List.sublist(bytes, { start: start, len: List.len(bytes) - start }))
		} else {
			text
		}

	## Whether `text` ends with `suffix` (byte comparison).
	ends_with : Str, Str -> Bool
	ends_with = |text, suffix| {
		haystack = Str.to_utf8(text)
		needle = Str.to_utf8(suffix)
		haystack_len = List.len(haystack)
		needle_len = List.len(needle)
		if needle_len > haystack_len {
			Bool.False
		} else {
			offset = haystack_len - needle_len
			List.fold_with_index(
				needle,
				Bool.True,
				|ok, byte, index| ok and byte_at(haystack, offset + index) == byte,
			)
		}
	}

	## `text` without `suffix` when it ends with it, otherwise `text`.
	drop_suffix : Str, Str -> Str
	drop_suffix = |text, suffix|
		if ends_with(text, suffix) {
			bytes = Str.to_utf8(text)
			suffix_len = List.len(Str.to_utf8(suffix))
			text_of(List.sublist(bytes, { start: 0, len: List.len(bytes) - suffix_len }))
		} else {
			text
		}

	## Whether `text` contains only ASCII whitespace (or is empty).
	is_blank : Str -> Bool
	is_blank = |text| trim(text) == ""

	## Split on newlines and keep only lines that contain non-whitespace text.
	non_empty_lines : Str -> List(Str)
	non_empty_lines = |text| List.keep_if(lines(text), |line| !is_blank(line))
	ends_with = |text, suffix| has_suffix_bytes(Str.to_utf8(text), Str.to_utf8(suffix))

	## `text` without `suffix` when it ends with it, otherwise `text`.
	drop_suffix : Str, Str -> Str
	drop_suffix = |text, suffix| {
		haystack = Str.to_utf8(text)
		needle = Str.to_utf8(suffix)
		if has_suffix_bytes(haystack, needle) {
			text_of(List.sublist(haystack, { start: 0, len: List.len(haystack) - List.len(needle) }))
		} else {
			text_of(haystack)
		}
	}

	## Whether `text` contains `needle`.
	contains : Str, Str -> Bool
	contains = |text, needle| Str.contains(text, needle)

	## Split on newlines. A trailing newline yields a final empty line, which is
	## what `join_lines` round-trips.
	lines : Str -> List(Str)
	lines = |text| Str.split_on(text, "\n")

	## Join lines with newlines.
	join_lines : List(Str) -> Str
	join_lines = |items| Str.join_with(items, "\n")

	## The value of `text` when it is a canonical unsigned decimal: one or more
	## ASCII digits with no sign, no leading zero except `0` itself, and no more
	## than U64 can hold. Anything else is `Err(Invalid)`, so a number read
	## from a save or an argument writes back as exactly the same text.
	canonical_u64 : Str -> Try(U64, [Invalid])
	canonical_u64 = |text| {
		bytes = Str.to_utf8(text)
		if List.is_empty(bytes) or !List.all(bytes, |b| b >= 48 and b <= 57) {
			Err(Invalid)
		} else {
			match U64.from_str(text) {
				Ok(n) => if U64.to_str(n) == text { Ok(n) } else { Err(Invalid) }
				Err(_) => Err(Invalid)
			}
		}
	}

	## The value of `text` when it is one to `max_digits` ASCII digits, or
	## `fallback` for anything else: empty text, a sign, a space or too many
	## digits. Leading zeros are allowed. `max_digits` above 19 counts as 19,
	## the most decimal digits that always fit in U64, so this never overflows.
	digits_u64_or : Str, U64, U64 -> U64
	digits_u64_or = |text, max_digits, fallback| {
		bytes = Str.to_utf8(text)
		limit = if max_digits < 19 { max_digits } else { 19 }
		if List.is_empty(bytes) or List.len(bytes) > limit or !List.all(bytes, |b| b >= 48 and b <= 57) {
			fallback
		} else {
			List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64())
		}
	}

	## `text` with `%`, tab, CR, LF and every other control byte written as
	## `%` and two upper-case hex digits, so any text fits on one line of a saved
	## record. `unescape_line` turns it back.
	escape_line : Str -> Str
	escape_line = |text| {
		bytes = List.fold(Str.to_utf8(text), [], |out, b| {
			if b == 37 or b < 32 {
				List.concat(out, [37, hex_upper_digit(b / 16), hex_upper_digit(b % 16)])
			} else {
				List.append(out, b)
			}
		})
		Str.from_utf8_lossy(bytes)
	}

	## Undo `escape_line`: each `%` must be followed by two hex digits (either
	## case), and the result must be valid UTF-8, or the answer is
	## `Err(BadEncoding)`.
	unescape_line : Str -> Try(Str, [BadEncoding])
	unescape_line = |text| {
		bytes = Str.to_utf8(text)
		unescape_from(bytes, 0, List.len(bytes), [])
	}

	unescape_from : List(U8), U64, U64, List(U8) -> Try(Str, [BadEncoding])
	unescape_from = |bytes, pos, len, out| {
		if pos >= len {
			match Str.from_utf8(out) {
				Ok(s) => Ok(s)
				Err(_) => Err(BadEncoding)
			}
		} else {
			b = byte_at(bytes, pos)
			if b == 37 {
				if pos + 2 >= len {
					Err(BadEncoding)
				} else {
					hi = hex_nibble(byte_at(bytes, pos + 1))
					lo = hex_nibble(byte_at(bytes, pos + 2))
					if hi > 15 or lo > 15 {
						Err(BadEncoding)
					} else {
						unescape_from(bytes, pos + 3, len, List.append(out, hi * 16 + lo))
					}
				}
			} else {
				unescape_from(bytes, pos + 1, len, List.append(out, b))
			}
		}
	}

	hex_upper_digit : U8 -> U8
	hex_upper_digit = |n| if n < 10 { 48 + n } else { 55 + n }

	## The value of one hex digit, or 16 when `b` is not one.
	hex_nibble : U8 -> U8
	hex_nibble = |b| {
		if b >= 48 and b <= 57 {
			b - 48
		} else if b >= 65 and b <= 70 {
			b - 55
		} else if b >= 97 and b <= 102 {
			b - 87
		} else {
			16
		}
	}

	## The first space-separated word of `text` and what follows it, with the
	## spaces around the word dropped. Only ASCII space (32) separates words;
	## a tab stays part of a word. Both parts are `""` when there is nothing.
	split_first_word : Str -> { first : Str, rest : Str }
	split_first_word = |text| {
		bytes = Str.to_utf8(text)
		len = List.len(bytes)
		start = skip_while_space(bytes, 0, len)
		end = skip_until_space(bytes, start, len)
		after = skip_while_space(bytes, end, len)
		{
			first: text_of(List.sublist(bytes, { start: start, len: end - start })),
			rest: if after < len { text_of(List.sublist(bytes, { start: after, len: len - after })) } else { "" },
		}
	}

	skip_while_space : List(U8), U64, U64 -> U64
	skip_while_space = |bytes, index, len|
		if index < len and byte_at(bytes, index) == 32 { skip_while_space(bytes, index + 1, len) } else { index }

	skip_until_space : List(U8), U64, U64 -> U64
	skip_until_space = |bytes, index, len|
		if index < len and byte_at(bytes, index) != 32 { skip_until_space(bytes, index + 1, len) } else { index }

	## `text` with ASCII spaces added in front until it is `width` bytes
	## long. Text that is already that long or longer is unchanged.
	pad_left : Str, U64 -> Str
	pad_left = |text, width| {
		len = Str.count_utf8_bytes(text)
		if len >= width { text } else { Str.concat(Str.repeat(" ", width - len), text) }
	}

	## `text` with ASCII spaces added after it until it is `width` bytes long.
	pad_right : Str, U64 -> Str
	pad_right = |text, width| {
		len = Str.count_utf8_bytes(text)
		if len >= width { text } else { Str.concat(text, Str.repeat(" ", width - len)) }
	}

	## `n` in decimal with zeros in front until it is `width` digits long, as
	## `zero_pad(7, 3) == "007"`. A longer number is written in full.
	zero_pad : U64, U64 -> Str
	zero_pad = |n, width| {
		text = n.to_str()
		len = Str.count_utf8_bytes(text)
		if len >= width { text } else { Str.concat(Str.repeat("0", width - len), text) }
	}

	## The UTF-8 text of `bytes`, or `""` when they are not valid UTF-8.
	text_of : List(U8) -> Str
	text_of = |bytes| match Str.from_utf8(bytes) {
		Ok(text) => text
		Err(_) => ""
	}

	has_suffix_bytes : List(U8), List(U8) -> Bool
	has_suffix_bytes = |haystack, needle| {
		hay_len = List.len(haystack)
		needle_len = List.len(needle)
		if needle_len > hay_len {
			Bool.False
		} else {
			offset = hay_len - needle_len
			List.fold_with_index(
				needle,
				Bool.True,
				|ok, byte, index| ok and byte_at(haystack, offset + index) == byte,
			)
		}
	}

	leading : List(U8), U64 -> U64
	leading = |bytes, index|
		if index < List.len(bytes) and is_space(byte_at(bytes, index)) {
			leading(bytes, index + 1)
		} else {
			index
		}

	trailing : List(U8), U64 -> U64
	trailing = |bytes, index|
		if index > 0 and is_space(byte_at(bytes, index - 1)) {
			trailing(bytes, index - 1)
		} else {
			index
		}

	is_space : U8 -> Bool
	is_space = |byte| byte == 32 or byte == 9 or byte == 13 or byte == 10

	byte_at : List(U8), U64 -> U8
	byte_at = |bytes, index| match List.get(bytes, index) {
		Ok(byte) => byte
		Err(_) => 0
	}
}

expect RocText.trim("  \t hello \r\n ") == "hello"
expect RocText.trim(" \t\n ") == ""
expect RocText.lowercase("AbC-123") == "abc-123"
expect RocText.uppercase("AbC-123") == "ABC-123"
expect RocText.starts_with("id://graph/1", "id://")
expect !RocText.starts_with("id", "id://")
expect RocText.drop_prefix("id://graph/1", "id://") == "graph/1"
expect RocText.ends_with("notes.md", ".md")
expect !RocText.ends_with("md", ".md")
expect RocText.drop_suffix("notes.md", ".md") == "notes"
expect RocText.drop_suffix("notes.txt", ".md") == "notes.txt"
expect RocText.is_blank(" \t\r\n ")
expect !RocText.is_blank(" x ")
expect RocText.non_empty_lines("a\n  \n\tb\n") == ["a", "\tb"]
expect RocText.canonical_u64("0") == Ok(0)
expect RocText.canonical_u64("18446744073709551615") == Ok(18446744073709551615)
expect RocText.canonical_u64("18446744073709551616") == Err(Invalid)
expect RocText.canonical_u64("007") == Err(Invalid)
expect RocText.canonical_u64("+7") == Err(Invalid)
expect RocText.canonical_u64(" 7") == Err(Invalid)
expect RocText.canonical_u64("") == Err(Invalid)
expect RocText.digits_u64_or("0042", 12, 9) == 42
expect RocText.digits_u64_or("123456789012", 12, 9) == 123456789012
expect RocText.digits_u64_or("1234567890123", 12, 9) == 9
expect RocText.digits_u64_or("9999999999999999999", 40, 9) == 9999999999999999999
expect RocText.digits_u64_or("18446744073709551615", 40, 9) == 9
expect RocText.digits_u64_or("-1", 12, 9) == 9
expect RocText.digits_u64_or("", 12, 9) == 9
expect RocText.escape_line("50% off\tnow\n") == "50%25 off%09now%0A"
expect RocText.unescape_line("50%25 off%09now%0a") == Ok("50% off\tnow\n")
expect RocText.unescape_line(RocText.escape_line("a\u(1F)b%c")) == Ok("a\u(1F)b%c")
expect RocText.unescape_line("bad%4") == Err(BadEncoding)
expect RocText.unescape_line("bad%zz") == Err(BadEncoding)
expect RocText.unescape_line("%FF") == Err(BadEncoding)
expect RocText.split_first_word("  join   #roc now ") == { first: "join", rest: "#roc now " }
expect RocText.split_first_word("quit") == { first: "quit", rest: "" }
expect RocText.split_first_word("   ") == { first: "", rest: "" }
expect RocText.split_first_word("a\tb c") == { first: "a\tb", rest: "c" }
expect RocText.pad_left("7", 3) == "  7" and RocText.pad_left("1234", 3) == "1234"
expect RocText.pad_right("ab", 4) == "ab  " and RocText.pad_right("abcd", 2) == "abcd"
expect RocText.zero_pad(7, 3) == "007" and RocText.zero_pad(12345, 3) == "12345" and RocText.zero_pad(0, 1) == "0"
expect RocText.trim("  hello\t\n") == "hello"
expect RocText.trim("   \r\n\t ") == ""
expect RocText.trim_start("  \thello  ") == "hello  "
expect RocText.trim_start("   ") == ""
expect RocText.trim_end("  hello\t\r\n") == "  hello"
expect RocText.trim_end("   ") == ""
expect RocText.is_blank("") == Bool.True
expect RocText.is_blank(" \t\r\n ") == Bool.True
expect RocText.is_blank("  x  ") == Bool.False
expect RocText.lowercase("Roc-World 123!") == "roc-world 123!"
expect RocText.uppercase("Roc-World 123!") == "ROC-WORLD 123!"
expect RocText.starts_with("roc-world", "roc-") == Bool.True
expect RocText.starts_with("roc", "roc-world") == Bool.False
expect RocText.drop_prefix("roc-world", "roc-") == "world"
expect RocText.drop_prefix("roc-world", "foo-") == "roc-world"
expect RocText.ends_with("roc-world", "-world") == Bool.True
expect RocText.ends_with("roc-world", "") == Bool.True
expect RocText.ends_with("roc", "roc-world") == Bool.False
expect RocText.drop_suffix("roc-world", "-world") == "roc"
expect RocText.drop_suffix("roc-world", "-nope") == "roc-world"
expect RocText.drop_suffix("roc-world", "") == "roc-world"
expect RocText.join_lines(RocText.lines("a\nb\n")) == "a\nb\n"
