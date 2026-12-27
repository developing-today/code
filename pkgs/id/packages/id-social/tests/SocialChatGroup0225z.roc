import social.Chat
import social.Group

SocialChatGroup0225z := {}.{}

# Chat DM canonicalization, moderation mute/block toggling, and unread cursor progression.
expect {
    dm_ab = Chat.dm_channel("alice", "bob")
    dm_ba = Chat.dm_channel("bob", "alice")
    dm_ok =
        dm_ab == dm_ba and
        Chat.channel_key(dm_ab) == Chat.channel_key(dm_ba) and
        Chat.is_dm_participant(dm_ab, "alice") and
        Chat.is_dm_participant(dm_ab, "bob") and
        !Chat.is_dm_participant(dm_ab, "carol")

    st0 = Chat.empty(16, Chat.default_rate_limit)
    st_m1 = Chat.mute(st0, "alice", "troll")
    st_m2 = Chat.unmute(st_m1, "alice", "troll")
    st_b1 = Chat.block(st_m2, "alice", "spammer")
    st_b2 = Chat.unblock(st_b1, "alice", "spammer")
    mod_ok =
        Chat.is_muted(st_m1, "alice", "troll") and
        !Chat.is_muted(st_m2, "alice", "troll") and
        Chat.is_blocked(st_b1, "alice", "spammer") and
        !Chat.is_blocked(st_b2, "alice", "spammer")

    unread_ok = match Chat.post(st0, {
        channel: Global,
        sender: "bob",
        body: "hello world",
        timestamp_ms: 1000,
        reply_to: Err(NoParent),
    }) {
        Err(_) => Bool.False
        Ok(res) => {
            st1 = res.state
            msg = res.message
            st_read = Chat.mark_read(st1, "alice", Global, msg.id)
            Chat.unread_count(st1, "alice", Global) == 1 and
                Chat.last_read_id(st_read, "alice", Global) == msg.id and
                Chat.unread_count(st_read, "alice", Global) == 0
        }
    }

    dm_ok and mod_ok and unread_ok
}

# Group creation validation, invite flow, and ready-check lifecycle.
expect {
    bad_id = Group.create({
        id: "",
        kind: Party,
        name: "Alpha",
        leader_id: "alice",
        privacy: InviteOnly,
        capacity: 4,
    })
    bad_name = Group.create({
        id: "g1",
        kind: Party,
        name: "",
        leader_id: "alice",
        privacy: InviteOnly,
        capacity: 4,
    })
    bad_cap = Group.create({
        id: "g1",
        kind: Party,
        name: "Alpha",
        leader_id: "alice",
        privacy: InviteOnly,
        capacity: 0,
    })

    guards_ok =
        bad_id == Err(EmptyId) and
        bad_name == Err(EmptyName) and
        bad_cap == Err(InvalidCapacity)

    flow_ok = match Group.create({
        id: "g1",
        kind: Party,
        name: "Alpha",
        leader_id: "alice",
        privacy: InviteOnly,
        capacity: 4,
    }) {
        Err(_) => Bool.False
        Ok(g0) => match Group.invite(g0, "alice", "bob") {
            Err(_) => Bool.False
            Ok(g1) => match Group.accept_invite(g1, "bob") {
                Err(_) => Bool.False
                Ok(g2) => match Group.start_ready_check(g2, "alice") {
                    Err(_) => Bool.False
                    Ok(g3) => match Group.set_ready(g3, "bob", Bool.True) {
                        Err(_) => Bool.False
                        Ok(g4) => match Group.finish_ready_check(g4, "alice") {
                            Err(_) => Bool.False
                            Ok(g5) =>
                                Group.is_member(g2, "alice") and
                                Group.is_member(g2, "bob") and
                                Group.member_role(g2, "alice") == Ok(Leader) and
                                Group.member_role(g2, "bob") == Ok(Member) and
                                Group.leader_count(g2) == 1 and
                                Group.ready_check_outcome(g4) == AllReady and
                                Group.is_all_ready(g4) and
                                Group.ready_check_outcome(g5) == Inactive
                        }
                    }
                }
            }
        }
    }

    guards_ok and flow_ok
}
