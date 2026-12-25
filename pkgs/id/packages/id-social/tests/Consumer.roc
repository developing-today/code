import social.Identity
import social.Chat
import social.Group

Consumer := {}.{}

# ---------------------------------------------------------------------------
# Identity: Handle normalization, rejection, archetypes, stats, cosmetics, JSON
# ---------------------------------------------------------------------------

# Oracle: normalize_handle trims ASCII whitespace, removes a single leading '@', and lowercases ASCII.
expect Identity.normalize_handle("  @Knight_One \t\n") == "knight_one"
expect Identity.normalize_handle("@@Double") == "@double"
expect Identity.validate_handle("  @Silver-Fox_9 ") == Ok("silver-fox_9")

# Oracle: invalid handles are rejected with the exact HandleError reason.
expect Identity.validate_handle("   ") == Err(EmptyHandle)
expect Identity.validate_handle("@") == Err(EmptyHandle)
expect Identity.validate_handle("ab") == Err(TooShort)
expect Identity.validate_handle("a_23456789012345678901234") == Err(TooLong)
expect Identity.validate_handle("bad space") == Err(InvalidCharacter)
expect Identity.validate_handle("bad!char") == Err(InvalidCharacter)
expect Identity.validate_handle("@@double") == Err(InvalidCharacter)
expect Identity.validate_handle("_leading") == Err(LeadingOrTrailingSeparator)
expect Identity.validate_handle("trailing-") == Err(LeadingOrTrailingSeparator)
expect Identity.validate_handle("two__under") == Err(ConsecutiveSeparators)
expect Identity.validate_handle("mix_-sep") == Err(ConsecutiveSeparators)
expect Identity.validate_handle("Admin") == Err(ReservedHandle)
expect Identity.validate_handle("@moderator") == Err(ReservedHandle)
expect Identity.validate_handle("system") == Err(ReservedHandle)

# Oracle: every archetype round-trips through its label and has balanced starter stats conserving budget.
expect List.all(Identity.all_archetypes, |arch| {
    label = Identity.archetype_label(arch)
    parsed = Identity.archetype_from_str("  ${label} ")
    stats = Identity.starter_stats(arch)
    parsed == Ok(arch) and
        Identity.validate_stats(Identity.default_stat_rules, stats) == Ok({ spent: Identity.default_stat_rules.budget, remaining: 0 }) and
        Identity.total_stats(stats) == Identity.default_stat_rules.budget + 5 * Identity.default_stat_rules.min_stat
})
expect Identity.archetype_from_str("wizard") == Err(UnknownArchetype)

# Oracle (PBT): transferring d points from stat A to stat B preserves spent, remaining, and total stats.
stat_conservation_loop : U64 -> Bool
stat_conservation_loop = |step| {
    if step == 0 {
        Bool.True
    } else {
        rules = Identity.default_stat_rules
        delta = (step % 4) + 1
        base = { vigor: 6, might: 6, agility: 6, intellect: 6, resolve: 6 }
        shifted = {
            vigor: base.vigor + delta,
            might: base.might - delta,
            agility: base.agility,
            intellect: base.intellect,
            resolve: base.resolve,
        }
        partial = {
            vigor: base.vigor,
            might: base.might - delta,
            agility: base.agility,
            intellect: base.intellect,
            resolve: base.resolve,
        }
        exact_ok = Identity.validate_stats(rules, shifted) == Ok({ spent: rules.budget, remaining: 0 })
        total_ok = Identity.total_stats(shifted) == Identity.total_stats(base)
        partial_ok = match Identity.validate_stats_partial(rules, partial) {
            Ok(p) => p.spent + p.remaining == rules.budget and p.remaining == delta
            Err(_) => Bool.False
        }
        under_rejected = Identity.validate_stats(rules, partial) == Err(UnderBudget)
        if exact_ok and total_ok and partial_ok and under_rejected {
            stat_conservation_loop(step - 1)
        } else {
            Bool.False
        }
    }
}
expect stat_conservation_loop(12)

# Oracle: stat bounds and over-budget checks reject illegal allocations.
expect Identity.validate_stats(Identity.default_stat_rules, { vigor: 0, might: 8, agility: 8, intellect: 7, resolve: 7 }) == Err(StatBelowMin)
expect Identity.validate_stats(Identity.default_stat_rules, { vigor: 11, might: 5, agility: 5, intellect: 5, resolve: 4 }) == Err(StatAboveMax)
expect Identity.validate_stats(Identity.default_stat_rules, { vigor: 7, might: 7, agility: 7, intellect: 6, resolve: 4 }) == Err(OverBudget)
expect Identity.validate_stats(Identity.default_stat_rules, { vigor: 6, might: 6, agility: 6, intellect: 6, resolve: 5 }) == Err(UnderBudget)

# Oracle: cosmetics, titles, badges, profile creation, and JSON escaping behave totals-safely.
expect Identity.validate_cosmetics(Identity.default_cosmetics) == Ok(Identity.default_cosmetics)
expect Identity.validate_cosmetics({ ..Identity.default_cosmetics, palette: "neon" }) == Err(InvalidPalette)
expect Identity.validate_cosmetics({ ..Identity.default_cosmetics, frame: "diamond" }) == Err(InvalidFrame)
expect Identity.validate_cosmetics({ ..Identity.default_cosmetics, emblem: "dragon" }) == Err(InvalidEmblem)
expect Identity.validate_cosmetics({ ..Identity.default_cosmetics, voice: "robot" }) == Err(InvalidVoice)

expect {
    req = {
        user_id: "u-42",
        raw_handle: "  @Aria_Vane ",
        display_name: "Aria \"Dawn\"",
        archetype: Ranger,
        stats: Identity.starter_stats(Ranger),
        cosmetics: Identity.default_cosmetics,
        initial_title: "Scout",
    }
    match Identity.create_profile(req, Identity.default_stat_rules) {
        Err(_) => Bool.False
        Ok(p0) => {
            p1_res = Identity.grant_title(p0, "Pathfinder")
            p2_res = match p1_res {
                Ok(p1) => Identity.grant_title(p1, "Pathfinder")
                Err(e) => Err(e)
            }
            match p2_res {
                Err(_) => Bool.False
                Ok(p2) => {
                    dedup_titles = List.len(p2.titles) == 2
                    reject_unowned = Identity.set_active_title(p2, "Champion") == Err(TitleNotOwned)
                    active_ok = match Identity.set_active_title(p2, "Pathfinder") {
                        Ok(p3) =>
                            p3.active_title == "Pathfinder" and
                                match Identity.grant_badge(p3, { id: "first_win", label: "First Win" }) {
                                    Ok(p4) =>
                                        match Identity.grant_badge(p4, { id: "first_win", label: "Duplicate" }) {
                                            Ok(p5) => {
                                                json = Identity.encode_profile_json(p5)
                                                List.len(p5.badges) == 1 and
                                                    Identity.has_badge(p5, "first_win") and
                                                    Identity.set_cosmetics(p5, { ..Identity.default_cosmetics, palette: "jade" }) != Err(InvalidPalette) and
                                                    Str.contains(json, "\"handle\":\"aria_vane\"") and
                                                    Str.contains(json, "\"display_name\":\"Aria \\\"Dawn\\\"\"") and
                                                    Str.contains(json, "\"archetype\":\"ranger\"") and
                                                    Str.contains(json, "\"spent_points\":25") and
                                                    Str.contains(json, "\"id\":\"first_win\"")
                                            }
                                            Err(_) => Bool.False
                                        }
                                    Err(_) => Bool.False
                                }
                        Err(_) => Bool.False
                    }
                    p0.handle == "aria_vane" and dedup_titles and reject_unowned and active_ok
                }
            }
        }
    }
}

# ---------------------------------------------------------------------------
# Chat: Channels, canonical DMs, visibility, mute/block, threads, rate limit, cursors, retention
# ---------------------------------------------------------------------------

# Oracle: DM channels are symmetric and isolated from non-participants.
expect Chat.dm_channel("alice", "bob") == Chat.dm_channel("bob", "alice")
expect Chat.channel_key(Chat.dm_channel("bob", "alice")) == "dm:alice|bob"
expect Chat.is_dm_participant(Chat.dm_channel("alice", "bob"), "alice")
expect Chat.is_dm_participant(Chat.dm_channel("alice", "bob"), "bob")
expect !Chat.is_dm_participant(Chat.dm_channel("alice", "bob"), "eve")

expect {
    c0 = Chat.empty(5, Chat.default_rate_limit)
    dm = Chat.dm_channel("bob", "alice")
    eve_post = Chat.post(c0, { channel: dm, sender: "eve", body: "hi", timestamp_ms: 100, reply_to: Err(NoParent) })
    eve_rejected = match eve_post {
        Err(UnauthorizedDmParticipant) => Bool.True
        _ => Bool.False
    }
    sent = Chat.post(c0, { channel: dm, sender: "alice", body: "secret plan", timestamp_ms: 100, reply_to: Err(NoParent) })
    vis_ok = match sent {
        Err(_) => Bool.False
        Ok(r1) => {
            alice_sees = List.len(Chat.visible_messages(r1.state, "alice", dm)) == 1
            bob_sees = List.len(Chat.visible_messages(r1.state, "bob", dm)) == 1
            eve_sees = List.len(Chat.visible_messages(r1.state, "eve", dm)) == 0
            # Blocking prevents future DMs and hides existing messages from the blocker.
            blocked_state = Chat.block(r1.state, "bob", "alice")
            bob_hides = List.len(Chat.visible_messages(blocked_state, "bob", dm)) == 0
            dm_blocked = match Chat.post(blocked_state, { channel: dm, sender: "alice", body: "ping", timestamp_ms: 200, reply_to: Err(NoParent) }) {
                Err(BlockedByRecipient) => Bool.True
                _ => Bool.False
            }
            alice_unreads_zero = Chat.unread_count(r1.state, "alice", dm) == 0
            bob_unreads_one = Chat.unread_count(r1.state, "bob", dm) == 1
            bob_read = Chat.mark_read(r1.state, "bob", dm, r1.message.id)
            bob_unread_after = Chat.unread_count(bob_read, "bob", dm) == 0
            # Backward cursor write must not rewind read progress.
            bob_rewound = Chat.mark_read(bob_read, "bob", dm, 0)
            cursor_monotonic = Chat.last_read_id(bob_rewound, "bob", dm) == r1.message.id
            # Unblock restores DM sending and visibility.
            unblocked = Chat.unblock(blocked_state, "bob", "alice")
            unblocked_ok = match Chat.post(unblocked, { channel: dm, sender: "alice", body: "back", timestamp_ms: 300, reply_to: Err(NoParent) }) {
                Ok(r2) => List.len(Chat.visible_messages(r2.state, "bob", dm)) == 2
                Err(_) => Bool.False
            }
            alice_sees and bob_sees and eve_sees and bob_hides and dm_blocked and
                alice_unreads_zero and bob_unreads_one and bob_unread_after and
                cursor_monotonic and unblocked_ok
        }
    }
    eve_rejected and vis_ok
}

# Oracle: multi-channel routing, thread reply validation, mute filtering, and JSON encoding.
expect {
    c0 = Chat.empty(10, Chat.default_rate_limit)
    step1 = Chat.post(c0, { channel: Global, sender: "alice", body: "Welcome \"all\"", timestamp_ms: 1000, reply_to: Err(NoParent) })
    match step1 {
        Err(_) => Bool.False
        Ok(r1) => {
            wrong_chan = Chat.post(r1.state, { channel: Trade, sender: "bob", body: "wrong", timestamp_ms: 1010, reply_to: Ok(r1.message.id) })
            missing_parent = Chat.post(r1.state, { channel: Global, sender: "bob", body: "lost", timestamp_ms: 1020, reply_to: Ok(999) })
            reply_res = Chat.post(r1.state, { channel: Global, sender: "bob", body: "hi back", timestamp_ms: 1030, reply_to: Ok(r1.message.id) })
            match (wrong_chan, missing_parent, reply_res) {
                (Err(ParentWrongChannel), Err(ParentNotFound), Ok(r2)) => {
                    guild_res = Chat.post(r2.state, { channel: Guild("oak"), sender: "carol", body: "raid at 8", timestamp_ms: 1040, reply_to: Err(NoParent) })
                    match guild_res {
                        Err(_) => Bool.False
                        Ok(r3) => {
                            muted = Chat.mute(r3.state, "alice", "bob")
                            replies_alice = Chat.thread_replies(muted, "alice", r1.message.id)
                            replies_carol = Chat.thread_replies(muted, "carol", r1.message.id)
                            json = Chat.encode_message_json(r2.message)
                            List.len(replies_alice) == 0 and
                                List.len(replies_carol) == 1 and
                                List.len(Chat.visible_messages(r3.state, "alice", Guild("oak"))) == 1 and
                                List.len(Chat.visible_messages(r3.state, "alice", Party("p1"))) == 0 and
                                Str.contains(json, "\"reply_to\":1") and
                                Str.contains(json, "\"channel\":\"global\"")
                        }
                    }
                }
                _ => Bool.False
            }
        }
    }
}

# Oracle: sliding-window rate limit enforces max_messages even when max_history_per_channel is smaller,
# and resets once messages fall outside window_ms.
expect {
    c0 = Chat.empty(2, { window_ms: 1000, max_messages: 3 })
    post_at = |st, ts, body| Chat.post(st, { channel: Room("r1"), sender: "spammer", body, timestamp_ms: ts, reply_to: Err(NoParent) })
    r1 = post_at(c0, 1000, "m1")
    r2 = match r1 { Ok(x) => post_at(x.state, 1100, "m2"), Err(e) => Err(e) }
    r3 = match r2 { Ok(x) => post_at(x.state, 1200, "m3"), Err(e) => Err(e) }
    match r3 {
        Err(_) => Bool.False
        Ok(x3) => {
            # Bounded history retained only the newest 2 messages (m2, m3).
            retained = Chat.channel_history(x3.state, Room("r1"))
            retained_ok = List.len(retained) == 2 and
                match List.first(retained) {
                    Ok(oldest) => oldest.body == "m2"
                    Err(_) => Bool.False
                }
            # 4th message within window is rate-limited even though retained history only holds 2.
            blocked_4th = match post_at(x3.state, 1500, "m4") {
                Err(RateLimited) => Bool.True
                _ => Bool.False
            }
            # At timestamp 2001, m1 (1000) is strictly older than cutoff 1001, so a new message succeeds.
            allowed_after = match post_at(x3.state, 2001, "m4") {
                Ok(x4) => List.len(Chat.channel_history(x4.state, Room("r1"))) == 2
                Err(_) => Bool.False
            }
            # Messages in another channel are unaffected by r1's bounded retention.
            other_chan = match Chat.post(x3.state, { channel: Trade, sender: "trader", body: "wts", timestamp_ms: 1500, reply_to: Err(NoParent) }) {
                Ok(xt) => List.len(Chat.channel_history(xt.state, Room("r1"))) == 2 and List.len(Chat.channel_history(xt.state, Trade)) == 1
                Err(_) => Bool.False
            }
            retained_ok and blocked_4th and allowed_after and other_chan
        }
    }
}

# ---------------------------------------------------------------------------
# Group: Guild/Party/Lobby permissions, leadership conservation, privacy/cap, ready checks
# ---------------------------------------------------------------------------

# Oracle: group creation validates ID, name, and kind-specific capacity limits.
expect match Group.create({ id: "", kind: Party, name: "A", leader_id: "u1", privacy: Private, capacity: 4 }) {
    Err(EmptyId) => Bool.True
    _ => Bool.False
}
expect match Group.create({ id: "p1", kind: Party, name: "   ", leader_id: "u1", privacy: Private, capacity: 4 }) {
    Err(EmptyName) => Bool.True
    _ => Bool.False
}
expect match Group.create({ id: "p1", kind: Party, name: "Too Big", leader_id: "u1", privacy: Private, capacity: 9 }) {
    Err(InvalidCapacity) => Bool.True
    _ => Bool.False
}
expect match Group.create({ id: "g1", kind: Guild, name: "Zero", leader_id: "u1", privacy: InviteOnly, capacity: 0 }) {
    Err(InvalidCapacity) => Bool.True
    _ => Bool.False
}

# Oracle: guild permission matrix enforces Leader > Officer > Member and conserves exactly one Leader.
expect {
    g0_res = Group.create({ id: "g1", kind: Guild, name: "Iron Watch", leader_id: "lead", privacy: InviteOnly, capacity: 5 })
    g1_res = match g0_res { Ok(g) => Group.invite(g, "lead", "off"), Err(e) => Err(e) }
    g2_res = match g1_res { Ok(g) => Group.accept_invite(g, "off"), Err(e) => Err(e) }
    g3_res = match g2_res { Ok(g) => Group.promote(g, "lead", "off"), Err(e) => Err(e) }
    g4_res = match g3_res { Ok(g) => Group.invite(g, "off", "mem"), Err(e) => Err(e) }
    g5_res = match g4_res { Ok(g) => Group.accept_invite(g, "mem"), Err(e) => Err(e) }
    g6_res = match g5_res { Ok(g) => Group.invite(g, "off", "mem2"), Err(e) => Err(e) }
    g7_res = match g6_res { Ok(g) => Group.accept_invite(g, "mem2"), Err(e) => Err(e) }
    match g7_res {
        Err(_) => Bool.False
        Ok(g) => {
            mem_cannot_invite = Group.invite(g, "mem", "outsider") == Err(PermissionDenied)
            mem_cannot_kick = Group.kick(g, "mem", "mem2") == Err(PermissionDenied)
            mem_cannot_promote = Group.promote(g, "mem", "mem2") == Err(PermissionDenied)
            mem_cannot_settings = Group.update_settings(g, "mem", { name: "X", privacy: Public, capacity: 5 }) == Err(PermissionDenied)
            off_cannot_kick_lead = Group.kick(g, "off", "lead") == Err(CannotKickEqualOrHigher)
            off_cannot_promote = Group.promote(g, "off", "mem") == Err(PermissionDenied)
            off_cannot_demote = Group.demote(g, "off", "mem") == Err(PermissionDenied)
            off_cannot_settings = Group.update_settings(g, "off", { name: "X", privacy: Public, capacity: 5 }) == Err(PermissionDenied)
            lead_cannot_leave = Group.leave(g, "lead") == Err(LeaderMustTransfer)
            cap_below_rejected = Group.update_settings(g, "lead", { name: "Iron Watch", privacy: InviteOnly, capacity: 3 }) == Err(CapacityBelowCurrent)
            off_can_kick_mem = match Group.kick(g, "off", "mem2") {
                Ok(after_kick) => !Group.is_member(after_kick, "mem2") and Group.leader_count(after_kick) == 1
                Err(_) => Bool.False
            }
            # Promoting an Officer transfers leadership and demotes the previous Leader to Officer.
            transfer_ok = match Group.promote(g, "lead", "off") {
                Ok(transferred) =>
                    Group.leader_count(transferred) == 1 and
                        Group.member_role(transferred, "off") == Ok(Leader) and
                        Group.member_role(transferred, "lead") == Ok(Officer) and
                        match Group.leave(transferred, "lead") {
                            Ok(after_leave) => Group.leader_count(after_leave) == 1 and !Group.is_member(after_leave, "lead")
                            Err(_) => Bool.False
                        }
                Err(_) => Bool.False
            }
            demote_ok = match Group.demote(g, "lead", "off") {
                Ok(demoted) => Group.member_role(demoted, "off") == Ok(Member) and Group.leader_count(demoted) == 1
                Err(_) => Bool.False
            }
            mem_cannot_invite and mem_cannot_kick and mem_cannot_promote and mem_cannot_settings and
                off_cannot_kick_mem_check(g) and off_cannot_kick_lead and off_cannot_promote and
                off_cannot_demote and off_cannot_settings and lead_cannot_leave and
                cap_below_rejected and off_can_kick_mem and transfer_ok and demote_ok
        }
    }
}

off_cannot_kick_mem_check : Group.State -> Bool
off_cannot_kick_mem_check = |g|
    match Group.kick(g, "off", "off") {
        Err(CannotKickSelf) => Bool.True
        _ => Bool.False
    }

# Oracle: Public lobby allows direct join up to capacity; Private rejects direct join; ready check converges.
expect {
    l0 = Group.create({ id: "lob-1", kind: Lobby, name: "Arena", leader_id: "host", privacy: Public, capacity: 3 })
    l1 = match l0 { Ok(g) => Group.join_public(g, "p2"), Err(e) => Err(e) }
    l2 = match l1 { Ok(g) => Group.join_public(g, "p3"), Err(e) => Err(e) }
    match l2 {
        Err(_) => Bool.False
        Ok(lobby) => {
            full_rejected = Group.join_public(lobby, "p4") == Err(GroupFull)
            mem_cannot_start = Group.start_ready_check(lobby, "p2") == Err(PermissionDenied)
            private_blocks_join = match Group.update_settings(lobby, "host", { name: "Arena Locked", privacy: Private, capacity: 3 }) {
                Ok(priv) => Group.join_public(priv, "p4") == Err(PermissionDenied)
                Err(_) => Bool.False
            }
            ready_flow = match Group.start_ready_check(lobby, "host") {
                Err(_) => Bool.False
                Ok(rc0) => {
                    s_start = Group.ready_check_outcome(rc0) == InProgress
                    rc1 = Group.set_ready(rc0, "p2", Bool.True)
                    rc2 = match rc1 { Ok(g) => Group.set_ready(g, "p3", Bool.False), Err(e) => Err(e) }
                    rc3 = match rc2 { Ok(g) => Group.set_ready(g, "p3", Bool.True), Err(e) => Err(e) }
                    converged = match (rc1, rc2, rc3) {
                        (Ok(g1), Ok(g2), Ok(g3)) =>
                            Group.ready_check_outcome(g1) == InProgress and
                                Group.ready_check_outcome(g2) == HasNotReady and
                                Group.ready_check_outcome(g3) == AllReady and
                                Group.is_all_ready(g3) and
                                match Group.finish_ready_check(g3, "host") {
                                    Ok(done) => Group.ready_check_outcome(done) == Inactive and !Group.is_all_ready(done)
                                    Err(_) => Bool.False
                                }
                        _ => Bool.False
                    }
                    s_start and converged and Str.contains(Group.encode_group_json(rc0), "\"privacy\":\"public\"")
                }
            }
            full_rejected and mem_cannot_start and private_blocks_join and ready_flow
        }
    }
}

# Oracle (PBT): a ready check converges to AllReady iff every member marks Ready,
# regardless of response order across a 4-member party.
expect {
    p0 = Group.create({ id: "p-conv", kind: Party, name: "Raid", leader_id: "u1", privacy: Public, capacity: 4 })
    p1 = match p0 { Ok(g) => Group.join_public(g, "u2"), Err(e) => Err(e) }
    p2 = match p1 { Ok(g) => Group.join_public(g, "u3"), Err(e) => Err(e) }
    p3 = match p2 { Ok(g) => Group.join_public(g, "u4"), Err(e) => Err(e) }
    p4 = match p3 { Ok(g) => Group.start_ready_check(g, "u1"), Err(e) => Err(e) }
    match p4 {
        Err(_) => Bool.False
        Ok(rc) => {
            orders = [
                ["u2", "u3", "u4"],
                ["u4", "u3", "u2"],
                ["u3", "u2", "u4"],
                ["u3", "u4", "u2"],
            ]
            List.all(orders, |order| {
                final_res = List.fold(order, Ok(rc), |acc, uid|
                    match acc {
                        Err(e) => Err(e)
                        Ok(st) => Group.set_ready(st, uid, Bool.True)
                    }
                )
                match final_res {
                    Ok(done) => Group.ready_check_outcome(done) == AllReady and Group.leader_count(done) == 1
                    Err(_) => Bool.False
                }
            })
        }
    }
}
