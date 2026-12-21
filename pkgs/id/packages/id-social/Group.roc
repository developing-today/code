## Parties, guilds/clans, and custom lobbies with roles, invites, moderation,
## ready checks, privacy controls, and capacity enforcement.
Group := {}.{
    Kind : [Party, Guild, Lobby]
    Role : [Leader, Officer, Member]
    Privacy : [Public, InviteOnly, FriendsOnly, Private]
    ReadyStatus : [Pending, Ready, NotReady]
    ReadyOutcome : [Inactive, InProgress, AllReady, HasNotReady]

    MemberEntry : {
        user_id : Str,
        role : Role,
        ready : ReadyStatus,
    }

    Invite : {
        user_id : Str,
        invited_by : Str,
    }

    Settings : {
        name : Str,
        privacy : Privacy,
        capacity : U64,
    }

    CreateRequest : {
        id : Str,
        kind : Kind,
        name : Str,
        leader_id : Str,
        privacy : Privacy,
        capacity : U64,
    }

    State : {
        id : Str,
        kind : Kind,
        settings : Settings,
        members : List(MemberEntry),
        invites : List(Invite),
        ready_check_active : Bool,
        ready_check_round : U64,
    }

    Error : [
        EmptyId,
        EmptyName,
        NameTooLong,
        InvalidCapacity,
        CapacityBelowCurrent,
        AlreadyMember,
        NotMember,
        NotInvited,
        AlreadyInvited,
        CannotInviteSelf,
        PermissionDenied,
        CannotKickSelf,
        CannotKickEqualOrHigher,
        LeaderMustTransfer,
        AlreadyLeader,
        CannotTargetLeader,
        ReadyCheckNotActive,
        GroupFull,
        GroupEmpty,
    ]

    max_capacity_for_kind : Kind -> U64
    max_capacity_for_kind = |kind| match kind {
        Party => 8
        Lobby => 32
        Guild => 200
    }

    kind_label : Kind -> Str
    kind_label = |kind| match kind {
        Party => "party"
        Guild => "guild"
        Lobby => "lobby"
    }

    role_label : Role -> Str
    role_label = |role| match role {
        Leader => "leader"
        Officer => "officer"
        Member => "member"
    }

    privacy_label : Privacy -> Str
    privacy_label = |privacy| match privacy {
        Public => "public"
        InviteOnly => "invite_only"
        FriendsOnly => "friends_only"
        Private => "private"
    }

    ready_label : ReadyStatus -> Str
    ready_label = |status| match status {
        Pending => "pending"
        Ready => "ready"
        NotReady => "not_ready"
    }

    create : CreateRequest -> Try(State, Error)
    create = |req| {
        id = trim_ascii_str(req.id)
        name = trim_ascii_str(req.name)
        leader_id = trim_ascii_str(req.leader_id)
        if id == "" or leader_id == "" {
            Err(EmptyId)
        } else if name == "" {
            Err(EmptyName)
        } else if Str.count_utf8_bytes(name) > 64 {
            Err(NameTooLong)
        } else if req.capacity == 0 or req.capacity > max_capacity_for_kind(req.kind) {
            Err(InvalidCapacity)
        } else {
            Ok({
                id,
                kind: req.kind,
                settings: { name, privacy: req.privacy, capacity: req.capacity },
                members: [{ user_id: leader_id, role: Leader, ready: NotReady }],
                invites: [],
                ready_check_active: Bool.False,
                ready_check_round: 0,
            })
        }
    }

    is_member : State, Str -> Bool
    is_member = |state, user_id| List.any(state.members, |m| m.user_id == user_id)

    member_role : State, Str -> Try(Role, [NotMember])
    member_role = |state, user_id|
        match List.find_first(state.members, |m| m.user_id == user_id) {
            Ok(m) => Ok(m.role)
            Err(NotFound) => Err(NotMember)
        }

    leader_count : State -> U64
    leader_count = |state|
        List.count_if(state.members, |m| m.role == Leader)

    ## Invite a user. Only Leaders and Officers may invite. Respects capacity and duplicates.
    invite : State, Str, Str -> Try(State, Error)
    invite = |state, actor_id, raw_target_id| {
        target_id = trim_ascii_str(raw_target_id)
        if target_id == "" {
            Err(EmptyId)
        } else if actor_id == target_id {
            Err(CannotInviteSelf)
        } else {
            match member_role(state, actor_id) {
                Err(NotMember) => Err(NotMember)
                Ok(role) =>
                    if !is_staff(role) {
                        Err(PermissionDenied)
                    } else if is_member(state, target_id) {
                        Err(AlreadyMember)
                    } else if List.any(state.invites, |inv| inv.user_id == target_id) {
                        Err(AlreadyInvited)
                    } else if List.len(state.members) >= state.settings.capacity {
                        Err(GroupFull)
                    } else {
                        Ok({
                            ..state,
                            invites: List.append(state.invites, { user_id: target_id, invited_by: actor_id }),
                        })
                    }
            }
        }
    }

    ## Accept a pending invite and join as Member.
    accept_invite : State, Str -> Try(State, Error)
    accept_invite = |state, user_id| {
        if is_member(state, user_id) {
            Err(AlreadyMember)
        } else if !List.any(state.invites, |inv| inv.user_id == user_id) {
            Err(NotInvited)
        } else if List.len(state.members) >= state.settings.capacity {
            Err(GroupFull)
        } else {
            initial_ready = if state.ready_check_active { Pending } else { NotReady }
            Ok({
                ..state,
                invites: List.keep_if(state.invites, |inv| inv.user_id != user_id),
                members: List.append(state.members, { user_id, role: Member, ready: initial_ready }),
            })
        }
    }

    decline_invite : State, Str -> Try(State, Error)
    decline_invite = |state, user_id| {
        if !List.any(state.invites, |inv| inv.user_id == user_id) {
            Err(NotInvited)
        } else {
            Ok({
                ..state,
                invites: List.keep_if(state.invites, |inv| inv.user_id != user_id),
            })
        }
    }

    ## Join a Public room/group directly without an invitation.
    join_public : State, Str -> Try(State, Error)
    join_public = |state, raw_user_id| {
        user_id = trim_ascii_str(raw_user_id)
        if user_id == "" {
            Err(EmptyId)
        } else if state.settings.privacy != Public {
            Err(PermissionDenied)
        } else if is_member(state, user_id) {
            Err(AlreadyMember)
        } else if List.len(state.members) >= state.settings.capacity {
            Err(GroupFull)
        } else {
            initial_ready = if state.ready_check_active { Pending } else { NotReady }
            Ok({
                ..state,
                invites: List.keep_if(state.invites, |inv| inv.user_id != user_id),
                members: List.append(state.members, { user_id, role: Member, ready: initial_ready }),
            })
        }
    }

    ## Kick a strictly lower-ranked member (Leader > Officer > Member).
    kick : State, Str, Str -> Try(State, Error)
    kick = |state, actor_id, target_id| {
        if actor_id == target_id {
            Err(CannotKickSelf)
        } else {
            match member_role(state, actor_id) {
                Err(NotMember) => Err(NotMember)
                Ok(actor_role) =>
                    match member_role(state, target_id) {
                        Err(NotMember) => Err(NotMember)
                        Ok(target_role) =>
                            if actor_role == Member {
                                Err(PermissionDenied)
                            } else if role_rank(actor_role) <= role_rank(target_role) {
                                Err(CannotKickEqualOrHigher)
                            } else {
                                Ok({
                                    ..state,
                                    members: List.keep_if(state.members, |m| m.user_id != target_id),
                                })
                            }
                    }
            }
        }
    }

    ## Leave a group. A Leader must transfer leadership first if other members remain.
    leave : State, Str -> Try(State, Error)
    leave = |state, user_id|
        match member_role(state, user_id) {
            Err(NotMember) => Err(NotMember)
            Ok(Leader) =>
                if List.len(state.members) > 1 {
                    Err(LeaderMustTransfer)
                } else {
                    Ok({
                        ..state,
                        members: [],
                        ready_check_active: Bool.False,
                    })
                }
            Ok(_) => Ok({
                ..state,
                members: List.keep_if(state.members, |m| m.user_id != user_id),
            })
        }

    ## Promote a member one step (Member -> Officer, or Officer -> Leader with former Leader becoming Officer).
    promote : State, Str, Str -> Try(State, Error)
    promote = |state, actor_id, target_id|
        match member_role(state, actor_id) {
            Err(NotMember) => Err(NotMember)
            Ok(actor_role) =>
                match member_role(state, target_id) {
                    Err(NotMember) => Err(NotMember)
                    Ok(target_role) =>
                        if actor_role != Leader {
                            Err(PermissionDenied)
                        } else {
                            match target_role {
                                Member => Ok({
                                    ..state,
                                    members: set_member_role(state.members, target_id, Officer),
                                })
                                Officer => {
                                    promoted = set_member_role(state.members, target_id, Leader)
                                    swapped = set_member_role(promoted, actor_id, Officer)
                                    Ok({ ..state, members: swapped })
                                }
                                Leader => Err(AlreadyLeader)
                            }
                        }
                }
        }

    ## Demote an Officer back to Member. Only the Leader may demote.
    demote : State, Str, Str -> Try(State, Error)
    demote = |state, actor_id, target_id|
        match member_role(state, actor_id) {
            Err(NotMember) => Err(NotMember)
            Ok(actor_role) =>
                match member_role(state, target_id) {
                    Err(NotMember) => Err(NotMember)
                    Ok(target_role) =>
                        if actor_role != Leader {
                            Err(PermissionDenied)
                        } else {
                            match target_role {
                                Officer => Ok({
                                    ..state,
                                    members: set_member_role(state.members, target_id, Member),
                                })
                                Leader => Err(CannotTargetLeader)
                                Member => Ok(state)
                            }
                        }
                }
        }

    ## Directly transfer leadership to another member; former Leader becomes Officer.
    transfer_leadership : State, Str, Str -> Try(State, Error)
    transfer_leadership = |state, actor_id, target_id|
        if actor_id == target_id {
            Err(AlreadyLeader)
        } else {
            match member_role(state, actor_id) {
                Err(NotMember) => Err(NotMember)
                Ok(actor_role) =>
                    match member_role(state, target_id) {
                        Err(NotMember) => Err(NotMember)
                        Ok(_) =>
                            if actor_role != Leader {
                                Err(PermissionDenied)
                            } else {
                                promoted = set_member_role(state.members, target_id, Leader)
                                swapped = set_member_role(promoted, actor_id, Officer)
                                Ok({ ..state, members: swapped })
                            }
                    }
            }
        }

    ## Update room/group name, privacy, and capacity. Only the Leader may modify settings.
    update_settings : State, Str, Settings -> Try(State, Error)
    update_settings = |state, actor_id, raw_settings|
        match member_role(state, actor_id) {
            Err(NotMember) => Err(NotMember)
            Ok(role) => {
                name = trim_ascii_str(raw_settings.name)
                if role != Leader {
                    Err(PermissionDenied)
                } else if name == "" {
                    Err(EmptyName)
                } else if Str.count_utf8_bytes(name) > 64 {
                    Err(NameTooLong)
                } else if raw_settings.capacity == 0 or raw_settings.capacity > max_capacity_for_kind(state.kind) {
                    Err(InvalidCapacity)
                } else if raw_settings.capacity < List.len(state.members) {
                    Err(CapacityBelowCurrent)
                } else {
                    Ok({
                        ..state,
                        settings: { name, privacy: raw_settings.privacy, capacity: raw_settings.capacity },
                    })
                }
            }
        }

    ## Initiate a ready check. Only Leader or Officer may start; initiator is marked Ready, others Pending.
    start_ready_check : State, Str -> Try(State, Error)
    start_ready_check = |state, actor_id|
        if List.len(state.members) == 0 {
            Err(GroupEmpty)
        } else {
            match member_role(state, actor_id) {
                Err(NotMember) => Err(NotMember)
                Ok(role) =>
                    if !is_staff(role) {
                        Err(PermissionDenied)
                    } else {
                        reset_members = List.map(state.members, |m| {
                            ..m,
                            ready: if m.user_id == actor_id { Ready } else { Pending },
                        })
                        Ok({
                            ..state,
                            members: reset_members,
                            ready_check_active: Bool.True,
                            ready_check_round: state.ready_check_round + 1,
                        })
                    }
            }
        }

    ## Record a member's response to an active ready check.
    set_ready : State, Str, Bool -> Try(State, Error)
    set_ready = |state, user_id, is_ready|
        if !state.ready_check_active {
            Err(ReadyCheckNotActive)
        } else if !is_member(state, user_id) {
            Err(NotMember)
        } else {
            next_status = if is_ready { Ready } else { NotReady }
            next_members = List.map(state.members, |m|
                if m.user_id == user_id { { ..m, ready: next_status } } else { m }
            )
            Ok({ ..state, members: next_members })
        }

    ## Evaluate current convergence status of the ready check.
    ready_check_outcome : State -> ReadyOutcome
    ready_check_outcome = |state|
        if !state.ready_check_active {
            Inactive
        } else if List.len(state.members) == 0 {
            Inactive
        } else if List.any(state.members, |m| m.ready == NotReady) {
            HasNotReady
        } else if List.any(state.members, |m| m.ready == Pending) {
            InProgress
        } else {
            AllReady
        }

    is_all_ready : State -> Bool
    is_all_ready = |state| ready_check_outcome(state) == AllReady

    finish_ready_check : State, Str -> Try(State, Error)
    finish_ready_check = |state, actor_id|
        match member_role(state, actor_id) {
            Err(NotMember) => Err(NotMember)
            Ok(role) =>
                if !is_staff(role) {
                    Err(PermissionDenied)
                } else {
                    Ok({
                        ..state,
                        ready_check_active: Bool.False,
                        members: List.map(state.members, |m| { ..m, ready: NotReady }),
                    })
                }
        }

    encode_group_json : State -> Str
    encode_group_json = |state| {
        members_json = Str.join_with(
            List.map(state.members, |m|
                "{\"user_id\":${quote_json(m.user_id)},\"role\":\"${role_label(m.role)}\",\"ready\":\"${ready_label(m.ready)}\"}"
            ),
            ",",
        )
        invites_json = Str.join_with(
            List.map(state.invites, |inv|
                "{\"user_id\":${quote_json(inv.user_id)},\"invited_by\":${quote_json(inv.invited_by)}}"
            ),
            ",",
        )
        active = if state.ready_check_active { "true" } else { "false" }
        Str.join_with([
            "{\"id\":${quote_json(state.id)}",
            "\"kind\":\"${kind_label(state.kind)}\"",
            "\"name\":${quote_json(state.settings.name)}",
            "\"privacy\":\"${privacy_label(state.settings.privacy)}\"",
            "\"capacity\":${U64.to_str(state.settings.capacity)}",
            "\"ready_check_active\":${active}",
            "\"ready_check_round\":${U64.to_str(state.ready_check_round)}",
            "\"members\":[${members_json}]",
            "\"invites\":[${invites_json}]}",
        ], ",")
    }
}

role_rank : Group.Role -> U64
role_rank = |role| match role {
    Leader => 3
    Officer => 2
    Member => 1
}

is_staff : Group.Role -> Bool
is_staff = |role| match role {
    Leader => Bool.True
    Officer => Bool.True
    Member => Bool.False
}

set_member_role : List(Group.MemberEntry), Str, Group.Role -> List(Group.MemberEntry)
set_member_role = |members, user_id, new_role|
    List.map(members, |m| if m.user_id == user_id { { ..m, role: new_role } } else { m })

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
