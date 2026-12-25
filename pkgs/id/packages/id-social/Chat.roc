## Multi-channel chat, direct messages, thread replies, sliding-window rate limits,
## mute/block filtering, unread cursors, and bounded per-channel history retention.
Chat := {}.{
    Channel : [
        Global,
        Room(Str),
        Guild(Str),
        Party(Str),
        Trade,
        Dm(Str, Str),
    ]

    Message : {
        id : U64,
        channel : Channel,
        sender : Str,
        body : Str,
        timestamp_ms : U64,
        reply_to : Try(U64, [NoParent]),
    }

    RateLimit : {
        window_ms : U64,
        max_messages : U64,
    }

    Moderation : {
        muted : List(Str),
        blocked : List(Str),
    }

    Cursor : {
        channel_key : Str,
        last_read_id : U64,
    }

    SendRecord : {
        sender : Str,
        timestamp_ms : U64,
    }

    State : {
        next_id : U64,
        max_history_per_channel : U64,
        rate_limit : RateLimit,
        messages : List(Message),
        send_history : List(SendRecord),
        moderation : List({ owner : Str, rules : Moderation }),
        cursors : List({ owner : Str, entries : List(Cursor) }),
    }

    PostRequest : {
        channel : Channel,
        sender : Str,
        body : Str,
        timestamp_ms : U64,
        reply_to : Try(U64, [NoParent]),
    }

    PostError : [
        EmptySender,
        EmptyBody,
        BodyTooLong,
        InvalidChannel,
        RateLimited,
        ParentNotFound,
        ParentWrongChannel,
        UnauthorizedDmParticipant,
        BlockedByRecipient,
    ]

    max_body_bytes : U64
    max_body_bytes = 500

    default_rate_limit : RateLimit
    default_rate_limit = {
        window_ms: 5000,
        max_messages: 5,
    }

    ## Initialize an empty chat state with bounded history retention per channel.
    empty : U64, RateLimit -> State
    empty = |max_history_per_channel, rate_limit| {
        next_id: 1,
        max_history_per_channel,
        rate_limit,
        messages: [],
        send_history: [],
        moderation: [],
        cursors: [],
    }

    ## Construct a canonical DM channel where both directions share the same identity.
    dm_channel : Str, Str -> Channel
    dm_channel = |a, b|
        if str_less_than(a, b) {
            Dm(a, b)
        } else {
            Dm(b, a)
        }

    canonicalize_channel : Channel -> Channel
    canonicalize_channel = |channel| match channel {
        Dm(a, b) => dm_channel(a, b)
        other => other
    }

    channel_key : Channel -> Str
    channel_key = |channel| match canonicalize_channel(channel) {
        Global => "global"
        Trade => "trade"
        Room(id) => "room:${id}"
        Guild(id) => "guild:${id}"
        Party(id) => "party:${id}"
        Dm(a, b) => "dm:${a}|${b}"
    }

    channel_label : Channel -> Str
    channel_label = |channel| match canonicalize_channel(channel) {
        Global => "Global"
        Trade => "Trade"
        Room(id) => "Room:${id}"
        Guild(id) => "Guild:${id}"
        Party(id) => "Party:${id}"
        Dm(a, b) => "DM:${a},${b}"
    }

    is_dm_participant : Channel, Str -> Bool
    is_dm_participant = |channel, user_id| match channel {
        Dm(a, b) => user_id == a or user_id == b
        _ => Bool.False
    }

    ## Post a message or thread reply, enforcing DM privacy, blocks, rate limits, and bounded history.
    post : State, PostRequest -> Try({ state : State, message : Message }, PostError)
    post = |state, req| {
        sender = trim_ascii_str(req.sender)
        body = trim_ascii_str(req.body)
        channel = canonicalize_channel(req.channel)
        body_len = Str.count_utf8_bytes(body)
        if sender == "" {
            Err(EmptySender)
        } else if body_len == 0 {
            Err(EmptyBody)
        } else if body_len > max_body_bytes {
            Err(BodyTooLong)
        } else if !is_valid_channel(channel) {
            Err(InvalidChannel)
        } else if !can_post_dm(state, channel, sender) {
            Err(UnauthorizedDmParticipant)
        } else if dm_blocked_by_recipient(state, channel, sender) {
            Err(BlockedByRecipient)
        } else {
            match validate_reply_parent(state, channel, req.reply_to) {
                Err(parent_err) => Err(parent_err)
                Ok({}) => {
                    pruned_sends = prune_send_history(state.send_history, state.rate_limit.window_ms, req.timestamp_ms)
                    sender_count = count_sender_in_window(pruned_sends, sender)
                    if state.rate_limit.max_messages == 0 or sender_count >= state.rate_limit.max_messages {
                        Err(RateLimited)
                    } else {
                        msg_id = state.next_id
                        message : Message
                        message = {
                            id: msg_id,
                            channel,
                            sender,
                            body,
                            timestamp_ms: req.timestamp_ms,
                            reply_to: req.reply_to,
                        }
                        key = channel_key(channel)
                        retained_messages = append_bounded_history(
                            state.messages,
                            key,
                            message,
                            state.max_history_per_channel,
                        )
                        next_sends = List.append(pruned_sends, { sender, timestamp_ms: req.timestamp_ms })
                        next_state = {
                            ..state,
                            next_id: msg_id + 1,
                            messages: retained_messages,
                            send_history: next_sends,
                        }
                        Ok({ state: next_state, message })
                    }
                }
            }
        }
    }

    mute : State, Str, Str -> State
    mute = |state, owner, target|
        if owner == "" or target == "" or owner == target {
            state
        } else {
            rules = get_moderation(state, owner)
            next_rules = { ..rules, muted: append_unique(rules.muted, target) }
            set_moderation(state, owner, next_rules)
        }

    unmute : State, Str, Str -> State
    unmute = |state, owner, target| {
        rules = get_moderation(state, owner)
        next_rules = { ..rules, muted: remove_str(rules.muted, target) }
        set_moderation(state, owner, next_rules)
    }

    block : State, Str, Str -> State
    block = |state, owner, target|
        if owner == "" or target == "" or owner == target {
            state
        } else {
            rules = get_moderation(state, owner)
            next_rules = { ..rules, blocked: append_unique(rules.blocked, target) }
            set_moderation(state, owner, next_rules)
        }

    unblock : State, Str, Str -> State
    unblock = |state, owner, target| {
        rules = get_moderation(state, owner)
        next_rules = { ..rules, blocked: remove_str(rules.blocked, target) }
        set_moderation(state, owner, next_rules)
    }

    is_muted : State, Str, Str -> Bool
    is_muted = |state, owner, target|
        list_contains_str(get_moderation(state, owner).muted, target)

    is_blocked : State, Str, Str -> Bool
    is_blocked = |state, owner, target|
        list_contains_str(get_moderation(state, owner).blocked, target)

    ## Return all retained messages in a channel that viewer is permitted to see and has not muted/blocked.
    visible_messages : State, Str, Channel -> List(Message)
    visible_messages = |state, viewer, channel| {
        canon = canonicalize_channel(channel)
        if !can_view_channel(canon, viewer) {
            []
        } else {
            key = channel_key(canon)
            rules = get_moderation(state, viewer)
            List.keep_if(state.messages, |m|
                channel_key(m.channel) == key and
                    !list_contains_str(rules.muted, m.sender) and
                    !list_contains_str(rules.blocked, m.sender)
            )
        }
    }

    ## Return raw retained messages for a channel (for auditing bounded history retention).
    channel_history : State, Channel -> List(Message)
    channel_history = |state, channel| {
        key = channel_key(channel)
        List.keep_if(state.messages, |m| channel_key(m.channel) == key)
    }

    ## Return visible direct thread replies to a parent message ID.
    thread_replies : State, Str, U64 -> List(Message)
    thread_replies = |state, viewer, parent_id| {
        rules = get_moderation(state, viewer)
        List.keep_if(state.messages, |m|
            m.reply_to == Ok(parent_id) and
                can_view_channel(m.channel, viewer) and
                !list_contains_str(rules.muted, m.sender) and
                !list_contains_str(rules.blocked, m.sender)
        )
    }

    ## Advance a viewer's unread cursor monotonically for a channel.
    mark_read : State, Str, Channel, U64 -> State
    mark_read = |state, viewer, channel, message_id| {
        key = channel_key(channel)
        current = get_cursor(state, viewer, key)
        if message_id <= current {
            state
        } else {
            set_cursor(state, viewer, key, message_id)
        }
    }

    last_read_id : State, Str, Channel -> U64
    last_read_id = |state, viewer, channel|
        get_cursor(state, viewer, channel_key(channel))

    ## Count visible messages from other senders newer than viewer's read cursor.
    unread_count : State, Str, Channel -> U64
    unread_count = |state, viewer, channel| {
        seen = last_read_id(state, viewer, channel)
        visible = visible_messages(state, viewer, channel)
        List.count_if(visible, |m| m.id > seen and m.sender != viewer)
    }

    encode_message_json : Message -> Str
    encode_message_json = |msg| {
        reply_json = match msg.reply_to {
            Ok(parent_id) => U64.to_str(parent_id)
            Err(NoParent) => "null"
        }
        Str.join_with([
            "{\"id\":${U64.to_str(msg.id)}",
            "\"channel\":${quote_json(channel_key(msg.channel))}",
            "\"sender\":${quote_json(msg.sender)}",
            "\"body\":${quote_json(msg.body)}",
            "\"timestamp_ms\":${U64.to_str(msg.timestamp_ms)}",
            "\"reply_to\":${reply_json}}",
        ], ",")
    }
}

is_valid_channel : Chat.Channel -> Bool
is_valid_channel = |channel| match channel {
    Global => Bool.True
    Trade => Bool.True
    Room(id) => id != ""
    Guild(id) => id != ""
    Party(id) => id != ""
    Dm(a, b) => a != "" and b != "" and a != b
}

can_post_dm : Chat.State, Chat.Channel, Str -> Bool
can_post_dm = |_state, channel, sender| match channel {
    Dm(a, b) => sender == a or sender == b
    _ => Bool.True
}

can_view_channel : Chat.Channel, Str -> Bool
can_view_channel = |channel, viewer| match channel {
    Dm(a, b) => viewer == a or viewer == b
    _ => Bool.True
}

dm_blocked_by_recipient : Chat.State, Chat.Channel, Str -> Bool
dm_blocked_by_recipient = |state, channel, sender| match channel {
    Dm(a, b) => {
        recipient = if sender == a { b } else { a }
        Chat.is_blocked(state, recipient, sender)
    }
    _ => Bool.False
}

validate_reply_parent : Chat.State, Chat.Channel, Try(U64, [NoParent]) -> Try({}, [ParentNotFound, ParentWrongChannel])
validate_reply_parent = |state, channel, reply_to| match reply_to {
    Err(NoParent) => Ok({})
    Ok(parent_id) =>
        match List.find_first(state.messages, |m| m.id == parent_id) {
            Err(NotFound) => Err(ParentNotFound)
            Ok(parent) =>
                if Chat.channel_key(parent.channel) == Chat.channel_key(channel) {
                    Ok({})
                } else {
                    Err(ParentWrongChannel)
                }
        }
}

prune_send_history : List(Chat.SendRecord), U64, U64 -> List(Chat.SendRecord)
prune_send_history = |records, window_ms, now_ms| {
    cutoff = if now_ms > window_ms { now_ms - window_ms } else { 0 }
    List.keep_if(records, |r| r.timestamp_ms >= cutoff and r.timestamp_ms <= now_ms)
}

count_sender_in_window : List(Chat.SendRecord), Str -> U64
count_sender_in_window = |records, sender|
    List.count_if(records, |r| r.sender == sender)

append_bounded_history : List(Chat.Message), Str, Chat.Message, U64 -> List(Chat.Message)
append_bounded_history = |messages, key, incoming, max_per_channel|
    if max_per_channel == 0 {
        List.keep_if(messages, |m| Chat.channel_key(m.channel) != key)
    } else {
        existing_in_channel = List.count_if(messages, |m| Chat.channel_key(m.channel) == key)
        drop_count = if existing_in_channel >= max_per_channel {
            existing_in_channel + 1 - max_per_channel
        } else {
            0
        }
        trimmed = drop_oldest_for_channel(messages, key, drop_count, [])
        List.append(trimmed, incoming)
    }

drop_oldest_for_channel : List(Chat.Message), Str, U64, List(Chat.Message) -> List(Chat.Message)
drop_oldest_for_channel = |messages, key, to_drop, out| {
    if to_drop == 0 {
        List.concat(out, messages)
    } else {
        match List.first(messages) {
            Err(ListWasEmpty) => out
            Ok(head) => {
                rest = List.sublist(messages, { start: 1, len: List.len(messages) - 1 })
                if Chat.channel_key(head.channel) == key {
                    drop_oldest_for_channel(rest, key, to_drop - 1, out)
                } else {
                    drop_oldest_for_channel(rest, key, to_drop, List.append(out, head))
                }
            }
        }
    }
}

get_moderation : Chat.State, Str -> Chat.Moderation
get_moderation = |state, owner|
    match List.find_first(state.moderation, |entry| entry.owner == owner) {
        Ok(entry) => entry.rules
        Err(NotFound) => { muted: [], blocked: [] }
    }

set_moderation : Chat.State, Str, Chat.Moderation -> Chat.State
set_moderation = |state, owner, rules| {
    others = List.keep_if(state.moderation, |entry| entry.owner != owner)
    { ..state, moderation: List.append(others, { owner, rules }) }
}

get_cursor : Chat.State, Str, Str -> U64
get_cursor = |state, owner, key|
    match List.find_first(state.cursors, |entry| entry.owner == owner) {
        Err(NotFound) => 0
        Ok(owner_entry) =>
            match List.find_first(owner_entry.entries, |c| c.channel_key == key) {
                Ok(c) => c.last_read_id
                Err(NotFound) => 0
            }
    }

set_cursor : Chat.State, Str, Str, U64 -> Chat.State
set_cursor = |state, owner, key, cursor_id| {
    existing_entries = match List.find_first(state.cursors, |entry| entry.owner == owner) {
        Ok(owner_entry) => owner_entry.entries
        Err(NotFound) => []
    }
    other_entries = List.keep_if(existing_entries, |c| c.channel_key != key)
    next_entries = List.append(other_entries, { channel_key: key, last_read_id: cursor_id })
    other_owners = List.keep_if(state.cursors, |entry| entry.owner != owner)
    { ..state, cursors: List.append(other_owners, { owner, entries: next_entries }) }
}

append_unique : List(Str), Str -> List(Str)
append_unique = |items, value|
    if list_contains_str(items, value) { items } else { List.append(items, value) }

remove_str : List(Str), Str -> List(Str)
remove_str = |items, value| List.keep_if(items, |item| item != value)

list_contains_str : List(Str), Str -> Bool
list_contains_str = |items, needle| List.any(items, |item| item == needle)

str_less_than : Str, Str -> Bool
str_less_than = |a, b|
    bytes_less_than(Str.to_utf8(a), Str.to_utf8(b), 0)

bytes_less_than : List(U8), List(U8), U64 -> Bool
bytes_less_than = |a, b, idx| {
    na = List.len(a)
    nb = List.len(b)
    if idx >= na and idx >= nb {
        Bool.False
    } else if idx >= na {
        Bool.True
    } else if idx >= nb {
        Bool.False
    } else {
        ba = List.get(a, idx) ?? 0
        bb = List.get(b, idx) ?? 0
        if ba < bb { Bool.True }
        else if ba > bb { Bool.False }
        else { bytes_less_than(a, b, idx + 1) }
    }
}

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

is_ws : U8 -> Bool
is_ws = |b| b == 32 or b == 9 or b == 10 or b == 13

trim_left_idx : List(U8), U64, U64 -> U64
trim_left_idx = |bytes, pos, n|
    if pos >= n { n }
    else if is_ws(byte_at(bytes, pos)) { trim_left_idx(bytes, pos + 1, n) }
    else { pos }

trim_right_idx : List(U8), U64 -> U64
trim_right_idx = |bytes, end|
    if end == 0 { 0 }
    else if is_ws(byte_at(bytes, end - 1)) { trim_right_idx(bytes, end - 1) }
    else { end }

trim_ascii_str : Str -> Str
trim_ascii_str = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    start = trim_left_idx(bytes, 0, n)
    end = trim_right_idx(bytes, n)
    slice = if start >= end { [] } else { List.sublist(bytes, { start, len: end - start }) }
    match Str.from_utf8(slice) {
        Ok(s) => s
        Err(_) => ""
    }
}

quote_json : Str -> Str
quote_json = |text| {
    escaped = List.fold(Str.to_utf8(text), [34], |out, b| {
        if b == 34 { List.concat(out, [92, 34]) }
        else if b == 92 { List.concat(out, [92, 92]) }
        else if b == 10 { List.concat(out, [92, 110]) }
        else if b == 13 { List.concat(out, [92, 114]) }
        else if b == 9 { List.concat(out, [92, 116]) }
        else if b < 32 {
            hi = b / 16
            lo = b % 16
            List.concat(out, [92, 117, 48, 48, hex_nibble(hi), hex_nibble(lo)])
        } else {
            List.append(out, b)
        }
    })
    match Str.from_utf8(List.append(escaped, 34)) {
        Ok(s) => s
        Err(_) => "\"\""
    }
}

hex_nibble : U8 -> U8
hex_nibble = |n| if n < 10 { 48 + n } else { 87 + n }
