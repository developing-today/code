## Read the pointer event that the web, world and line hosts send a game
## when a mouse button or a touch lifts:
## `{"type":"pointer","event":"release","button":"primary","is_click":true,"x":3,"y":5}`.
##
## Board and puzzle games used to read it field by field with their own
## copies of `string_field`, `number_field`, `has_numeric_field` and
## `bool_field`. `Pointer.read` reads the whole event once, the same way.
##
## ABI boundary: pure Roc JSON decoder for pointer-release events delivered
## across ./ABI.md (`plaza_update`, v1), ../roc-web-wasm/ABI.md (`web_update`, v1),
## and ../roc-stdio/platform.roc (native stdio host).
import RocJson
Pointer := {}.{
	## What a pointer event says. `release` is true only for a pointer release
	## whose `x` and `y` are both whole numbers that fit in U64; `x` and `y`
	## are 0 when missing or unreadable. `button` is "" when absent, and
	## `is_click` is false unless the host said the release was a click.
	read : RocJson -> { release : Bool, button : Str, is_click : Bool, x : U64, y : U64 }
	read = |doc| {
		x = number(doc, "x")
		y = number(doc, "y")
		{
			release: RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release" and x.found and y.found,
			button: RocJson.get_string_or(doc, "button", ""),
			is_click: RocJson.get_bool_or(doc, "is_click", Bool.False),
			x: x.value,
			y: y.value,
		}
	}

	## The release a host sends for a click with `button` ("primary" or
	## "secondary") on cell `x`, `y`. Tests feed it to `update` to play a game
	## the way the web and world hosts do.
	click : Str, U64, U64 -> Str
	click = |button, x, y| "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"${button}\",\"is_click\":true,\"x\":${x.to_str()},\"y\":${y.to_str()}}"

	## A number member read with `U64.from_str`, and whether it was one.
	number : RocJson, Str -> { found : Bool, value : U64 }
	number = |doc, key| match RocJson.get_number(doc, key) {
		Ok(text) => match U64.from_str(text) {
			Ok(n) => { found: Bool.True, value: n }
			Err(_) => { found: Bool.False, value: 0 }
		}
		Err(_) => { found: Bool.False, value: 0 }
	}
}

event : Str -> RocJson
event = |text| match RocJson.decode(text) {
	Ok(doc) => doc
	Err(_) => RocJson.Null
}

expect {
	p = Pointer.read(event("{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":3,\"y\":5}"))
	p.release and p.button == "primary" and p.is_click and p.x == 3 and p.y == 5
}

expect {
	p = Pointer.read(event("{\"type\":\"pointer\",\"event\":\"release\",\"x\":0,\"y\":12}"))
	p.release and p.button == "" and !p.is_click and p.x == 0 and p.y == 12
}

# A press, another type, or a missing or signed coordinate is not a release.
expect !Pointer.read(event("{\"type\":\"pointer\",\"event\":\"press\",\"x\":1,\"y\":1}")).release
expect !Pointer.read(event("{\"type\":\"key\",\"event\":\"release\",\"x\":1,\"y\":1}")).release
expect !Pointer.read(event("{\"type\":\"pointer\",\"event\":\"release\",\"x\":1}")).release
expect {
	p = Pointer.read(event("{\"type\":\"pointer\",\"event\":\"release\",\"x\":-1,\"y\":2}"))
	!p.release and p.x == 0 and p.y == 2
}
expect !Pointer.read(event("not json")).release

# A click reads back as the release it describes.
expect {
	p = Pointer.read(event(Pointer.click("secondary", 4, 7)))
	p.release and p.is_click and p.button == "secondary" and p.x == 4 and p.y == 7
}
