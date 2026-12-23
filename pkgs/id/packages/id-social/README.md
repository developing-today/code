# id-social

A zero-dependency pure Roc package for multiplayer social state: user and character creation, multi-channel chat, and parties/guilds/lobbies. All state is explicit and deterministic, with no host imports required.

Use `social: "../package.roc"` in a sibling consumer such as [the tests](tests/package.roc).

## Modules

- **`Identity`**: Handle normalization (trim, strip single leading `@`, lowercase ASCII) and strict validation (length 3–24, `[a-z0-9_-]`, no edge/consecutive separators, reserved names; `HandleError` covers `EmptyHandle`, `TooShort`, `TooLong`, `InvalidCharacter`, `LeadingOrTrailingSeparator`, `ConsecutiveSeparators`, `ReservedHandle`), six archetypes (`Warrior`, `Ranger`, `Mage`, `Rogue`, `Cleric`, `Artificer`) with balanced `starter_stats`, point-buy stat rules (`default_stat_rules`: `min_stat: 1`, `max_stat: 10`, `budget: 25`; `StatsError`: `StatBelowMin`, `StatAboveMax`, `OverBudget`, `UnderBudget`), avatar cosmetics validation (`default_cosmetics`: `cobalt`/`iron`/`shield`/`neutral`; `CosmeticsError`: `InvalidPalette`, `InvalidFrame`, `InvalidEmblem`, `InvalidVoice`), titles/badges management, and canonical JSON encoding.
- **`Chat`**: Multi-channel chat (`Global`, `Room`, `Guild`, `Party`, `Trade`, and canonically ordered `Dm`), thread replies, `max_body_bytes = 500`, sliding-window rate limiting (`default_rate_limit`: `window_ms: 5000`, `max_messages: 5`) tracked independently of retained history, per-user mute/block filtering, monotonic unread cursors, bounded per-channel history retention, `PostError` (`EmptySender`, `EmptyBody`, `BodyTooLong`, `InvalidChannel`, `RateLimited`, `ParentNotFound`, `ParentWrongChannel`, `UnauthorizedDmParticipant`, `BlockedByRecipient`), and JSON message encoding.
- **`Group`**: Parties (cap 8), custom Lobbies (cap 32), and Guilds/Clans (cap 200) with 64-byte UTF-8 group name cap (`NameTooLong`), hierarchical roles (`Leader > Officer > Member`), invite/accept/decline/public-join flows, kick/leave/promote/demote/transfer leadership, ready check convergence (`Inactive` / `InProgress` / `AllReady` / `HasNotReady`), room privacy (`Public`, `InviteOnly`, `FriendsOnly`, `Private`) and capacity settings (`1..=max_capacity_for_kind`), typed `Group.Error` variants (including `InvalidCapacity`, `CapacityBelowCurrent`, `PermissionDenied`, `LeaderMustTransfer`, `ReadyCheckNotActive`, `GroupFull`, `GroupEmpty`), and JSON state encoding.

## Tests

Run from `pkgs/id/packages/id-social`:

```sh
roc test tests/package.roc
```
