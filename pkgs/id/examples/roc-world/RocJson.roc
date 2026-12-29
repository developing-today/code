## A small, dependency-free JSON value type for portable world programs.
## Number stores the exact JSON number lexeme, avoiding implicit float loss.
##
## ABI contract (`ABI.md`, Capability protocol): `RocJson` is a pure
## platform module exposed to Roc source (not a runtime capability
## provider) for UTF-8 JSON payloads crossing `plaza_wants`,
## `plaza_records`, `plaza_update`, and `plaza_snapshot` / `plaza_restore`.
## Default bounds: `max_input_bytes = 65536`, `max_output_bytes = 65536`,
## `max_nesting_depth = 64` (use `decode_bounded` / `encode_document` for
## host-bounded local documents). Exposed by `platform.roc`,
## `platform-pure.roc`, `platform-no-caps.roc`, and `package.roc`.
DecodeError := [InvalidJson, InputTooLarge, NestingTooDeep, OutputTooLarge, InvalidNumber, MissingField, WrongType]

decode_error_code : DecodeError -> U8
decode_error_code = |error| match error {
	DecodeError.InvalidJson => 0
	DecodeError.InputTooLarge => 1
	DecodeError.NestingTooDeep => 2
	DecodeError.OutputTooLarge => 3
	DecodeError.InvalidNumber => 4
	DecodeError.MissingField => 5
	DecodeError.WrongType => 6
}

Outcome(a) := [Ok(a), Err(DecodeError)].{
	is_ok : Outcome(a) -> Bool
	is_ok = |outcome| match outcome {
		Ok(_) => Bool.True
		Err(_) => Bool.False
	}

	error_is : Outcome(a), DecodeError -> Bool
	error_is = |outcome, wanted| match outcome {
		Ok(_) => Bool.False
		Err(error) => decode_error_code(error) == decode_error_code(wanted)
	}

	value_or : Outcome(a), a -> a
	value_or = |outcome, fallback| match outcome {
		Ok(value) => value
		Err(_) => fallback
	}
}

RocJson := [Null, Bool(Bool), Number(Str), String(Str), Array(List(RocJson)), Object(List({ key : Str, value : RocJson }))].{
	max_input_bytes : U64
	max_input_bytes = 65536
	max_output_bytes : U64
	max_output_bytes = 65536
	max_nesting_depth : U64
	max_nesting_depth = 64

	decode : Str -> Outcome(RocJson)
	decode = |text| decode_bounded(text, max_input_bytes)

	## Explicit input byte budget for host contracts such as local snapshots.
	## The normal depth limit still applies.
	decode_bounded : Str, U64 -> Outcome(RocJson)
	decode_bounded = |text, limit| {
		bytes = Str.to_utf8(text)
		if List.len(bytes) > limit {
			Err(DecodeError.InputTooLarge)
		} else {
			match parse_value(bytes, skip_space(bytes, 0), 0) {
				Ok(parsed) =>
					if skip_space(bytes, parsed.next) == List.len(bytes) {
						Ok(parsed.value)
					} else {
						Err(DecodeError.InvalidJson)
					}
				Err(error) => Err(error)
			}
		}
	}

	## Encode complete local documents. The host owns the outer storage
	## limit. Preserve validation of numbers and nesting depth.
	encode_document : RocJson -> Outcome(Str)
	encode_document = |value| encode_value(value, 0)

	encode : RocJson -> Outcome(Str)
	encode = |value| match encode_document(value) {
		Err(error) => Err(error)
		Ok(text) =>
			if List.len(Str.to_utf8(text)) > max_output_bytes {
				Err(DecodeError.OutputTooLarge)
			} else {
				Ok(text)
			}
	}

	get : RocJson, Str -> Outcome(RocJson)
	get = |value, key| match value {
		Object(fields) => find_field(fields, key)
		_ => Err(DecodeError.WrongType)
	}

	as_string : RocJson -> Outcome(Str)
	as_string = |value| match value {
		String(text) => Ok(text)
		_ => Err(DecodeError.WrongType)
	}

	as_number : RocJson -> Outcome(Str)
	as_number = |value| match value {
		Number(text) => Ok(text)
		_ => Err(DecodeError.WrongType)
	}

	as_bool : RocJson -> Outcome(Bool)
	as_bool = |value| match value {
		Bool(boolean) => Ok(boolean)
		_ => Err(DecodeError.WrongType)
	}

	as_array : RocJson -> Outcome(List(RocJson))
	as_array = |value| match value {
		Array(items) => Ok(items)
		_ => Err(DecodeError.WrongType)
	}

	as_object : RocJson -> Outcome(List({ key : Str, value : RocJson }))
	as_object = |value| match value {
		Object(fields) => Ok(fields)
		_ => Err(DecodeError.WrongType)
	}

	## Whether the JSON value is `null`.
	is_null : RocJson -> Bool
	is_null = |value| match value {
		Null => Bool.True
		_ => Bool.False
	}

	## Whether `value` is an object containing `key`.
	has_key : RocJson, Str -> Bool
	has_key = |value, key| Outcome.is_ok(get(value, key))

	## Field names of a JSON object in document order, or `[]` for non-objects.
	keys : RocJson -> List(Str)
	keys = |value| match value {
		Object(fields) => List.map(fields, |field| field.key)
		_ => []
	}

	## Look up `key` on a JSON object and require a string value.
	get_string : RocJson, Str -> Outcome(Str)
	get_string = |value, key| match get(value, key) {
		Ok(found) => as_string(found)
		Err(error) => Err(error)
	}

	## Look up `key` on a JSON object and require a number lexeme.
	get_number : RocJson, Str -> Outcome(Str)
	get_number = |value, key| match get(value, key) {
		Ok(found) => as_number(found)
		Err(error) => Err(error)
	}

	## Look up `key` on a JSON object and require a boolean value.
	get_bool : RocJson, Str -> Outcome(Bool)
	get_bool = |value, key| match get(value, key) {
		Ok(found) => as_bool(found)
		Err(error) => Err(error)
	}

	## Look up `key` on a JSON object and require an array value.
	get_array : RocJson, Str -> Outcome(List(RocJson))
	get_array = |value, key| match get(value, key) {
		Ok(found) => as_array(found)
		Err(error) => Err(error)
	}

	## Look up `key` on a JSON object and require a nested object value.
	get_object : RocJson, Str -> Outcome(List({ key : Str, value : RocJson }))
	get_object = |value, key| match get(value, key) {
		Ok(found) => as_object(found)
		Err(error) => Err(error)
	}

	## The member at `key`, or `Null` when the key is missing or `value` is
	## not an object.
	get_or_null : RocJson, Str -> RocJson
	get_or_null = |value, key| match get(value, key) {
		Ok(found) => found
		Err(_) => Null
	}

	## A JSON array of strings.
	from_strings : List(Str) -> RocJson
	from_strings = |items| Array(List.map(items, |item| String(item)))

	## Look up `key` and read its number with `U64.from_str`, or `fallback`
	## when the key is missing, the member is not a number, or its text is not
	## a U64. Unlike `get_u64_or` this has no digit limit.
	get_number_u64_or : RocJson, Str, U64 -> U64
	get_number_u64_or = |value, key, fallback| match get_number(value, key) {
		Ok(text) => match U64.from_str(text) {
			Ok(n) => n
			Err(_) => fallback
		}
		Err(_) => fallback
	}

	## Whether `key` holds a number that `U64.from_str` reads, the test
	## `get_number_u64_or` applies before it falls back.
	has_number_u64 : RocJson, Str -> Bool
	has_number_u64 = |value, key| match get_number(value, key) {
		Ok(text) => match U64.from_str(text) {
			Ok(_) => Bool.True
			Err(_) => Bool.False
		}
		Err(_) => Bool.False
	}

	## A number value read with `U64.from_str`, or `fallback` for any other
	## value or a number that is not a U64.
	as_number_u64_or : RocJson, U64 -> U64
	as_number_u64_or = |value, fallback| match as_number(value) {
		Ok(text) => match U64.from_str(text) {
			Ok(n) => n
			Err(_) => fallback
		}
		Err(_) => fallback
	}

	## Look up `key` and return its string, or `fallback` when the key is
	## missing, the value is not an object, or the member is another type.
	get_string_or : RocJson, Str, Str -> Str
	get_string_or = |value, key, fallback| match get_string(value, key) {
		Ok(found) => found
		Err(_) => fallback
	}

	## Look up `key` and return its boolean, or `fallback` otherwise.
	get_bool_or : RocJson, Str, Bool -> Bool
	get_bool_or = |value, key, fallback| match get_bool(value, key) {
		Ok(found) => found
		Err(_) => fallback
	}

	## Look up `key` and return its array items as strings, with "" for an
	## item that is not a string, or `fallback` when the key is missing or
	## the member is not an array.
	get_strings_or : RocJson, Str, List(Str) -> List(Str)
	get_strings_or = |value, key, fallback| match get_array(value, key) {
		Ok(items) => List.map(items, |item| as_string_or(item, ""))
		Err(_) => fallback
	}

	## Look up `key` and return its array items, or `fallback` otherwise.
	get_array_or : RocJson, Str, List(RocJson) -> List(RocJson)
	get_array_or = |value, key, fallback| match get_array(value, key) {
		Ok(found) => found
		Err(_) => fallback
	}

	## Read string entries in order, skipping all non-strings. A missing or
	## non-array member gives an empty list; empty strings are retained.
	get_strings : RocJson, Str -> List(Str)
	get_strings = |value, key| List.fold(get_array_or(value, key, []), [], |acc, item| match as_string(item) {
		Ok(text) => List.append(acc, text)
		Err(_) => acc
	})

	## Look up `key` and read its number as a U64: one to twelve ASCII digits
	## and nothing else. A missing key, another type, a sign, a fraction, an
	## exponent or a longer number returns `fallback`.
	get_u64_or : RocJson, Str, U64 -> U64
	get_u64_or = |value, key, fallback| match get_number(value, key) {
		Ok(text) => u64_lexeme_or(Str.to_utf8(text), fallback)
		Err(_) => fallback
	}

	## Look up `key` and read its number as one to `max_digits` ASCII digits
	## (19 at most, which always fit in U64), or `fallback` for a missing key,
	## another type, a sign, a fraction, an exponent or more digits.
	get_digits_u64_or : RocJson, Str, U64, U64 -> U64
	get_digits_u64_or = |value, key, max_digits, fallback| match get_number(value, key) {
		Ok(text) => digits_or(Str.to_utf8(text), if max_digits < 19 { max_digits } else { 19 }, fallback)
		Err(_) => fallback
	}

	digits_or : List(U8), U64, U64 -> U64
	digits_or = |bytes, limit, fallback|
		if List.is_empty(bytes) or List.len(bytes) > limit or !List.all(bytes, |b| b >= 48 and b <= 57) {
			fallback
		} else {
			List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64())
		}

	u64_lexeme_or : List(U8), U64 -> U64
	u64_lexeme_or = |bytes, fallback|
		if List.is_empty(bytes) or List.len(bytes) > 12 or !List.all(bytes, |b| b >= 48 and b <= 57) {
			fallback
		} else {
			List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64())
		}

	## A string value's text, or `fallback` for any other value.
	as_string_or : RocJson, Str -> Str
	as_string_or = |value, fallback| match as_string(value) {
		Ok(found) => found
		Err(_) => fallback
	}

	## Set member `key` of the JSON object text `text` to `value`, replacing a
	## member of that name, and encode the result. Text that is not a JSON
	## object, or a result too large to encode, comes back unchanged. Apps use
	## it to keep a status line in a snapshot body (#32066).
	with_field : Str, Str, RocJson -> Str
	with_field = |text, key, value| match decode(text) {
		Ok(Object(fields)) => encode_or(Object(List.append(List.drop_if(fields, |field| field.key == key), { key, value })), text)
		_ => text
	}

	## The string member `key` of the JSON object text `text`, or `fallback`
	## when the text is not an object or the member is missing or not a string.
	string_field_or : Str, Str, Str -> Str
	string_field_or = |text, key, fallback| match decode(text) {
		Ok(doc) => get_string_or(doc, key, fallback)
		Err(_) => fallback
	}

	## Encode `value`, or return `fallback` when it is too large or too deep.
	encode_or : RocJson, Str -> Str
	encode_or = |value, fallback| match encode(value) {
		Ok(text) => text
		Err(_) => fallback
	}

	parse_value : List(U8), U64, U64 -> Outcome({ value : RocJson, next : U64 })
	parse_value = |bytes, at, depth| {
		match byte_at(bytes, at) {
			110 => parse_literal(bytes, at, "null", Null)
			116 => parse_literal(bytes, at, "true", Bool(Bool.True))
			102 => parse_literal(bytes, at, "false", Bool(Bool.False))
			34 => match parse_string(bytes, at + 1, []) {
				Ok(parsed) => Ok({ value: String(parsed.text), next: parsed.next })
				Err(error) => Err(error)
			}
			91 =>
				if depth >= max_nesting_depth {
					Err(DecodeError.NestingTooDeep)
				} else {
					parse_array(bytes, at + 1, [], depth + 1)
				}
			123 =>
				if depth >= max_nesting_depth {
					Err(DecodeError.NestingTooDeep)
				} else {
					parse_object(bytes, at + 1, [], depth + 1)
				}
			45 => parse_number(bytes, at)
			c if c >= 48 and c <= 57 => parse_number(bytes, at)
			_ => Err(DecodeError.InvalidJson)
		}
	}

	parse_literal : List(U8), U64, Str, RocJson -> Outcome({ value : RocJson, next : U64 })
	parse_literal = |bytes, at, literal, value| {
		wanted = Str.to_utf8(literal)
		if bytes_match(bytes, at, wanted, 0) {
			Ok({ value: value, next: at + List.len(wanted) })
		} else {
			Err(DecodeError.InvalidJson)
		}
	}

	parse_array : List(U8), U64, List(RocJson), U64 -> Outcome({ value : RocJson, next : U64 })
	parse_array = |bytes, at, items, depth| {
		pos = skip_space(bytes, at)
		if byte_at(bytes, pos) == 93 {
			Ok({ value: Array(items), next: pos + 1 })
		} else {
			match parse_value(bytes, pos, depth) {
				Err(error) => Err(error)
				Ok(parsed) => {
					more = List.append(items, parsed.value)
					after = skip_space(bytes, parsed.next)
					if byte_at(bytes, after) == 44 {
						parse_array(bytes, after + 1, more, depth)
					} else if byte_at(bytes, after) == 93 {
						Ok({ value: Array(more), next: after + 1 })
					} else {
						Err(DecodeError.InvalidJson)
					}
				}
			}
		}
	}

	parse_object : List(U8), U64, List({ key : Str, value : RocJson }), U64 -> Outcome({ value : RocJson, next : U64 })
	parse_object = |bytes, at, fields, depth| {
		pos = skip_space(bytes, at)
		if byte_at(bytes, pos) == 125 {
			Ok({ value: Object(fields), next: pos + 1 })
		} else if byte_at(bytes, pos) != 34 {
			Err(DecodeError.InvalidJson)
		} else {
			match parse_string(bytes, pos + 1, []) {
				Err(error) => Err(error)
				Ok(key) => {
					colon = skip_space(bytes, key.next)
					if byte_at(bytes, colon) != 58 {
						Err(DecodeError.InvalidJson)
					} else {
						value_at = skip_space(bytes, colon + 1)
						match parse_value(bytes, value_at, depth) {
							Err(error) => Err(error)
							Ok(parsed) => {
								more = List.append(fields, { key: key.text, value: parsed.value })
								after = skip_space(bytes, parsed.next)
								if byte_at(bytes, after) == 44 {
									parse_object(bytes, after + 1, more, depth)
								} else if byte_at(bytes, after) == 125 {
									Ok({ value: Object(more), next: after + 1 })
								} else {
									Err(DecodeError.InvalidJson)
								}
							}
						}
					}
				}
			}
		}
	}

	parse_string : List(U8), U64, List(U8) -> Outcome({ text : Str, next : U64 })
	parse_string = |bytes, at, out| {
		c = byte_at(bytes, at)
		if c == 34 {
			match Str.from_utf8(out) {
				Ok(text) => Ok({ text: text, next: at + 1 })
				Err(_) => Err(DecodeError.InvalidJson)
			}
		} else if c == 92 {
			escaped = byte_at(bytes, at + 1)
			if escaped == 34 or escaped == 92 or escaped == 47 {
				parse_string(bytes, at + 2, List.append(out, escaped))
			} else if escaped == 98 {
				parse_string(bytes, at + 2, List.append(out, 8))
			} else if escaped == 102 {
				parse_string(bytes, at + 2, List.append(out, 12))
			} else if escaped == 110 {
				parse_string(bytes, at + 2, List.append(out, 10))
			} else if escaped == 114 {
				parse_string(bytes, at + 2, List.append(out, 13))
			} else if escaped == 116 {
				parse_string(bytes, at + 2, List.append(out, 9))
			} else if escaped == 117 {
				match parse_unicode(bytes, at + 2) {
					Ok(decoded) => parse_string(bytes, decoded.next, append_codepoint(out, decoded.codepoint))
					Err(error) => Err(error)
				}
			} else {
				Err(DecodeError.InvalidJson)
			}
		} else if c < 32 or at >= List.len(bytes) {
			Err(DecodeError.InvalidJson)
		} else {
			parse_string(bytes, at + 1, List.append(out, c))
		}
	}

	parse_unicode : List(U8), U64 -> Outcome({ codepoint : U64, next : U64 })
	parse_unicode = |bytes, at| match read_hex4(bytes, at, 0, 0) {
		Err(error) => Err(error)
		Ok(first) =>
			if first.value >= 55296 and first.value <= 56319 {
				if byte_at(bytes, first.next) == 92 and byte_at(bytes, first.next + 1) == 117 {
					match read_hex4(bytes, first.next + 2, 0, 0) {
						Ok(second) if second.value >= 56320 and second.value <= 57343 =>
							Ok({ codepoint: 65536 + (first.value - 55296) * 1024 + (second.value - 56320), next: second.next })
						_ => Err(DecodeError.InvalidJson)
					}
				} else {
					Err(DecodeError.InvalidJson)
				}
			} else if first.value >= 56320 and first.value <= 57343 {
				Err(DecodeError.InvalidJson)
			} else {
				Ok({ codepoint: first.value, next: first.next })
			}
	}

	read_hex4 : List(U8), U64, U64, U64 -> Outcome({ value : U64, next : U64 })
	read_hex4 = |bytes, at, count, value| {
		if count == 4 {
			Ok({ value: value, next: at })
		} else {
			digit = hex_value(byte_at(bytes, at))
			if digit == 255 {
				Err(DecodeError.InvalidJson)
			} else {
				read_hex4(bytes, at + 1, count + 1, value * 16 + digit)
			}
		}
	}

	hex_value : U8 -> U64
	hex_value = |c| if c >= 48 and c <= 57 {
		(c - 48).to_u64()
	} else if c >= 65 and c <= 70 {
		(c - 55).to_u64()
	} else if c >= 97 and c <= 102 {
		(c - 87).to_u64()
	} else {
		255
	}

	append_codepoint : List(U8), U64 -> List(U8)
	append_codepoint = |out, cp| {
		if cp <= 127 {
			List.append(out, u64_to_u8(cp))
		} else if cp <= 2047 {
			List.append(List.append(out, u64_to_u8(192 + cp / 64)), u64_to_u8(128 + cp % 64))
		} else if cp <= 65535 {
			List.append(List.append(List.append(out, u64_to_u8(224 + cp / 4096)), u64_to_u8(128 + (cp / 64) % 64)), u64_to_u8(128 + cp % 64))
		} else {
			List.append(List.append(List.append(List.append(out, u64_to_u8(240 + cp / 262144)), u64_to_u8(128 + (cp / 4096) % 64)), u64_to_u8(128 + (cp / 64) % 64)), u64_to_u8(128 + cp % 64))
		}
	}

	u64_to_u8 : U64 -> U8
	u64_to_u8 = |number| u64_to_u8_help(number, 0)

	u64_to_u8_help : U64, U8 -> U8
	u64_to_u8_help = |remaining, value| {
		if remaining == 0 {
			value
		} else {
			u64_to_u8_help(remaining - 1, value + 1)
		}
	}

	parse_number : List(U8), U64 -> Outcome({ value : RocJson, next : U64 })
	parse_number = |bytes, at| {
		end = number_end(bytes, at)
		lexeme = bytes_to_str(List.sublist(bytes, { start: at, len: end - at }))
		if end == at or !valid_number(Str.to_utf8(lexeme)) {
			Err(DecodeError.InvalidJson)
		} else {
			Ok({ value: Number(lexeme), next: end })
		}
	}

	number_end : List(U8), U64 -> U64
	number_end = |bytes, at| {
		c = byte_at(bytes, at)
		if (c >= 48 and c <= 57) or c == 45 or c == 43 or c == 46 or c == 69 or c == 101 {
			number_end(bytes, at + 1)
		} else {
			at
		}
	}

	valid_number : List(U8) -> Bool
	valid_number = |bytes| {
		len = List.len(bytes)
		start = if byte_at(bytes, 0) == 45 {
			1
		} else {
			0
		}
		integer_end = if byte_at(bytes, start) == 48 {
			start + 1
		} else if byte_at(bytes, start) >= 49 and byte_at(bytes, start) <= 57 {
			digits_end(bytes, start)
		} else {
			start
		}
		has_integer = integer_end > start
		fraction_end = if byte_at(bytes, integer_end) == 46 and is_digit(byte_at(bytes, integer_end + 1)) {
			digits_end(bytes, integer_end + 1)
		} else {
			integer_end
		}
		has_fraction = fraction_end > integer_end
		exponent_at = fraction_end
		exponent_start = if byte_at(bytes, exponent_at) == 69 or byte_at(bytes, exponent_at) == 101 {
			if byte_at(bytes, exponent_at + 1) == 43 or byte_at(bytes, exponent_at + 1) == 45 {
				exponent_at + 2
			} else {
				exponent_at + 1
			}
		} else {
			exponent_at
		}
		exponent_end = if exponent_start > exponent_at and is_digit(byte_at(bytes, exponent_start)) {
			digits_end(bytes, exponent_start)
		} else {
			exponent_at
		}
		has_exponent = exponent_end > exponent_at
		has_integer and (integer_end == start + 1 or byte_at(bytes, start) != 48 or integer_end == start + 1) and (fraction_end == integer_end or has_fraction) and (exponent_end == exponent_at or has_exponent) and exponent_end == len
	}

	digits_end : List(U8), U64 -> U64
	digits_end = |bytes, at| if is_digit(byte_at(bytes, at)) {
		digits_end(bytes, at + 1)
	} else {
		at
	}

	is_digit : U8 -> Bool
	is_digit = |c| c >= 48 and c <= 57

	find_field : List({ key : Str, value : RocJson }), Str -> Outcome(RocJson)
	find_field = |fields, key| match List.first(List.keep_if(fields, |field| field.key == key)) {
		Ok(field) => Ok(field.value)
		Err(_) => Err(DecodeError.MissingField)
	}

	encode_value : RocJson, U64 -> Outcome(Str)
	encode_value = |value, depth| match value {
		Null => Ok("null")
		Bool(boolean) => Ok(
			if boolean {
				"true"
			} else {
				"false"
			},
		)
		Number(text) =>
			if valid_number(Str.to_utf8(text)) {
				Ok(text)
			} else {
				Err(DecodeError.InvalidNumber)
			}
		String(text) => Ok(quote(text))
		Array(items) =>
			if depth >= max_nesting_depth {
				Err(DecodeError.NestingTooDeep)
			} else {
				match encode_values(items, depth + 1, []) {
					Ok(encoded) => Ok(Str.concat("[", Str.concat(Str.join_with(encoded, ","), "]")))
					Err(error) => Err(error)
				}
			}
		Object(fields) =>
			if depth >= max_nesting_depth {
				Err(DecodeError.NestingTooDeep)
			} else {
				match encode_fields(fields, depth + 1, []) {
					Ok(encoded) => Ok(Str.concat("{", Str.concat(Str.join_with(encoded, ","), "}")))
					Err(error) => Err(error)
				}
			}
	}

	encode_values : List(RocJson), U64, List(Str) -> Outcome(List(Str))
	encode_values = |values, depth, encoded| match List.first(values) {
		Err(_) => Ok(encoded)
		Ok(value) => match encode_value(value, depth) {
			Err(error) => Err(error)
			Ok(text) => encode_values(List.drop_first(values, 1), depth, List.append(encoded, text))
		}
	}

	encode_fields : List({ key : Str, value : RocJson }), U64, List(Str) -> Outcome(List(Str))
	encode_fields = |fields, depth, encoded| match List.first(fields) {
		Err(_) => Ok(encoded)
		Ok(field) => match encode_value(field.value, depth) {
			Err(error) => Err(error)
			Ok(text) => {
				pair = Str.concat(quote(field.key), Str.concat(":", text))
				encode_fields(List.drop_first(fields, 1), depth, List.append(encoded, pair))
			}
		}
	}

	quote : Str -> Str
	quote = |text| {
		escaped = List.fold(
			Str.to_utf8(text),
			[],
			|out, byte| {
				chunk = if byte == 34 {
					[92, 34]
				} else if byte == 92 {
					[92, 92]
				} else if byte == 8 {
					[92, 98]
				} else if byte == 9 {
					[92, 116]
				} else if byte == 10 {
					[92, 110]
				} else if byte == 12 {
					[92, 102]
				} else if byte == 13 {
					[92, 114]
				} else if byte < 32 {
					[92, 117, 48, 48, hex_digit(byte / 16), hex_digit(byte % 16)]
				} else {
					[byte]
				}
				List.fold(chunk, out, |acc, c| List.append(acc, c))
			},
		)
		Str.concat("\"", Str.concat(bytes_to_str(escaped), "\""))
	}

	hex_digit : U8 -> U8
	hex_digit = |value| if value < 10 {
		48 + value
	} else {
		87 + value
	}

	bytes_to_str : List(U8) -> Str
	bytes_to_str = |bytes| match Str.from_utf8(bytes) {
		Ok(text) => text
		Err(_) => ""
	}

	byte_at : List(U8), U64 -> U8
	byte_at = |bytes, at| List.get(bytes, at) ?? 0

	skip_space : List(U8), U64 -> U64
	skip_space = |bytes, at| {
		c = byte_at(bytes, at)
		if c == 32 or c == 9 or c == 10 or c == 13 {
			skip_space(bytes, at + 1)
		} else {
			at
		}
	}

	bytes_match : List(U8), U64, List(U8), U64 -> Bool
	bytes_match = |bytes, at, wanted, i| {
		if i == List.len(wanted) {
			Bool.True
		} else if byte_at(bytes, at + i) == byte_at(wanted, i) {
			bytes_match(bytes, at, wanted, i + 1)
		} else {
			Bool.False
		}
	}

	decoded_as : Str, RocJson -> Bool
	decoded_as = |text, expected| match decode(text) {
		Ok(value) => same_json(value, expected)
		Err(_) => Bool.False
	}

	same_json : RocJson, RocJson -> Bool
	same_json = |left, right| match encode(left) {
		Err(_) => Bool.False
		Ok(left_text) => match encode(right) {
			Err(_) => Bool.False
			Ok(right_text) => left_text == right_text
		}
	}

	invalid_encoding : RocJson, DecodeError -> Bool
	invalid_encoding = |value, wanted| match encode(value) {
		Err(error) => decode_error_code(error) == decode_error_code(wanted)
		Ok(_) => Bool.False
	}

	depth_text : U64 -> Str
	depth_text = |depth| Str.concat(Str.join_with(List.repeat("[", depth), ""), Str.concat("0", Str.join_with(List.repeat("]", depth), "")))

	object_depth_text : U64 -> Str
	object_depth_text = |depth| Str.concat(Str.join_with(List.repeat("{\"a\":", depth), ""), Str.concat("0", Str.join_with(List.repeat("}", depth), "")))

	input_with_padding : U64 -> Str
	input_with_padding = |padding| {
		bytes = List.concat(Str.to_utf8("null"), List.repeat(32, padding))
		bytes_to_str(bytes)
	}

	decode_error_is : Str, DecodeError -> Bool
	decode_error_is = |text, wanted| match decode(text) {
		Err(error) => decode_error_code(error) == decode_error_code(wanted)
		Ok(_) => Bool.False
	}

	nested_value : U64, RocJson -> RocJson
	nested_value = |depth, value| if depth == 0 {
		value
	} else {
		nested_value(depth - 1, RocJson.Array([value]))
	}

	nested_object_value : U64, RocJson -> RocJson
	nested_object_value = |depth, value| if depth == 0 {
		value
	} else {
		nested_object_value(depth - 1, RocJson.Object([{ key: "a", value: value }]))
	}

	encoded_as : RocJson, Str -> Bool
	encoded_as = |value, expected| match encode(value) {
		Ok(text) => text == expected
		Err(_) => Bool.False
	}

	round_trip_matches : RocJson -> Bool
	round_trip_matches = |value| match encode(value) {
		Ok(text) => decoded_as(text, value)
		Err(_) => Bool.False
	}

	exceeds_depth : RocJson -> Bool
	exceeds_depth = |value| match encode(value) {
		Err(DecodeError.NestingTooDeep) => Bool.True
		_ => Bool.False
	}

	too_large : Str -> Bool
	too_large = |text| match decode(text) {
		Err(DecodeError.InputTooLarge) => Bool.True
		_ => Bool.False
	}

	too_deep : Str -> Bool
	too_deep = |text| match decode(text) {
		Err(DecodeError.NestingTooDeep) => Bool.True
		_ => Bool.False
	}

	output_too_large : RocJson -> Bool
	output_too_large = |value| match encode(value) {
		Err(DecodeError.OutputTooLarge) => Bool.True
		_ => Bool.False
	}

	invalid : Str -> Bool
	invalid = |text| match decode(text) {
		Ok(_) => Bool.False
		Err(DecodeError.InvalidJson) => Bool.True
		Err(_) => Bool.False
	}

}

expect RocJson.encoded_as(RocJson.String("a\"\\\n\u(1)"), "\"a\\\"\\\\\\n\\u0001\"")
expect RocJson.decoded_as("{\"outer\":[null,true,{\"n\":-12.5e+2,\"s\":\"quote: \\\" slash: \\\\ tab:\\t line:\\n\"}]}", RocJson.Object([{ key: "outer", value: RocJson.Array([RocJson.Null, RocJson.Bool(Bool.True), RocJson.Object([{ key: "n", value: RocJson.Number("-12.5e+2") }, { key: "s", value: RocJson.String("quote: \" slash: \\ tab:\t line:\n") }])]) }]))
expect RocJson.decoded_as("\"\\uD83D\\uDE03\"", RocJson.String("😃"))
expect RocJson.invalid("[1,")
expect RocJson.invalid("{\"x\":\"unfinished}")
expect RocJson.invalid("true false")
expect RocJson.invalid("01")
expect RocJson.invalid("1e+")
expect Outcome.is_ok(RocJson.get(RocJson.Object([{ key: "items", value: RocJson.Array([RocJson.String("ok")]) }]), "items"))
expect Outcome.error_is(RocJson.get(RocJson.Object([]), "absent"), DecodeError.MissingField)
expect Outcome.value_or(RocJson.as_string(RocJson.String("ok")), "") == "ok"
expect Outcome.is_ok(RocJson.as_string(RocJson.String("ok")))
expect Outcome.error_is(RocJson.as_string(RocJson.Number("1")), DecodeError.WrongType)
expect Outcome.error_is(RocJson.as_bool(RocJson.String("no")), DecodeError.WrongType)
round_trip_sample = RocJson.Array([RocJson.Null, RocJson.Bool(Bool.False), RocJson.Number("0.125"), RocJson.String("x\u(8)\t\\\""), RocJson.Object([{ key: "k", value: RocJson.Array([]) }])])
expect RocJson.round_trip_matches(round_trip_sample)
expect RocJson.invalid_encoding(RocJson.Number("01"), DecodeError.InvalidNumber)
expect RocJson.invalid_encoding(RocJson.Object([{ key: "n", value: RocJson.Number("1e+") }]), DecodeError.InvalidNumber)
expect RocJson.encoded_as(RocJson.Number("-0.25E+3"), "-0.25E+3")
expect RocJson.decoded_as(RocJson.depth_text(64), RocJson.nested_value(64, RocJson.Number("0")))
expect RocJson.too_deep(RocJson.depth_text(65))
expect RocJson.decoded_as(RocJson.object_depth_text(64), RocJson.nested_object_value(64, RocJson.Number("0")))
expect RocJson.too_deep(RocJson.object_depth_text(65))
expect RocJson.decoded_as(RocJson.input_with_padding(65532), RocJson.Null)
expect RocJson.too_large(RocJson.input_with_padding(65533))
expect RocJson.round_trip_matches(RocJson.nested_value(64, RocJson.Null))
expect RocJson.exceeds_depth(RocJson.nested_value(65, RocJson.Null))
expect RocJson.round_trip_matches(RocJson.nested_object_value(64, RocJson.Null))
expect RocJson.exceeds_depth(RocJson.nested_object_value(65, RocJson.Null))
expect RocJson.output_too_large(RocJson.String(RocJson.bytes_to_str(List.repeat(65, 65535))))

# The same UTF-8 string occupies four bytes including the two quotes.
expect Outcome.is_ok(RocJson.decode_bounded("\"é\"", 4))
expect Outcome.error_is(RocJson.decode_bounded("\"é\"", 3), DecodeError.InputTooLarge)
expect Outcome.is_ok(RocJson.decode_bounded(RocJson.input_with_padding(65533), 65537))
expect Outcome.is_ok(RocJson.encode_document(RocJson.String(RocJson.bytes_to_str(List.repeat(65, 65535)))))
expect Outcome.error_is(RocJson.decode_bounded(RocJson.depth_text(65), 1048576), DecodeError.NestingTooDeep)
expect Outcome.error_is(RocJson.encode_document(RocJson.nested_value(65, RocJson.Null)), DecodeError.NestingTooDeep)
expect Outcome.error_is(RocJson.encode_document(RocJson.Number("01")), DecodeError.InvalidNumber)

# Typed object accessors and predicates
expect RocJson.is_null(RocJson.Null)
expect !RocJson.is_null(RocJson.Bool(Bool.False))
expect {
	obj = RocJson.Object([
		{ key: "name", value: RocJson.String("super") },
		{ key: "count", value: RocJson.Number("42") },
		{ key: "ready", value: RocJson.Bool(Bool.True) },
		{ key: "tags", value: RocJson.Array([RocJson.String("android")]) },
		{ key: "meta", value: RocJson.Object([{ key: "v", value: RocJson.Number("1") }]) },
	])
	RocJson.has_key(obj, "name")
	and !RocJson.has_key(obj, "missing")
	and RocJson.keys(obj) == ["name", "count", "ready", "tags", "meta"]
	and RocJson.keys(RocJson.Array([])) == []
	and Outcome.value_or(RocJson.get_string(obj, "name"), "") == "super"
	and Outcome.value_or(RocJson.get_number(obj, "count"), "") == "42"
	and Outcome.value_or(RocJson.get_bool(obj, "ready"), Bool.False)
	and Outcome.is_ok(RocJson.get_array(obj, "tags"))
	and Outcome.is_ok(RocJson.get_object(obj, "meta"))
	and Outcome.error_is(RocJson.get_string(obj, "missing"), DecodeError.MissingField)
	and Outcome.error_is(RocJson.get_string(obj, "count"), DecodeError.WrongType)
	and Outcome.error_is(RocJson.get_bool(obj, "name"), DecodeError.WrongType)
}

expect {
	doc = RocJson.Object([
		{ key: "n", value: RocJson.Number("1234567890123456789") },
		{ key: "big", value: RocJson.Number("12345678901234567890") },
		{ key: "neg", value: RocJson.Number("-1") },
		{ key: "s", value: RocJson.String("7") },
	])
	RocJson.get_digits_u64_or(doc, "n", 19, 0) == 1234567890123456789
	and RocJson.get_digits_u64_or(doc, "n", 5, 3) == 3
	and RocJson.get_digits_u64_or(doc, "big", 25, 3) == 3
	and RocJson.get_digits_u64_or(doc, "neg", 19, 3) == 3
	and RocJson.get_digits_u64_or(doc, "s", 19, 3) == 3
	and RocJson.get_digits_u64_or(doc, "missing", 19, 3) == 3
}

expect {
	doc = RocJson.Object([
		{ key: "name", value: RocJson.String("Ada") },
		{ key: "ok", value: RocJson.Bool(Bool.True) },
		{ key: "items", value: RocJson.Array([RocJson.Number("1"), RocJson.Number("2")]) },
	])
	RocJson.get_string_or(doc, "name", "none") == "Ada"
	and RocJson.get_string_or(doc, "ok", "none") == "none"
	and RocJson.get_string_or(doc, "missing", "none") == "none"
	and RocJson.get_string_or(RocJson.Null, "name", "none") == "none"
	and RocJson.get_bool_or(doc, "ok", Bool.False)
	and RocJson.get_bool_or(doc, "name", Bool.True)
	and List.len(RocJson.get_array_or(doc, "items", [])) == 2
	and List.is_empty(RocJson.get_array_or(doc, "name", []))
}
expect RocJson.as_string_or(RocJson.String("x"), "y") == "x" and RocJson.as_string_or(RocJson.Number("3"), "y") == "y"
expect RocJson.encode_or(RocJson.Array([RocJson.Bool(Bool.True), RocJson.Null]), "{}") == "[true,null]"
expect RocJson.encode_or(RocJson.String(Str.repeat("x", 70000)), "{}") == "{}"
expect {
	doc = RocJson.Object([
		{ key: "n", value: RocJson.Number("42") },
		{ key: "big", value: RocJson.Number("123456789012") },
		{ key: "huge", value: RocJson.Number("1234567890123") },
		{ key: "frac", value: RocJson.Number("1.5") },
		{ key: "neg", value: RocJson.Number("-3") },
		{ key: "text", value: RocJson.String("5") },
	])
	RocJson.get_u64_or(doc, "n", 9) == 42
	and RocJson.get_u64_or(doc, "big", 9) == 123456789012
	and RocJson.get_u64_or(doc, "huge", 9) == 9
	and RocJson.get_u64_or(doc, "frac", 9) == 9
	and RocJson.get_u64_or(doc, "neg", 9) == 9
	and RocJson.get_u64_or(doc, "text", 9) == 9
	and RocJson.get_u64_or(doc, "missing", 9) == 9
}
expect RocJson.encode_or(RocJson.from_strings(["a", "b\"c"]), "") == "[\"a\",\"b\\\"c\"]"
expect RocJson.encode_or(RocJson.get_or_null(RocJson.Object([{ key: "a", value: RocJson.Bool(Bool.True) }]), "a"), "") == "true"
expect RocJson.is_null(RocJson.get_or_null(RocJson.Object([]), "a")) and RocJson.is_null(RocJson.get_or_null(RocJson.Null, "a"))
expect RocJson.get_number_u64_or(RocJson.Object([{ key: "n", value: RocJson.Number("1234567890123456789") }]), "n", 7) == 1234567890123456789
expect RocJson.get_number_u64_or(RocJson.Object([{ key: "n", value: RocJson.Number("-1") }]), "n", 7) == 7
expect RocJson.get_number_u64_or(RocJson.Object([{ key: "n", value: RocJson.String("5") }]), "n", 7) == 7
expect RocJson.get_number_u64_or(RocJson.Null, "n", 7) == 7
expect RocJson.has_number_u64(RocJson.Object([{ key: "n", value: RocJson.Number("0") }]), "n")
expect !RocJson.has_number_u64(RocJson.Object([{ key: "n", value: RocJson.Number("-1") }]), "n")
expect !RocJson.has_number_u64(RocJson.Object([{ key: "n", value: RocJson.String("5") }]), "n")
expect !RocJson.has_number_u64(RocJson.Null, "n")
expect RocJson.as_number_u64_or(RocJson.Number("42"), 7) == 42
expect RocJson.as_number_u64_or(RocJson.Number("1.5"), 7) == 7
expect RocJson.as_number_u64_or(RocJson.String("42"), 7) == 7
expect RocJson.get_strings_or(RocJson.Object([{ key: "h", value: RocJson.Array([RocJson.String("a"), RocJson.Number("1")]) }]), "h", ["x"]) == ["a", ""]
expect RocJson.get_strings_or(RocJson.Object([{ key: "h", value: RocJson.String("a") }]), "h", ["x"]) == ["x"]
expect RocJson.get_strings_or(RocJson.Null, "h", []) == []

expect RocJson.with_field("{\"a\":1}", "note", RocJson.String("hi")) == "{\"a\":1,\"note\":\"hi\"}"
expect RocJson.with_field("{\"note\":\"old\",\"a\":1}", "note", RocJson.String("new")) == "{\"a\":1,\"note\":\"new\"}"
expect RocJson.with_field("[1]", "note", RocJson.String("hi")) == "[1]"
expect RocJson.string_field_or("{\"note\":\"hi\"}", "note", "") == "hi"
expect RocJson.string_field_or("{\"note\":3}", "note", "none") == "none"
expect RocJson.string_field_or("not json", "note", "none") == "none"

expect {
	doc = RocJson.Object([
		{ key: "mixed", value: RocJson.Array([RocJson.String("b"), RocJson.Number("2"), RocJson.String(""), RocJson.Null, RocJson.String("b")]) },
		{ key: "scalar", value: RocJson.String("not an array") },
	])
	RocJson.get_strings(doc, "mixed") == ["b", "", "b"]
	and RocJson.get_strings(doc, "scalar") == []
	and RocJson.get_strings(doc, "missing") == []
	and RocJson.get_strings(RocJson.Null, "mixed") == []
}
