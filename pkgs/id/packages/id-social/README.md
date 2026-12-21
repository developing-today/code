# id-social

A zero-dependency pure Roc package for multiplayer social state: user and character creation, multi-channel chat, and parties/guilds/lobbies. All state is explicit and deterministic, with no host imports required.

Use `social: "../package.roc"` in a sibling consumer such as [the tests](tests/package.roc).

## Modules

- **`Identity`**: Handle normalization (trim, strip single leading `@`, lowercase ASCII) and strict validation (length 3–24, `[a-z0-9_-]`, no edge/consecutive separators, reserved names), archetype/class selection with balanced `starter_stats`, point-buy stat budget conservation, avatar cosmetics validation, titles/badges management, and canonical JSON encoding.
- **`Chat`**: Multi-channel chat (`Global`, `Room`, `Guild`, `Party`, `Trade`, and canonically ordered `Dm`), thread replies, sliding-window rate limiting tracked independently of retained history, per-user mute/block filtering, monotonic unread cursors, bounded per-channel history retention, and JSON message encoding.
- **`Group`**: Parties (cap 8), custom Lobbies (cap 32), and Guilds/Clans (cap 200) with hierarchical roles (`Leader > Officer > Member`), invite/accept/decline/public-join flows, kick/leave/promote/demote/transfer leadership, ready check convergence (`Inactive` / `InProgress` / `AllReady` / `HasNotReady`), room privacy (`Public`, `InviteOnly`, `FriendsOnly`, `Private`) and capacity settings, and JSON state encoding.

## Tests

Run from `pkgs/id/packages/id-social`:

```sh
roc test tests/package.roc
```
