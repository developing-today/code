import foundation.JsonString
import json.JsonText

## Total guard helpers and `WANTS_PROTOCOL.md §3` runtime refusal handling for
## optional `wants` capabilities.
## Apps wrap optional capability results and decode host refusal/grant events
## with these helpers so a refused, denied, or missing capability degrades
## cleanly and the app keeps working.
OptionalCap := {}.{
    ## Decoded host capability response or subscription refusal event
    ## (`WANTS_PROTOCOL.md §3`).
    ## - `Granted(target, payload_json)`: `"ok":true` result or subscription event.
    ## - `Refused(target, error_code)`: `"ok":false` refusal or revocation event.
    ## - `NotCapEvent`: normal user input, malformed JSON, or live delivery payload.
    CapEvent : [
        Granted(Str, Str),
        Refused(Str, Str),
        NotCapEvent,
    ]

    ## Detailed view of a parsed capability control event, including any optional
    ## advisory `"reason"` string from `WANTS_PROTOCOL.md §3`.
    CapEventDetail : {
        kind : Str,
        target : Str,
        ok : Bool,
        error : Str,
        reason : Str,
        payload : Str,
    }

    ## Result returned by `handle_cap_event` so apps can update `refused_caps`
    ## and show a calm degraded-mode notice without crashing.
    CapHandleResult : {
        refused_caps : List(Str),
        notice : Str,
        handled : Bool,
    }

    ## Structured request entry for `wants_unless_refused`.
    WantRequest : {
        id : Str,
        cap : Str,
        args_json : Str,
    }

    ## Apply `on_granted` when an optional capability is available; otherwise
    ## return `fallback` without crashing or halting the app.
    with_optional : [Granted(val), Refused({ code : Str }), Unavailable], (val -> a), a -> a
    with_optional = |cap_name, on_granted, fallback| match cap_name {
        Granted(v) => on_granted(v)
        Refused(_) => fallback
        Unavailable => fallback
    }

    ## Alias for `with_optional` when checking optional capability presence.
    when_granted : [Granted(val), Refused({ code : Str }), Unavailable], (val -> a), a -> a
    when_granted = |cap_name, on_granted, fallback| with_optional(cap_name, on_granted, fallback)

    ## Return the fallback value when a capability was refused or unavailable,
    ## keeping the granted value unchanged otherwise.
    fallback_on_refused : [Granted(a), Refused({ code : Str }), Unavailable], a -> a
    fallback_on_refused = |cap_name, fallback| match cap_name {
        Granted(v) => v
        Refused(_) => fallback
        Unavailable => fallback
    }

    ## Convert a standard `Try(val, err)` result into an optional capability tag.
    from_try : Try(val, err) -> [Granted(val), Refused({ code : Str }), Unavailable]
    from_try = |res| match res {
        Ok(v) => Granted(v)
        Err(_) => Unavailable
    }

    ## Whether the optional capability was granted.
    is_granted : [Granted(val), Refused({ code : Str }), Unavailable] -> Bool
    is_granted = |cap_name| match cap_name {
        Granted(_) => Bool.True
        Refused(_) => Bool.False
        Unavailable => Bool.False
    }

    ## Guard an optional `wants` payload: return `payload` when enabled, or
    ## `"{}"` when disabled/unsupported on the current surface.
    guard_wants : Bool, Str -> Str
    guard_wants = |enabled, payload|
        if enabled and payload != "" {
            payload
        } else {
            "{}"
        }

    ## Construct a tagged optional capability result from a grant flag and code.
    optional_result : Bool, val, Str -> [Granted(val), Refused({ code : Str }), Unavailable]
    optional_result = |granted, value, refusal_code|
        if granted {
            Granted(value)
        } else if refusal_code == "" {
            Unavailable
        } else {
            Refused({ code: refusal_code })
        }

    ## Maximum number of refused capability entries tracked per app model
    ## (aligned with `MAX_WANTS_ENTRIES = 64` in `WANTS_PROTOCOL.md §2.1`).
    max_refused_caps : U64
    max_refused_caps = 64

    ## Extract the base capability family name before any `:` parameter suffix
    ## (e.g., `"time.tick:100"` -> `"time.tick"`, `"graph.query"` -> `"graph.query"`).
    cap_family : Str -> Str
    cap_family = |raw| {
        cleaned = Str.trim(raw)
        match Str.split_first(cleaned, ":") {
            Ok(parts) => parts.before
            Err(_) => cleaned
        }
    }

    ## Decode a `WANTS_PROTOCOL.md §3` host event into structured detail.
    ## Never crashes on malformed JSON or ordinary user input; only genuine
    ## capability control envelopes (`"cap":"result"`, `"cap":"subscription"`,
    ## or `"event":"revoked"`) decode here. Regular live deliveries — including
    ## `time.tick`, `notes`, and `form.result` field-validation retries — return
    ## `Err(NotCapEvent)` so apps continue handling them normally.
    parse_cap_event_detail : Str -> Try(CapEventDetail, [NotCapEvent])
    parse_cap_event_detail = |raw| {
        trimmed = Str.trim(raw)
        if !Str.starts_with(trimmed, "{") or !Str.ends_with(trimmed, "}") or !JsonText.is_object(trimmed) {
            Err(NotCapEvent)
        } else {
            match member_str(trimmed, "cap") {
                Err(_) => Err(NotCapEvent)
                Ok(cap_kind) =>
                    if cap_kind == "result" {
                        target_id = first_non_empty([
                            member_str_or(trimmed, "id", ""),
                            member_str_or(trimmed, "spec", ""),
                            "result",
                        ])
                        decode_ok_envelope(trimmed, "result", target_id)
                    } else if cap_kind == "subscription" {
                        target_spec = first_non_empty([
                            member_str_or(trimmed, "spec", ""),
                            member_str_or(trimmed, "id", ""),
                            "subscription",
                        ])
                        decode_ok_envelope(trimmed, "subscription", target_spec)
                    } else if cap_kind != "" and member_str_or(trimmed, "event", "") == "revoked" {
                        rev_reason = member_str_or(trimmed, "reason", "")
                        rev_err = if rev_reason == "" { "revoked" } else { rev_reason }
                        Ok({
                            kind: "revocation",
                            target: cap_kind,
                            ok: Bool.False,
                            error: rev_err,
                            reason: rev_reason,
                            payload: "",
                        })
                    } else {
                        Err(NotCapEvent)
                    }
            }
        }
    }

    ## Decode a `WANTS_PROTOCOL.md §3` host refusal or grant JSON event.
    ## Returns `NotCapEvent` for ordinary user commands, malformed JSON, or
    ## regular live subscription data deliveries (such as `time.tick`).
    parse_cap_event : Str -> CapEvent
    parse_cap_event = |raw| match parse_cap_event_detail(raw) {
        Err(NotCapEvent) => NotCapEvent
        Ok(detail) =>
            if detail.ok {
                Granted(detail.target, detail.payload)
            } else {
                Refused(detail.target, detail.error)
            }
    }

    ## Idempotently record a refused capability/spec name into `refused_caps`,
    ## bounded at `max_refused_caps` (64).
    record_refusal : List(Str), Str -> List(Str)
    record_refusal = |refused_caps, cap_name| {
        cleaned = Str.trim(cap_name)
        if cleaned == "" {
            refused_caps
        } else if List.any(refused_caps, |entry| entry == cleaned) {
            refused_caps
        } else if List.len(refused_caps) >= max_refused_caps {
            refused_caps
        } else {
            List.append(refused_caps, cleaned)
        }
    }

    ## Remove any refusal entries matching `cap_name` (for example when a capability
    ## is later granted on the surface).
    clear_refusal : List(Str), Str -> List(Str)
    clear_refusal = |refused_caps, cap_name| {
        cleaned = Str.trim(cap_name)
        if cleaned == "" {
            refused_caps
        } else {
            List.drop_if(refused_caps, |entry| caps_match(entry, cleaned))
        }
    }

    ## Check whether `cap_name` (or its parameterized subscription family, e.g.
    ## `"time.tick"` vs `"time.tick:100"`) has been refused.
    is_refused : List(Str), Str -> Bool
    is_refused = |refused_caps, cap_name| {
        cleaned = Str.trim(cap_name)
        if cleaned == "" {
            Bool.False
        } else {
            List.any(refused_caps, |entry| caps_match(entry, cleaned))
        }
    }

    ## Guard a single-capability `wants` payload against `refused_caps`:
    ## returns `"{}"` when `cap_name` is refused or `payload` is empty, otherwise
    ## returns `payload` unchanged.
    guard_wants_for_cap : List(Str), Str, Str -> Str
    guard_wants_for_cap = |refused_caps, cap_name, payload|
        if payload == "" or is_refused(refused_caps, cap_name) {
            "{}"
        } else {
            payload
        }

    ## Alias for `guard_wants_for_cap`.
    guard_optional_wants : List(Str), Str, Str -> Str
    guard_optional_wants = |refused_caps, cap_name, payload|
        guard_wants_for_cap(refused_caps, cap_name, payload)

    ## Filter a full `wants` JSON document (`{"v":1,"subscribe":[...],"requests":[...]}`),
    ## suppressing only subscriptions and requests whose spec, capability, or
    ## request ID appears in `refused_caps` while keeping granted ones active.
    ## Returns `"{}"` when no active subscriptions or requests remain.
    filter_wants_caps : List(Str), Str -> Str
    filter_wants_caps = |refused_caps, wants_json| {
        trimmed = Str.trim(wants_json)
        if trimmed == "" {
            "{}"
        } else if List.is_empty(refused_caps) {
            wants_json
        } else if !JsonText.is_object(trimmed) {
            "{}"
        } else {
            ver_token = match JsonText.member(trimmed, "v") {
                Ok(v_raw) => v_raw
                Err(_) => "1"
            }
            sub_elems = match JsonText.member(trimmed, "subscribe") {
                Ok(subs_arr) => JsonText.elements(subs_arr)
                Err(_) => []
            }
            kept_subs = List.fold(sub_elems, [], |acc, elem| {
                if !Str.starts_with(elem, "\"") {
                    acc
                } else {
                    spec = JsonText.plain(elem)
                    if spec == "" or is_refused(refused_caps, spec) {
                        acc
                    } else {
                        List.append(acc, JsonString.quote(spec))
                    }
                }
            })
            req_elems = match JsonText.member(trimmed, "requests") {
                Ok(reqs_arr) => JsonText.elements(reqs_arr)
                Err(_) => []
            }
            kept_reqs = List.fold(req_elems, [], |acc, req_elem| {
                if !JsonText.is_object(req_elem) {
                    acc
                } else {
                    req_cap = member_str_or(req_elem, "cap", "")
                    req_id = member_str_or(req_elem, "id", "")
                    if (req_cap != "" and is_refused(refused_caps, req_cap)) or (req_id != "" and is_refused(refused_caps, req_id)) {
                        acc
                    } else {
                        compact_req = match JsonText.compact(req_elem) {
                            Ok(c) => c
                            Err(_) => req_elem
                        }
                        List.append(acc, compact_req)
                    }
                }
            })
            if List.is_empty(kept_subs) and List.is_empty(kept_reqs) {
                "{}"
            } else {
                "{\"v\":${ver_token},\"subscribe\":[${Str.join_with(kept_subs, ",")}],\"requests\":[${Str.join_with(kept_reqs, ",")}]}"
            }
        }
    }

    ## Build a valid `wants` JSON document containing only subscriptions and
    ## requests not present in `refused_caps`. Returns `"{}"` when all are refused.
    wants_unless_refused : List(Str), List(Str), List(WantRequest) -> Str
    wants_unless_refused = |refused_caps, subscriptions, requests| {
        kept_subs = List.fold(subscriptions, [], |acc, raw_spec| {
            spec = Str.trim(raw_spec)
            if spec == "" or is_refused(refused_caps, spec) {
                acc
            } else {
                List.append(acc, JsonString.quote(spec))
            }
        })
        kept_reqs = List.fold(requests, [], |acc, req| {
            req_id = Str.trim(req.id)
            req_cap = Str.trim(req.cap)
            if req_id == "" or req_cap == "" or is_refused(refused_caps, req_cap) or is_refused(refused_caps, req_id) {
                acc
            } else {
                trimmed_args = Str.trim(req.args_json)
                args_val =
                    if trimmed_args == "null" {
                        "null"
                    } else if JsonText.is_object(trimmed_args) {
                        match JsonText.compact(trimmed_args) {
                            Ok(c) => c
                            Err(_) => "{}"
                        }
                    } else {
                        "{}"
                    }
                req_json = "{\"id\":${JsonString.quote(req_id)},\"cap\":${JsonString.quote(req_cap)},\"args\":${args_val}}"
                List.append(acc, req_json)
            }
        })
        if List.is_empty(kept_subs) and List.is_empty(kept_reqs) {
            "{}"
        } else {
            "{\"v\":1,\"subscribe\":[${Str.join_with(kept_subs, ",")}],\"requests\":[${Str.join_with(kept_reqs, ",")}]}"
        }
    }

    ## Build a human-readable degraded-mode notice for a refused capability.
    degraded_notice : Str, Str -> Str
    degraded_notice = |cap_name, err_code| {
        fam = cap_family(cap_name)
        suffix = if Str.trim(err_code) == "" { "" } else { ": ${Str.trim(err_code)}" }
        if fam == "time.tick" {
            "Step mode (live timer unavailable${suffix})"
        } else if Str.starts_with(fam, "graph") or fam == "hints.suggest" or fam == "search.atlas" or fam == "activity.recent" or fam == "notes" or fam == "issues" or fam == "boards" {
            "Offline cache (live graph unavailable${suffix})"
        } else if fam == "loc.watch" or fam == "loc.position" {
            "Manual mode (location unavailable${suffix})"
        } else if Str.starts_with(fam, "net.") or Str.starts_with(fam, "ws.") or Str.starts_with(fam, "http.") {
            "Offline mode (network unavailable${suffix})"
        } else if fam == "players" or fam == "players.list" {
            "Solo mode (live presence unavailable${suffix})"
        } else if Str.starts_with(fam, "terminal.") {
            "Sandboxed mode (${fam} unavailable${suffix})"
        } else {
            "Local fallback (${fam} unavailable${suffix})"
        }
    }

    ## Process an incoming host event against `refused_caps`.
    ## - On `Refused`: records refusal, produces a degraded-mode `notice`, and
    ##   marks `handled: Bool.True` so callers can stay playable without crashing.
    ## - On `Granted`: clears any prior refusal for that target and returns
    ##   `handled: Bool.False` so the app can still consume the result payload.
    ## - On `NotCapEvent`: leaves state unchanged with `handled: Bool.False`.
    handle_cap_event : List(Str), Str -> CapHandleResult
    handle_cap_event = |refused_caps, ev| match parse_cap_event(ev) {
        Refused(target_cap, err_code) => {
            refused_caps: record_refusal(refused_caps, target_cap),
            notice: degraded_notice(target_cap, err_code),
            handled: Bool.True,
        }
        Granted(target_cap, _payload) => {
            refused_caps: clear_refusal(refused_caps, target_cap),
            notice: "",
            handled: Bool.False,
        }
        NotCapEvent => {
            refused_caps,
            notice: "",
            handled: Bool.False,
        }
    }
}

# --- Internal JSON & matching helpers ---

member_str : Str, Str -> Try(Str, [NotFound])
member_str = |obj_json, key| match JsonText.member(obj_json, key) {
    Err(NotFound) => Err(NotFound)
    Ok(raw_val) =>
        if Str.starts_with(raw_val, "\"") {
            Ok(JsonText.plain(raw_val))
        } else {
            Err(NotFound)
        }
}

member_str_or : Str, Str, Str -> Str
member_str_or = |obj_json, key, fallback| match member_str(obj_json, key) {
    Ok(val) => val
    Err(_) => fallback
}

first_non_empty : List(Str) -> Str
first_non_empty = |items| match items {
    [] => ""
    [head, .. as tail] =>
        if Str.trim(head) != "" {
            Str.trim(head)
        } else {
            first_non_empty(tail)
        }
}

decode_ok_envelope : Str, Str, Str -> Try(OptionalCap.CapEventDetail, [NotCapEvent])
decode_ok_envelope = |obj_json, kind, target| match JsonText.member(obj_json, "ok") {
    Ok(ok_raw) =>
        if ok_raw == "true" {
            payload_raw = match JsonText.member(obj_json, "value") {
                Ok(v) => v
                Err(_) => ""
            }
            Ok({
                kind,
                target,
                ok: Bool.True,
                error: "",
                reason: "",
                payload: payload_raw,
            })
        } else if ok_raw == "false" {
            err_code = first_non_empty([
                member_str_or(obj_json, "error", ""),
                "refused",
            ])
            reason_str = member_str_or(obj_json, "reason", "")
            Ok({
                kind,
                target,
                ok: Bool.False,
                error: err_code,
                reason: reason_str,
                payload: "",
            })
        } else {
            Err(NotCapEvent)
        }
    Err(_) => Err(NotCapEvent)
}

caps_match : Str, Str -> Bool
caps_match = |entry, query| {
    e_trim = Str.trim(entry)
    q_trim = Str.trim(query)
    if e_trim == "" or q_trim == "" {
        Bool.False
    } else if e_trim == q_trim {
        Bool.True
    } else {
        e_base = OptionalCap.cap_family(e_trim)
        q_base = OptionalCap.cap_family(q_trim)
        if e_base == "" or q_base == "" {
            Bool.False
        } else {
            e_trim == q_base
                or e_base == q_trim
                or (Str.contains(e_trim, ":") and Str.contains(q_trim, ":") and e_base == q_base)
        }
    }
}

# --- Unit tests ---

expect {
    g = OptionalCap.optional_result(Bool.True, 42, "")
    r = OptionalCap.optional_result(Bool.False, 0, "denied")
    u = OptionalCap.optional_result(Bool.False, 0, "")
    OptionalCap.is_granted(g)
        and !OptionalCap.is_granted(r)
        and !OptionalCap.is_granted(u)
        and OptionalCap.with_optional(g, |n| n + 1, 0) == 43
        and OptionalCap.with_optional(r, |n| n + 1, 9) == 9
        and OptionalCap.fallback_on_refused(u, 7) == 7
        and OptionalCap.guard_wants(Bool.True, "{\"v\":1}") == "{\"v\":1}"
        and OptionalCap.guard_wants(Bool.False, "{\"v\":1}") == "{}"
        and OptionalCap.guard_wants(Bool.True, "") == "{}"
}

expect {
    # WANTS_PROTOCOL §3 request refusal, subscription refusal, revocation, and grant events.
    req_refused = OptionalCap.parse_cap_event("{\"cap\":\"result\",\"id\":\"r0\",\"ok\":false,\"error\":\"cap_denied\",\"reason\":\"consent_required\"}")
    req_denied = OptionalCap.parse_cap_event("{\"cap\":\"result\",\"id\":\"r1\",\"ok\":false,\"error\":\"denied\"}")
    sub_refused = OptionalCap.parse_cap_event("{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"unavailable\"}")
    revoked = OptionalCap.parse_cap_event("{\"cap\":\"loc.watch\",\"event\":\"revoked\",\"reason\":\"consent_withdrawn\"}")
    req_granted = OptionalCap.parse_cap_event("{\"cap\":\"result\",\"id\":\"r0\",\"ok\":true,\"value\":{\"now\":1700000000}}")
    detail_ok = match OptionalCap.parse_cap_event_detail("{\"cap\":\"result\",\"id\":\"r0\",\"ok\":false,\"error\":\"cap_denied\",\"reason\":\"consent_required\"}") {
        Ok(d) => d.kind == "result" and d.target == "r0" and !d.ok and d.error == "cap_denied" and d.reason == "consent_required"
        Err(_) => Bool.False
    }
    (match req_refused { Refused(k, e) => k == "r0" and e == "cap_denied", _ => Bool.False })
        and (match req_denied { Refused(k, e) => k == "r1" and e == "denied", _ => Bool.False })
        and (match sub_refused { Refused(k, e) => k == "time.tick:100" and e == "unavailable", _ => Bool.False })
        and (match revoked { Refused(k, e) => k == "loc.watch" and e == "consent_withdrawn", _ => Bool.False })
        and (match req_granted { Granted(k, v) => k == "r0" and v == "{\"now\":1700000000}", _ => Bool.False })
        and detail_ok
}

expect {
    # Normal user input, malformed JSON, and live delivery events must return NotCapEvent cleanly.
    u1 = OptionalCap.parse_cap_event("up")
    u2 = OptionalCap.parse_cap_event("")
    u3 = OptionalCap.parse_cap_event("{broken json")
    u4 = OptionalCap.parse_cap_event("[1,2,3]")
    u5 = OptionalCap.parse_cap_event("{\"cap\":\"time.tick\",\"interval\":100,\"now\":5000}")
    u6 = OptionalCap.parse_cap_event("{\"cap\":\"notes\"}")
    (match u1 { NotCapEvent => Bool.True, _ => Bool.False })
        and (match u2 { NotCapEvent => Bool.True, _ => Bool.False })
        and (match u3 { NotCapEvent => Bool.True, _ => Bool.False })
        and (match u4 { NotCapEvent => Bool.True, _ => Bool.False })
        and (match u5 { NotCapEvent => Bool.True, _ => Bool.False })
        and (match u6 { NotCapEvent => Bool.True, _ => Bool.False })
}

expect {
    # Live id-worlds form.result field-validation retries and live deliveries carrying ok:false
    # must NOT be swallowed as capability refusals, and empty-family colon caps must not collide.
    form_retry = "{\"cap\":\"form.result\",\"form_id\":\"f1\",\"ok\":false,\"error\":\"bad_args\",\"reason\":\"field_invalid\",\"presentation_token\":\"tok1\"}"
    notes_false = "{\"cap\":\"notes\",\"ok\":false,\"items\":[]}"
    h_form = OptionalCap.handle_cap_event(["time.tick"], form_retry)
    h_notes = OptionalCap.handle_cap_event(["time.tick"], notes_false)
    (match OptionalCap.parse_cap_event(form_retry) { NotCapEvent => Bool.True, _ => Bool.False })
        and (match OptionalCap.parse_cap_event(notes_false) { NotCapEvent => Bool.True, _ => Bool.False })
        and !h_form.handled
        and h_form.notice == ""
        and h_form.refused_caps == ["time.tick"]
        and !h_notes.handled
        and h_notes.notice == ""
        and h_notes.refused_caps == ["time.tick"]
        and !OptionalCap.is_refused([":100"], ":200")
        and !OptionalCap.is_refused([":100"], ":")
        and OptionalCap.is_refused([":100"], ":100")
}

expect {
    # Idempotency, family matching, single-cap guard, and multi-cap filtering.
    r1 = OptionalCap.record_refusal([], "time.tick:100")
    r2 = OptionalCap.record_refusal(r1, "time.tick:100")
    r3 = OptionalCap.record_refusal(r2, "")
    r4 = OptionalCap.record_refusal(r3, "search.atlas")
    multi_wants = "{\"v\":1,\"subscribe\":[\"time.tick:100\",\"players\"],\"requests\":[{\"id\":\"r0\",\"cap\":\"hints.suggest\",\"args\":{\"q\":\"a\"}},{\"id\":\"r1\",\"cap\":\"search.atlas\",\"args\":{}}]}"
    filtered = OptionalCap.filter_wants_caps(r4, multi_wants)
    all_refused = OptionalCap.record_refusal(OptionalCap.record_refusal(r4, "players"), "hints.suggest")
    built = OptionalCap.wants_unless_refused(
        r4,
        ["time.tick:100", "players"],
        [
            { id: "r0", cap: "hints.suggest", args_json: "{\"q\":\"a\"}" },
            { id: "r1", cap: "search.atlas", args_json: "{}" },
        ],
    )
    List.len(r1) == 1
        and r1 == r2
        and r2 == r3
        and OptionalCap.is_refused(r4, "time.tick:100")
        and OptionalCap.is_refused(r4, "time.tick")
        and OptionalCap.is_refused(r4, "time.tick:50")
        and OptionalCap.is_refused(r4, "search.atlas")
        and !OptionalCap.is_refused(r4, "players")
        and !OptionalCap.is_refused(r4, "hints.suggest")
        and OptionalCap.guard_wants_for_cap(r4, "time.tick", "{\"v\":1,\"subscribe\":[\"time.tick:100\"]}") == "{}"
        and OptionalCap.guard_optional_wants(r4, "players", "{\"v\":1,\"subscribe\":[\"players\"]}") == "{\"v\":1,\"subscribe\":[\"players\"]}"
        and !Str.contains(filtered, "time.tick")
        and Str.contains(filtered, "\"players\"")
        and Str.contains(filtered, "\"hints.suggest\"")
        and !Str.contains(filtered, "search.atlas")
        and OptionalCap.filter_wants_caps(all_refused, multi_wants) == "{}"
        and built == "{\"v\":1,\"subscribe\":[\"players\"],\"requests\":[{\"id\":\"r0\",\"cap\":\"hints.suggest\",\"args\":{\"q\":\"a\"}}]}"
}

expect {
    # handle_cap_event updates refused_caps, yields clean degraded notices, and leaves live/user events unhandled.
    h_tick = OptionalCap.handle_cap_event([], "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    h_graph = OptionalCap.handle_cap_event(h_tick.refused_caps, "{\"cap\":\"result\",\"id\":\"graph.query\",\"ok\":false,\"error\":\"unavailable\"}")
    h_user = OptionalCap.handle_cap_event(h_graph.refused_caps, "move_left")
    h_live = OptionalCap.handle_cap_event(h_graph.refused_caps, "{\"cap\":\"time.tick\",\"interval\":100,\"now\":999}")
    h_grant = OptionalCap.handle_cap_event(h_graph.refused_caps, "{\"cap\":\"result\",\"id\":\"graph.query\",\"ok\":true,\"value\":[]}")
    h_tick.handled
        and Str.contains(h_tick.notice, "Step mode")
        and OptionalCap.is_refused(h_tick.refused_caps, "time.tick")
        and h_graph.handled
        and Str.contains(h_graph.notice, "Offline cache")
        and OptionalCap.is_refused(h_graph.refused_caps, "graph.query")
        and !h_user.handled
        and h_user.notice == ""
        and h_user.refused_caps == h_graph.refused_caps
        and !h_live.handled
        and !h_grant.handled
        and !OptionalCap.is_refused(h_grant.refused_caps, "graph.query")
        and OptionalCap.is_refused(h_grant.refused_caps, "time.tick")
}

expect {
    # Whitespace-formatted JSON, arbitrary key order, all 7 WANTS_PROTOCOL §3 wire error codes,
    # and bounded refusal tracking (max_refused_caps == 64).
    pretty_ref = "  { \"error\" : \"outside_ceiling\" , \"ok\" : false , \"cap\" : \"result\" , \"id\" : \"r9\" }  "
    codes = ["cap_denied", "unknown_cap", "bad_args", "failed", "actor_denied", "outside_ceiling", "result_too_large"]
    all_codes_ok = List.all(codes, |code| {
        ev = "{\"cap\":\"result\",\"id\":\"req\",\"ok\":false,\"error\":\"${code}\"}"
        match OptionalCap.parse_cap_event(ev) {
            Refused(k, e) => k == "req" and e == code
            _ => Bool.False
        }
    })
    bounded = List.fold_with_index(List.repeat(0, 70), [], |acc, _item, idx| {
        OptionalCap.record_refusal(acc, "cap.${U64.to_str(idx)}")
    })
    (match OptionalCap.parse_cap_event(pretty_ref) {
        Refused(k, e) => k == "r9" and e == "outside_ceiling"
        _ => Bool.False
    })
        and all_codes_ok
        and List.len(bounded) == OptionalCap.max_refused_caps
        and OptionalCap.is_refused(bounded, "cap.0")
        and OptionalCap.is_refused(bounded, "cap.63")
        and !OptionalCap.is_refused(bounded, "cap.69")
}



