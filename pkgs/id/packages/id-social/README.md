# id-social

A pure Roc package for multiplayer social state: user and character creation, multi-channel chat, and parties/guilds/lobbies. All state is explicit and deterministic, with no host imports required; `package.roc` depends only on the sibling `id-foundation` package (`foundation: "../id-foundation/package.roc"`).

Use `social: "../package.roc"` in a sibling consumer such as [the tests](tests/package.roc).

## Modules

- **`Identity`**: Handle normalization (`normalize_handle`: trim, strip single leading `@`, lowercase ASCII) and strict validation (`validate_handle`: length 3–24, `[a-z0-9_-]`, no edge/consecutive separators, reserved names), archetype/class selection (`Archetype`: `Warrior`, `Ranger`, `Mage`, `Rogue`, `Cleric`, `Artificer`; `all_archetypes`, `archetype_label`, `archetype_from_str`) with balanced `starter_stats`, point-buy stat budget checks (`default_stat_rules`, `total_stats`, `spent_points`, `validate_stats`, `validate_stats_partial`), avatar cosmetics (`default_cosmetics`, `allowed_palettes` / `allowed_frames` / `allowed_emblems` / `allowed_voices`, `validate_cosmetics`, `set_cosmetics`), profile creation (`create_profile`), titles/badges (`grant_title`, `has_title`, `set_active_title`, `grant_badge`, `has_badge`), and canonical JSON encoding (`encode_stats_json`, `encode_cosmetics_json`, `encode_profile_json`).
- **`Chat`**: Multi-channel chat (`Global`, `Room`, `Guild`, `Party`, `Trade`, and canonically ordered `Dm` via `dm_channel`, `canonicalize_channel`, `channel_key`, `channel_label`, `is_dm_participant`), posting (`empty`, `post`, `max_body_bytes` = `500`), sliding-window rate limiting (`default_rate_limit` = `5` messages per `5000` ms) tracked independently of retained history, per-user mute/block filtering (`mute`, `unmute`, `is_muted`, `block`, `unblock`, `is_blocked`, `visible_messages`), bounded history and thread replies (`channel_history`, `thread_replies`), monotonic unread cursors (`mark_read`, `last_read_id`, `unread_count`), and JSON message encoding (`encode_message_json`).
- **`Group`**: Parties (cap 8), custom Lobbies (cap 32), and Guilds/Clans (cap 200) via `max_capacity_for_kind` and `create`, with hierarchical roles (`Leader > Officer > Member`; `is_member`, `member_role`, `leader_count`), invite/public-join flows (`invite`, `accept_invite`, `decline_invite`, `join_public`), moderation and role changes (`kick`, `leave`, `promote`, `demote`, `transfer_leadership`), ready-check convergence (`start_ready_check`, `set_ready`, `ready_check_outcome`, `is_all_ready`, `finish_ready_check` across `Inactive` / `InProgress` / `AllReady` / `HasNotReady`), room privacy (`Public`, `InviteOnly`, `FriendsOnly`, `Private`) and capacity settings (`update_settings`, plus `kind_label` / `role_label` / `privacy_label` / `ready_label`), and JSON state encoding (`encode_group_json`).

## Exported Types

- **`Identity`**: `Archetype`, `Stats`, `StatRules`, `Cosmetics`, `Badge`, `Profile`, `CreateRequest`, `HandleError`, `StatsError`, `CosmeticsError`, `CreateError`.
- **`Chat`**: `Channel`, `Message`, `RateLimit`, `Moderation`, `Cursor`, `SendRecord`, `State`, `PostRequest`, `PostError`.
- **`Group`**: `Kind`, `Role`, `Privacy`, `ReadyStatus`, `ReadyOutcome`, `MemberEntry`, `Invite`, `Settings`, `CreateRequest`, `State`, `Error`.

## Tests

Run from `pkgs/id/packages/id-social`:

```sh
roc test tests/package.roc
```

## Package export boundary and test entry list

- **Exposed package modules (`package.roc`)**: `package [Identity, Chat, Group] { foundation: "../id-foundation/package.roc" }` (`Identity.roc`, `Chat.roc`, and `Group.roc` import `foundation.Ascii` and `foundation.JsonString`).
- **Test entry list (`tests/package.roc`)**: `package [Consumer] { social: "../package.roc" }`. Additional test module `tests/SocialChatGroup0225z.roc` exists in `tests/` (importing `social.Chat` and `social.Group`) but is not yet listed in `tests/package.roc`.
