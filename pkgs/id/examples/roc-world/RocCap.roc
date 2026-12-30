## Helpers for the world capability protocol.
##
## A world program answers the server with `wants(model)`: a JSON object with
## `subscribe` and `requests`. Each request carries a program-chosen `id`; the
## server answers with `{"cap":"result","id":...,"ok":true,"value":...}` or
## `{"cap":"result","id":...,"ok":false,"error":...}`. Apps otherwise re-derive
## the same bookkeeping — ids, pending lists, result matching, argument
## documents — in every program. This module keeps that in one place.
##
## Everything here is pure; the app owns its model and decides when to send.
##
## ABI boundary: pure Roc capability-protocol helper for the `plaza_wants` /
## `roc_wants` JSON wire contract in ./ABI.md (`plaza_*`, v1) and ./platform.roc;
## defines no raw Wasm exports or FFI symbols directly.
import RocJson
RocCap := {
	next : U64,
	pending : List({ id : Str, cap : Str, document : RocJson }),
}.{
	## Active games request one logical beat. The interval controls the
	## host's scheduler; elapsed wall time is never read by simulation code.
	beat_subscription : Bool, U64 -> Str
	beat_subscription = |active, interval|
		if active {
			"{\"v\":1,\"subscribe\":[\"time.tick:${interval.to_str()}\"],\"requests\":[]}"
		} else {
			"{}"
		}

	## The line host uses a plain command. Browser and World deliver JSON.
	is_beat : Str -> Bool
	is_beat = |event|
		if event == "tick" or event == "time.tick" { Bool.True }
		else if !Str.starts_with(event, "{") or List.len(Str.to_utf8(event)) > 512 { Bool.False }
		else {
			match RocJson.decode(event) {
				Ok(doc) => string_field(doc, "cap") == "time.tick"
				Err(_) => Bool.False
			}
		}

	## A session with no outstanding requests.
	empty : RocCap
	empty = { next: 0, pending: [] }

	## Reserve the next request id under `cap`. Build the document with
	## `chat_request`/`now_request`/`players_request`/`world_request`, then pass
	## it to `attach` so `requests` can re-announce it after replay.
	issue : RocCap, Str -> { session : RocCap, id : Str }
	issue = |session, cap| {
		id = Str.concat("r", session.next.to_str())
		{
			session: {
				next: session.next + 1,
				pending: List.append(session.pending, { id: id, cap: cap, document: RocJson.Null }),
			},
			id: id,
		}
	}

	## Store the request document under its id.
	attach : RocCap, Str, RocJson -> RocCap
	attach = |session, id, document| {
		pending = List.map(
			session.pending,
			|entry| if entry.id == id { { id: entry.id, cap: entry.cap, document: document } } else { entry },
		)
		{ next: session.next, pending: pending }
	}

	## The outstanding request documents, in issue order, for `wants`.
	requests : RocCap -> List(RocJson)
	requests = |session| List.map(session.pending, |entry| entry.document)

	## The request counter, for snapshotting.
	counter : RocCap -> U64
	counter = |session| session.next

	## Rebuild a session from a counter and its pending documents.
	from_pending : U64, List(RocJson) -> RocCap
	from_pending = |next, documents| {
		entries = List.map(documents, |document| {
			id = string_field(document, "id")
			cap = string_field(document, "cap")
			{ id: id, cap: cap, document: document }
		})
		{ next: next, pending: entries }
	}

	## A string field of a JSON object, or `""` when missing or not a string.
	string_field : RocJson, Str -> Str
	string_field = |value, key| match RocJson.get(value, key) {
		Ok(found) => match RocJson.as_string(found) {
			Ok(text) => text
			Err(_) => ""
		}
		Err(_) => ""
	}

	## A `chat.say` request document.
	chat_request : Str, Str -> RocJson
	chat_request = |id, text|
		RocJson.Object([
			{ key: "id", value: RocJson.String(id) },
			{ key: "cap", value: RocJson.String("chat.say") },
			{ key: "args", value: RocJson.Object([{ key: "text", value: RocJson.String(text) }]) },
		])

	## Exact graph read. The host checks access and the descriptor binding.
	graph_request : Str, Str -> RocJson
	graph_request = |id, ref|
		RocJson.Object([
			{ key: "id", value: RocJson.String(id) },
			{ key: "cap", value: RocJson.String("graph.get") },
			{ key: "args", value: RocJson.Object([{ key: "ref", value: RocJson.String(ref) }]) },
		])

	## The result names the content hash even for a descriptor request.
	graph_text : RocJson -> Try({ ref : Str, text : Str }, [InvalidGraphText])
	graph_text = |value| {
		ref = string_field(value, "ref")
		size = RocJson.get_number_u64_or(value, "size", 45057)
		match RocJson.get_string(value, "data") {
			Ok(text) =>
				if string_field(value, "encoding") == "utf8" and Str.starts_with(ref, "content/raw-blake3-256.") and Str.count_utf8_bytes(ref) == 87 and List.all(List.drop_first(Str.to_utf8(ref), 23), |b| (b >= 48 and b <= 57) or (b >= 97 and b <= 102)) and size <= 45056 and Str.count_utf8_bytes(text) == size {
					Ok({ ref, text })
				} else {
					Err(InvalidGraphText)
				}
			Err(_) => Err(InvalidGraphText)
		}
	}

	## A `time.now` request document.
	now_request : Str -> RocJson
	now_request = |id|
		RocJson.Object([
			{ key: "id", value: RocJson.String(id) },
			{ key: "cap", value: RocJson.String("time.now") },
		])

	## A `players.list` request document.
	players_request : Str -> RocJson
	players_request = |id|
		RocJson.Object([
			{ key: "id", value: RocJson.String(id) },
			{ key: "cap", value: RocJson.String("players.list") },
		])

	## A `world.info` request document.
	world_request : Str -> RocJson
	world_request = |id|
		RocJson.Object([
			{ key: "id", value: RocJson.String(id) },
			{ key: "cap", value: RocJson.String("world.info") },
		])

	## A `chat.history` request document. `count` is clamped by the server to
	## `MAX_CHAT_HISTORY_LINES` (64).
	history_request : Str, U64 -> RocJson
	history_request = |id, count|
		RocJson.Object([
			{ key: "id", value: RocJson.String(id) },
			{ key: "cap", value: RocJson.String("chat.history") },
			{ key: "args", value: RocJson.Object([{ key: "count", value: RocJson.Number(count.to_str()) }]) },
		])

	## The lines of a `chat.history` result value (`{"lines":[...]}`), or `[]`.
	history_lines : RocJson -> List(RocJson)
	history_lines = |value| list_field(value, "lines")

	## A `records.read` request document. `after` is exclusive; `""` starts at
	## the first key. Pages are byte-bounded; follow `next_after` while it is
	## non-empty, passing it as the next `after`.
	records_request : Str, Str, Str -> RocJson
	records_request = |id, prefix, after|
		RocJson.Object([
			{ key: "id", value: RocJson.String(id) },
			{ key: "cap", value: RocJson.String("records.read") },
			{
				key: "args",
				value: RocJson.Object([
					{ key: "prefix", value: RocJson.String(prefix) },
					{ key: "after", value: RocJson.String(after) },
				]),
			},
		])

	## The `{"key":...,"value":...}` entries of a `records.read` result.
	records_page : RocJson -> List(RocJson)
	records_page = |value| list_field(value, "records")

	## The cursor for the next `records.read`, or `""` when the page is the last.
	next_after : RocJson -> Str
	next_after = |value| string_field(value, "next_after")

	## A `schedule.at` request document: ask for one `schedule_id` fire at
	## `at_ms` (unix milliseconds). A time in the past fires on the next wakeup.
	## The server refuses ids that are empty, longer than 64 bytes, or not
	## printable ASCII; a duplicate of a pending id; and times more than 30 days
	## ahead. The result is `{"id":..,"fires_at":..}` or `bad_args`.
	schedule_at_request : Str, Str, U64 -> RocJson
	schedule_at_request = |id, schedule_id, at_ms|
		RocJson.Object([
			{ key: "id", value: RocJson.String(id) },
			{ key: "cap", value: RocJson.String("schedule.at") },
			{
				key: "args",
				value: RocJson.Object([
					{ key: "id", value: RocJson.String(schedule_id) },
					{ key: "at", value: RocJson.Number(at_ms.to_str()) },
				]),
			},
		])

	## A `schedule.cancel` request document. The result is `{"cancelled":bool}`:
	## `true` when a pending schedule with `schedule_id` was dropped before it fired.
	schedule_cancel_request : Str, Str -> RocJson
	schedule_cancel_request = |id, schedule_id|
		RocJson.Object([
			{ key: "id", value: RocJson.String(id) },
			{ key: "cap", value: RocJson.String("schedule.cancel") },
			{ key: "args", value: RocJson.Object([{ key: "id", value: RocJson.String(schedule_id) }]) },
		])

	## An array field of a JSON object, or `[]` when missing or not an array.
	list_field : RocJson, Str -> List(RocJson)
	list_field = |value, key| match RocJson.get(value, key) {
		Ok(found) => match RocJson.as_array(found) {
			Ok(items) => items
			Err(_) => []
		}
		Err(_) => []
	}

	## The capability name a result `id` answers, or `""` when the id is not
	## pending (an earlier model's retry, or somebody else's request). Use it to
	## route the result exactly as the version that sent it would have.
	answered : RocCap, Str -> Str
	answered = |session, id| route(session.pending, id)

	## Retire the request a result answers.
	done : RocCap, Str -> RocCap
	done = |session, id|
		{ next: session.next, pending: List.keep_if(session.pending, |entry| entry.id != id) }

	## Whether any request is still outstanding.
	is_empty : RocCap -> Bool
	is_empty = |session| List.is_empty(session.pending)

	## Number of outstanding requests in the session.
	pending_count : RocCap -> U64
	pending_count = |session| List.len(session.pending)

	## Whether a specific request `id` is currently outstanding.
	is_pending : RocCap, Str -> Bool
	is_pending = |session, id| List.any(session.pending, |entry| entry.id == id)

	## Whether request `id` is currently outstanding.
	has_pending : RocCap, Str -> Bool
	has_pending = |session, id| List.any(session.pending, |entry| entry.id == id)

	## Whether any outstanding request targets capability `cap`.
	has_pending_cap : RocCap, Str -> Bool
	has_pending_cap = |session, cap| List.any(session.pending, |entry| entry.cap == cap)

	## Retire all pending requests for capability `cap`, preserving `next`.
	cancel_cap : RocCap, Str -> RocCap
	cancel_cap = |session, cap|
		{ next: session.next, pending: List.keep_if(session.pending, |entry| entry.cap != cap) }

	## Build the `{"v":1,"subscribe":[...],"requests":[...]}` wants document
	## combining subscriptions and outstanding session requests.
	wants_document : List(Str), RocCap -> RocJson
	wants_document = |subscriptions, session|
		RocJson.Object([
			{ key: "v", value: RocJson.Number("1") },
			{ key: "subscribe", value: RocJson.Array(List.map(subscriptions, |sub| RocJson.String(sub))) },
			{ key: "requests", value: RocJson.Array(requests(session)) },
		])

	## All outstanding request ids targeting capability `cap`, in issue order.
	pending_for_cap : RocCap, Str -> List(Str)
	pending_for_cap = |session, cap|
		List.map(List.keep_if(session.pending, |entry| entry.cap == cap), |entry| entry.id)

	## Encode `wants_document` to JSON text, falling back to an empty wants
	## envelope if encoding exceeds the output budget.
	wants_json : List(Str), RocCap -> Str
	wants_json = |subscriptions, session| match RocJson.encode(wants_document(subscriptions, session)) {
		Ok(text) => text
		Err(_) => "{}"
	}

	## Placeholder returned by `parse_result` when an event is not a capability
	## result envelope.
	no_result : { is_result : Bool, id : Str, ok : Bool, value : RocJson, error : Str }
	no_result = { is_result: Bool.False, id: "", ok: Bool.False, value: RocJson.Null, error: "" }

	## Decode a server capability result envelope
	## `{"cap":"result","id":...,"ok":true,"value":...}` or
	## `{"cap":"result","id":...,"ok":false,"error":...}`. Any other event text
	## returns `no_result`.
	parse_result : Str -> { is_result : Bool, id : Str, ok : Bool, value : RocJson, error : Str }
	parse_result = |text| match RocJson.decode(text) {
		Ok(doc) =>
			if string_field(doc, "cap") == "result" {
				value = match RocJson.get(doc, "value") {
					Ok(found) => found
					Err(_) => RocJson.Null
				}
				{
					is_result: Bool.True,
					id: string_field(doc, "id"),
					ok: bool_field(doc, "ok"),
					value: value,
					error: string_field(doc, "error"),
				}
			} else {
				no_result
			}
		Err(_) => no_result
	}

	route : List({ id : Str, cap : Str, document : RocJson }), Str -> Str
	route = |pending, id|
		List.fold(pending, "", |found, entry| if found == "" and entry.id == id { entry.cap } else { found })

	## Grants before the host's `cap_state` event has arrived, or when an event
	## is not a `cap_state` event: nothing granted, `known` false.
	no_grants : { known : Bool, granted : List(Str), optional : List({ id : Str, granted : Bool }) }
	no_grants = { known: Bool.False, granted: [], optional: [] }

	## Read the host's `cap_state` bootstrap event (#21539). The host sends it
	## under participant 0 right after `init(seed)` and before any input:
	## `{"kind":"cap_state","version":1,"granted":{cap:params,...},
	## "optional":{id:{"granted":bool,...},...}}`. Keep the result in the model
	## and branch on `optional_granted` so `wants` never asks for an optional
	## capability that was not granted. Any other text gives `no_grants`.
	cap_state : Str -> { known : Bool, granted : List(Str), optional : List({ id : Str, granted : Bool }) }
	cap_state = |text| match RocJson.decode(text) {
		Ok(doc) => {
			if string_field(doc, "kind") == "cap_state" and number_text(doc, "version") == "1" {
				granted = List.map(object_fields(doc, "granted"), |field| field.key)
				optional = List.map(object_fields(doc, "optional"), |field| { id: field.key, granted: bool_field(field.value, "granted") })
				{ known: Bool.True, granted: granted, optional: optional }
			} else {
				no_grants
			}
		}
		Err(_) => no_grants
	}

	## Whether the `cap_state` event granted capability `cap`.
	cap_granted : { known : Bool, granted : List(Str), optional : List({ id : Str, granted : Bool }) }, Str -> Bool
	cap_granted = |grants, cap| List.any(grants.granted, |name| name == cap)

	## Whether optional clause `id` was granted. Unknown ids, and every id
	## before the event arrives, are not granted, so the safe default is to
	## skip the optional feature.
	optional_granted : { known : Bool, granted : List(Str), optional : List({ id : Str, granted : Bool }) }, Str -> Bool
	optional_granted = |grants, id| List.any(grants.optional, |clause| clause.id == id and clause.granted)

	## The fields of an object field, or `[]` when missing or not an object.
	object_fields : RocJson, Str -> List({ key : Str, value : RocJson })
	object_fields = |value, key| match RocJson.get(value, key) {
		Ok(found) => match RocJson.as_object(found) {
			Ok(fields) => fields
			Err(_) => []
		}
		Err(_) => []
	}

	## A boolean field, or `Bool.False` when missing or not a boolean.
	bool_field : RocJson, Str -> Bool
	bool_field = |value, key| match RocJson.get(value, key) {
		Ok(found) => match RocJson.as_bool(found) {
			Ok(flag) => flag
			Err(_) => Bool.False
		}
		Err(_) => Bool.False
	}

	## A number field's text, or `""` when missing or not a number.
	number_text : RocJson, Str -> Str
	number_text = |value, key| match RocJson.get(value, key) {
		Ok(found) => match RocJson.as_number(found) {
			Ok(text) => text
			Err(_) => ""
		}
		Err(_) => ""
	}
}

# --- Inline expect tests: the cap_state bootstrap event (#21539) ---

expect {
	grants = RocCap.cap_state("{\"agreement_hash\":\"ab\",\"granted\":{\"http.fetch\":{}},\"kind\":\"cap_state\",\"optional\":{\"forecast-cache\":{\"granted\":false,\"reason\":\"not_offered_by_host\"}},\"version\":1}")
	grants.known and RocCap.cap_granted(grants, "http.fetch") and !RocCap.cap_granted(grants, "fs.sandbox.write") and !RocCap.optional_granted(grants, "forecast-cache")
}

expect {
	grants = RocCap.cap_state("{\"agreement_hash\":\"ab\",\"granted\":{\"http.fetch\":{},\"fs.sandbox.write\":{\"max_files\":10}},\"kind\":\"cap_state\",\"optional\":{\"forecast-cache\":{\"granted\":true}},\"version\":1}")
	RocCap.optional_granted(grants, "forecast-cache") and RocCap.cap_granted(grants, "fs.sandbox.write") and !RocCap.optional_granted(grants, "other")
}

expect !RocCap.cap_state("{\"kind\":\"tick\",\"version\":1,\"granted\":{\"x\":{}}}").known
expect !RocCap.cap_state("{\"kind\":\"cap_state\",\"version\":2,\"granted\":{},\"optional\":{}}").known
expect !RocCap.cap_state("not json").known
expect !RocCap.optional_granted(RocCap.no_grants, "forecast-cache")

# --- Inline expect tests: pending bookkeeping, wants_json, and parse_result ---

expect {
	s1 = RocCap.issue(RocCap.empty, "time.now")
	s2 = RocCap.issue(RocCap.attach(s1.session, s1.id, RocCap.now_request(s1.id)), "world.info")
	session = RocCap.attach(s2.session, s2.id, RocCap.world_request(s2.id))
	RocCap.pending_count(session) == 2
		and RocCap.is_pending(session, "r0")
		and RocCap.has_pending_cap(session, "world.info")
		and !RocCap.has_pending_cap(session, "players.list")
		and RocCap.pending_count(RocCap.cancel_cap(session, "time.now")) == 1
		and !RocCap.is_pending(RocCap.cancel_cap(session, "time.now"), "r0")
}

expect {
	issued = RocCap.issue(RocCap.empty, "time.now")
	session = RocCap.attach(issued.session, issued.id, RocCap.now_request(issued.id))
	encoded = RocCap.wants_json(["time.tick:500"], session)
	match RocJson.decode(encoded) {
		Ok(doc) => List.len(RocCap.list_field(doc, "subscribe")) == 1 and List.len(RocCap.list_field(doc, "requests")) == 1
		Err(_) => Bool.False
	}
}

expect {
	res = RocCap.parse_result("{\"cap\":\"result\",\"id\":\"r0\",\"ok\":true,\"value\":{\"ms\":42}}")
	res.is_result and res.ok and res.id == "r0" and RocCap.number_text(res.value, "ms") == "42"
}

expect {
	res = RocCap.parse_result("{\"cap\":\"result\",\"id\":\"r1\",\"ok\":false,\"error\":\"denied\"}")
	res.is_result and !res.ok and res.id == "r1" and res.error == "denied"
}

expect !RocCap.parse_result("{\"cap\":\"time.tick\"}").is_result
expect !RocCap.parse_result("not json").is_result
# --- Inline expect tests: session bookkeeping, wants_document, and beats ---

expect {
	s0 = RocCap.empty
	s1_res = RocCap.issue(s0, "time.now")
	s1 = RocCap.attach(s1_res.session, s1_res.id, RocCap.now_request(s1_res.id))
	s2_res = RocCap.issue(s1, "world.info")
	s2 = RocCap.attach(s2_res.session, s2_res.id, RocCap.world_request(s2_res.id))
	s3 = RocCap.done(s2, s1_res.id)
	RocCap.is_empty(s0)
		and RocCap.pending_count(s2) == 2
		and RocCap.counter(s2) == 2
		and RocCap.has_pending(s2, "r0")
		and RocCap.has_pending_cap(s2, "time.now")
		and RocCap.pending_for_cap(s2, "world.info") == ["r1"]
		and RocCap.answered(s2, "r0") == "time.now"
		and RocCap.answered(s2, "missing") == ""
		and !RocCap.has_pending(s3, "r0")
		and RocCap.pending_count(s3) == 1
		and !RocCap.has_pending_cap(s3, "time.now")
}

expect {
	s1_res = RocCap.issue(RocCap.empty, "chat.say")
	s1 = RocCap.attach(s1_res.session, s1_res.id, RocCap.chat_request(s1_res.id, "hi"))
	rebuilt = RocCap.from_pending(RocCap.counter(s1), RocCap.requests(s1))
	envelope = RocCap.wants_document(["time.tick:500"], rebuilt)
	RocCap.answered(rebuilt, "r0") == "chat.say"
		and RocCap.number_text(envelope, "v") == "1"
		and List.len(RocCap.list_field(envelope, "subscribe")) == 1
		and List.len(RocCap.list_field(envelope, "requests")) == 1
}

expect RocCap.beat_subscription(Bool.True, 250) == "{\"v\":1,\"subscribe\":[\"time.tick:250\"],\"requests\":[]}"
expect RocCap.beat_subscription(Bool.False, 250) == "{}"
expect RocCap.is_beat("tick") and RocCap.is_beat("time.tick")
expect RocCap.is_beat("{\"cap\":\"time.tick\"}") and !RocCap.is_beat("{\"cap\":\"chat.say\"}")
expect !RocCap.is_beat("hello")

