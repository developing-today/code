# Groups, documents, claims and keys

Source: `pkgs/id/crates/id-cli/src/cli/mod.rs`, `pkgs/id/crates/id-cli/src/cli/groups.rs`, `pkgs/id/crates/id-cli/src/cli/doc.rs`, `pkgs/id/crates/id-cli/src/cli/claim.rs`, `pkgs/id/crates/id-cli/src/cli/talk.rs`, `pkgs/id/crates/id-cli/src/cli/writer_sets.rs`, `pkgs/id/crates/id-cli/src/cli/hosted.rs`, `pkgs/id/crates/id-cli/src/cli/login.rs`, `pkgs/id/crates/id-cli/src/cli/setup.rs`, `pkgs/id/crates/id-cli/src/cli/petname.rs`, `pkgs/id/crates/id-cli/src/cli/moderation.rs` under https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-cli/src/cli/mod.rs — provenance only; this chapter is complete without following it.

This chapter covers the event-backed identity surface of `id`: `group` with `delegate` and `revoke`; `doc`; `claim`; `talk`; `writer-sets`; `hosted`; the identity commands `id`, `key`, `keyset`, `login`, `setup` and `peers`; and the local inspection commands `petname` and `moderation`. The concepts behind them are in [Identity, the directory and groups](../concepts/identity-directory.md) and [Events and the signed audit chain](../concepts/events.md). The event-backed claims here are a separate store from the file tags of [The tag family](cli-tags.md).

Two global flags place the stores (see [The id command line](cli.md) and [Configuration and environment](configuration.md)):

| Flag            | Argument       | Default                        | Meaning                                                                                                    |
| --------------- | -------------- | ------------------------------ | ---------------------------------------------------------------------------------------------------------- |
| `--groups-log`  | file path      | `groups.jsonl` in the data dir | The group log for `group`, `delegate` and `revoke`. A relative path is relative to the data dir.           |
| `--event-store` | directory path | `events` in the data dir       | The event store for `doc`, `claim`, `talk` and `writer-sets`. A relative path is relative to the data dir. |

`group`, `doc`, `claim`, `talk`, `writer-sets`, `hosted`, `login`, `petname` and `moderation` each take a `--json` flag that is global to that parent command: it may appear before or after the subcommand. With `--json`, an action prints one JSON object; `group list`, `doc` lists, `claim list`/`search`, `talk list`/`threads`, `writer-sets discover` and `petname list` print one JSON array. `delegate` and `revoke` are top-level commands with their own `--json` flag.

Exit behaviour, all commands in this chapter unless a command states otherwise: success exits `0`; a handler error prints `Error: <message>` to stderr and exits `1`; a clap parse error prints the error and usage to stderr and exits `2`. Accounts and groups are 64 hex characters throughout. The toy group used in the examples is the invented ID `0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef`; the toy accounts are `fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210` and `1111111111111111111111111111111111111111111111111111111111111111`.

## `group`

Each group action records one event in the group log and prints one line, or one JSON object with `--json`. A refused action exits non-zero, and its event stays in the log.

The role vocabulary used by `group add`, `group role` and `delegate` is one ordered enum, least to most: `pull` (replicates ciphertext without keys), `read` (reads content), `write` (edits content), `manage` (adds and removes members), `admin` (manages, and changes roles and the policy record).

### `group create`

Creates a group. A normal group makes its creator Admin. A friendship names its other side with `--with`, has no Admin unless `--admins-on-create`, and is active once the other side accepts.

```
id group create [--template <normal|friendship>] [--with <ACCOUNT>] [--max <N>] [--admins-on-create]
```

| Flag                 | Argument             | Default          | Meaning                                                                        |
| -------------------- | -------------------- | ---------------- | ------------------------------------------------------------------------------ |
| `--template`         | `normal\|friendship` | `normal`         | The kind of group to create.                                                   |
| `--with`             | account (64 hex)     | — (none)         | The other side of a friendship. Required for `--template friendship`.          |
| `--max`              | integer              | — (none; no cap) | The most members the group may have, counting the creator. Normal groups only. |
| `--admins-on-create` | switch               | off              | Make both friends Admin (friendships).                                         |
| `--json`             | switch               | off              | Parent flag: print one JSON object instead of a line.                          |

Example — a normal toy group capped at 8 members, and a toy friendship:

```
$ id group create --max 8
$ id group create --template friendship \
    --with fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210
```

Failures: a friendship without `--with` fails the command, exit `1`. A friendship with `--max` fails with `a friendship has two members, so it takes no --max`, exit `1`. An unknown `--template` value is a clap error, exit `2`.

### `group policy`

Shows a group's policy record.

```
id group policy <GROUP>
```

| Flag      | Argument          | Default             | Meaning                                               |
| --------- | ----------------- | ------------------- | ----------------------------------------------------- |
| `<GROUP>` | group ID (64 hex) | required positional | The group.                                            |
| `--json`  | switch            | off                 | Parent flag: print one JSON object instead of a line. |

This subcommand takes no flags of its own.

Example:

```
$ id group policy 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
```

Failures: an unknown group fails the command, exit `1`.

### `group list`

Lists the groups in the log, one line each, or one JSON array with `--json`.

The local [`/groups` page](https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-web/src/groups.rs) reports member-count tiers at 96, 128 and 1,000. These are advisory thresholds, not a device inventory or an admission cap. For example, a group at 128 current members enters the 128 tier; that alone does not block admitting another member. A group’s separately configured `--max` policy can still impose a limit.

The [local warning evaluator](https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-groups/src/groups/warnings.rs) tracks re-adds separately. It warns at four re-adds in a rolling 24-hour window and re-arms at two or fewer. This is not a re-add count in the `/groups` page or a shared cross-node limit.

```
id group list
```

| Flag     | Argument | Default | Meaning                                                          |
| -------- | -------- | ------- | ---------------------------------------------------------------- |
| `--json` | switch   | off     | Parent flag: print one JSON array instead of one line per group. |

This subcommand takes no arguments and no flags of its own.

Example:

```
$ id group list --json
```

Failures: none specific to this subcommand beyond the common exit behaviour.

### `group add`

Adds a member with a role. The author must be a manager of the group.

```
id group add <GROUP> <MEMBER> [--role <ROLE>]
```

| Flag       | Argument                           | Default             | Meaning                                               |
| ---------- | ---------------------------------- | ------------------- | ----------------------------------------------------- |
| `<GROUP>`  | group ID (64 hex)                  | required positional | The group.                                            |
| `<MEMBER>` | account (64 hex)                   | required positional | The account to add.                                   |
| `--role`   | `pull\|read\|write\|manage\|admin` | `read`              | The member's role.                                    |
| `--json`   | switch                             | off                 | Parent flag: print one JSON object instead of a line. |

Example:

```
$ id group add 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210 --role write
```

Failures: an author who is not a manager is refused, exit `1`, and the refused event stays in the log. An unknown `--role` value is a clap error, exit `2`. Granting `admin` requires an Admin author, exit `1` when refused.

### `group remove`

Removes a member. Removing yourself is leaving. The group's default mode is used when `--mode` is omitted.

```
id group remove <GROUP> <MEMBER> [--mode <MODE>] [--successor-kind <KIND>] [--successor <ACCOUNT>]
```

| Flag               | Argument                                                          | Default                               | Meaning                                                                                                                                                                                                                                                                                                                                                                                                      |
| ------------------ | ----------------------------------------------------------------- | ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `<GROUP>`          | group ID (64 hex)                                                 | required positional                   | The group.                                                                                                                                                                                                                                                                                                                                                                                                   |
| `<MEMBER>`         | account (64 hex)                                                  | required positional                   | The account to remove.                                                                                                                                                                                                                                                                                                                                                                                       |
| `--mode`           | `server-default\|revoke\|transfer\|keep-prior\|reassign-to-group` | the group's configured remove default | Grant-disposition mode. `server-default` is resolved to the group's configured default before the event is recorded. `revoke` ends the removed member's grants. `transfer` reissues the grants to a successor. `keep-prior` retains grants under their original grantor (a re-add starts clean: pre-removal grants do not revive and must be re-issued). `reassign-to-group` re-anchors grants at the group. |
| `--successor-kind` | `member\|admin\|designated\|actor`                                | `member`                              | The successor category for `--mode transfer`: a named member, a group administrator, a designated account, or the account performing the removal. The successor flags require `--mode transfer`.                                                                                                                                                                                                             |
| `--successor`      | account (64 hex)                                                  | — (none)                              | The account for a `member` or `designated` transfer successor. Requires `--mode transfer`.                                                                                                                                                                                                                                                                                                                   |
| `--json`           | switch                                                            | off                                   | Parent flag: print one JSON object instead of a line.                                                                                                                                                                                                                                                                                                                                                        |

Example — remove a toy member and transfer the member's grants to a named successor:

```
$ id group remove 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210 \
    --mode transfer --successor-kind member \
    --successor 1111111111111111111111111111111111111111111111111111111111111111
```

Failures: a mode or successor category the group's policy does not allow is refused, exit `1`, and the refused event stays in the log. Giving `--successor` or `--successor-kind` without `--mode transfer` fails the command, exit `1`. An unknown `--mode` value is a clap error, exit `2`.

### `group role`

Sets a member's role. The subcommand name is `role`. Only an Admin may use it.

```
id group role <GROUP> <MEMBER> <ROLE>
```

| Flag       | Argument                           | Default             | Meaning                                               |
| ---------- | ---------------------------------- | ------------------- | ----------------------------------------------------- |
| `<GROUP>`  | group ID (64 hex)                  | required positional | The group.                                            |
| `<MEMBER>` | account (64 hex)                   | required positional | The member whose role changes.                        |
| `<ROLE>`   | `pull\|read\|write\|manage\|admin` | required positional | Its new role.                                         |
| `--json`   | switch                             | off                 | Parent flag: print one JSON object instead of a line. |

Example:

```
$ id group role 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210 manage
```

Failures: a non-Admin author is refused, exit `1`, and the refused event stays in the log. An unknown role value is a clap error, exit `2`.

### `group join`

Parses an invitation ticket, then always fails. Group admission and network joining are not implemented: no group membership is ever recorded by this command. This is the source behaviour; the top-level help once listed `join` among the things `group` can do (disagreement CLI-9, resolved — it no longer does). The subcommand's own help states the truth in its first line: `Unavailable: group admission and network joining are not implemented yet`.

```
id group join <INVITE>
```

| Flag       | Argument              | Default             | Meaning                                                               |
| ---------- | --------------------- | ------------------- | --------------------------------------------------------------------- |
| `<INVITE>` | ticket or link string | required positional | The pasted ticket or link. It is parsed, and nothing further happens. |
| `--json`   | switch                | off                 | Parent flag. It does not change the outcome: the command still fails. |

Example — the outcome is the same for every well-formed ticket (`<ticket>` stands for one):

```
$ id group join <ticket>
Error: group join is unavailable: invitation parsing works, but admission and network acceptance are not implemented yet; no group membership was recorded
```

(exit `1`.)

Failures: this command has no success path. A malformed ticket fails earlier, with the invitation parse error, exit `1`. A well-formed ticket fails with the `group join is unavailable: ...` message above, exit `1`.

## `delegate`

Grants a delegate a scope in a group, with the group's delegation mode. It prints the grant's event ID; that ID is the `<GRANT>` argument of `revoke`.

```
id delegate <GROUP> <GRANTEE> [--scope <ROLE>] [--redelegate] [--expires-at <EXPIRES_AT>] [--mode <MODE>] [--json]
```

| Flag           | Argument                           | Default             | Meaning                                                                                                                                             |
| -------------- | ---------------------------------- | ------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `<GROUP>`      | group ID (64 hex)                  | required positional | The group.                                                                                                                                          |
| `<GRANTEE>`    | account (64 hex)                   | required positional | The account that is granted the scope.                                                                                                              |
| `--scope`      | `pull\|read\|write\|manage\|admin` | `read`              | The scope to grant.                                                                                                                                 |
| `--redelegate` | switch                             | off                 | Let the grantee pass the scope on to others. Only a redelegatable grant extends a chain.                                                            |
| `--expires-at` | integer (Unix seconds)             | — (none)            | Optional signed expiry bound: the grant carries no authority at or past this time (design §7.4, D1).                                                |
| `--mode`       | `keep_prior\|cascade\|transfer`    | — (none)            | The group's delegation mode, set first if it differs. The spellings use underscores. `cascade` is the delegation default in the group policy layer. |
| `--json`       | switch                             | off                 | Print JSON instead of a line.                                                                                                                       |

Example:

```
$ id delegate 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210 \
    --scope write --redelegate
```

Failures: a grant the author is not authorised to make is refused, exit `1`. Passing `--expires-at` at or before the current Unix timestamp fails with `--expires-at <N> is not after now (<NOW>): the grant would carry no authority; nothing was recorded`, exit `1`. An unknown `--scope` or `--mode` value is a clap error, exit `2`. Note the mode spellings: `--mode keep-prior` (with a hyphen) is the spelling of `group remove --mode`; `delegate --mode` takes `keep_prior` (with an underscore). The hyphen form here is a clap error, exit `2`.

## `revoke`

Revokes a delegation by its grant's event ID, as `delegate` printed it.

```
id revoke <GROUP> <GRANT> [--json]
```

| Flag      | Argument          | Default             | Meaning                                            |
| --------- | ----------------- | ------------------- | -------------------------------------------------- |
| `<GROUP>` | group ID (64 hex) | required positional | The group.                                         |
| `<GRANT>` | event ID          | required positional | The grant's event ID, as `id delegate` printed it. |
| `--json`  | switch            | off                 | Print JSON instead of a line.                      |

Example:

```
$ id revoke 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    toy-grant-event-id
```

(The grant value above is a toy placeholder; use the event ID a real `delegate` printed.)

Failures: an unknown grant ID fails the command, exit `1`.

## `doc`

Each document action signs one event into the event store (the global `--event-store`) and prints one line, or one JSON object with `--json`. The store stands in for sync: nodes that share it see each other's events. A document is a `document.put` event over the content's hash. Lists print one line per row, or one JSON array with `--json`.

### `doc publish`

Publishes a file as a document, and sets a tag for each `--tag`.

```
id doc publish <FILE> --media-type <TYPE> [--tag <NAME[=VALUE]>]...
```

| Flag           | Argument                                | Default             | Meaning                                                             |
| -------------- | --------------------------------------- | ------------------- | ------------------------------------------------------------------- |
| `<FILE>`       | file path                               | required positional | The file to publish.                                                |
| `--media-type` | media type string, e.g. `text/markdown` | required            | The media type of the file. Omitting it is a clap error, exit `2`.  |
| `--tag`        | `NAME` or `NAME=VALUE`                  | — (none)            | A tag to set on the document; repeatable. The flag name is `--tag`. |
| `--json`       | switch                                  | off                 | Parent flag: print one JSON object instead of a line.               |

Behaviour: prints `publish document=<ID>`, the document's event ID. The file's bytes are hashed, and the event names their hash and size. The bytes are not stored in the event: publish stores them in the blob store under their hash, so `doc content` can fetch them back.

Example:

```
$ id doc publish ./toy-notes.md --media-type text/markdown --tag topic=toy-plans
publish document=toy-document-event-id
```

(The document ID above is a toy placeholder for the event ID a real publish prints.)

Failures: a missing file fails the command, exit `1`. Omitting `--media-type` is a clap error, exit `2`.

### `doc events`

Lists the tags and removal on a document, in causal order.

```
id doc events <DOCUMENT>
```

| Flag         | Argument | Default             | Meaning                                              |
| ------------ | -------- | ------------------- | ---------------------------------------------------- |
| `<DOCUMENT>` | event ID | required positional | The document's event ID, as `publish` printed it.    |
| `--json`     | switch   | off                 | Parent flag: print one JSON object instead of lines. |

Example:

```
$ id doc events toy-document-event-id
```

Failures: an unknown document ID fails the command, exit `1`.

### `doc frontier`

Lists the head of each author's chain: the latest event each author has recorded. It takes no arguments.

```
id doc frontier
```

| Flag     | Argument | Default | Meaning                                              |
| -------- | -------- | ------- | ---------------------------------------------------- |
| `--json` | switch   | off     | Parent flag: print one JSON object instead of lines. |

Example:

```
$ id doc frontier --json
```

Failures: none specific to this subcommand beyond the common exit behaviour.

### `doc history`

Lists a document's events in causal order, its `document.put` first.

```
id doc history <DOCUMENT>
```

| Flag         | Argument | Default             | Meaning                                              |
| ------------ | -------- | ------------------- | ---------------------------------------------------- |
| `<DOCUMENT>` | event ID | required positional | The document's event ID, as `publish` printed it.    |
| `--json`     | switch   | off                 | Parent flag: print one JSON object instead of lines. |

Example:

```
$ id doc history toy-document-event-id
```

Failures: an unknown document ID fails the command, exit `1`.

### `doc content`

Prints a document's blob bytes, by document event ID. It resolves the `document.put` event to the content hash it names and exports the bytes the publish step stored.

```
id doc content <DOCUMENT> [OUTPUT]
```

| Flag         | Argument          | Default             | Meaning                                                                                             |
| ------------ | ----------------- | ------------------- | --------------------------------------------------------------------------------------------------- |
| `<DOCUMENT>` | event ID          | required positional | The document's event ID, as `publish` printed it.                                                   |
| `[OUTPUT]`   | file path, or `-` | `-` (stdout)        | Output path, or `-` for stdout.                                                                     |
| `--json`     | switch            | off                 | Parent flag: accepted by clap, but ignored by `doc content` (raw blob bytes are written unchanged). |

Example — write a toy document back out to a file, and to stdout:

```
$ id doc content toy-document-event-id ./toy-notes-copy.md
$ id doc content toy-document-event-id
```

Failures: an unknown document ID fails the command, exit `1`. An unwritable output path fails the command, exit `1`.

## `claim`

A claim is a signed `tag.set` event that sets a tag on a subject, where a subject is any event ID, such as a document's. `clear` removes the live claims it names. Claims live in the event store (the global `--event-store`).

Scope: a claim is `shared` (published to peers, the default) or `local` (kept on this node only, never published or synced).

### `claim set`

Sets a tag on a subject.

```
id claim set <SUBJECT> <NAME> [VALUE] [--scope <shared|local>]
```

| Flag        | Argument        | Default             | Meaning                                                                                                                                                                                                                 |
| ----------- | --------------- | ------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `<SUBJECT>` | event ID        | required positional | The subject's event ID.                                                                                                                                                                                                 |
| `<NAME>`    | tag name        | required positional | The tag name. A `local:` prefix is shorthand for `--scope local` when `--scope` is absent.                                                                                                                              |
| `[VALUE]`   | string          | — (none)            | The tag value. Without one, the tag is bare.                                                                                                                                                                            |
| `--scope`   | `shared\|local` | `shared`            | Whether the claim is shared with peers or stays on this node. An explicit `--scope` wins over a `local:` name prefix: with `--scope shared`, a name written `local:NAME` is a shared claim whose name keeps the prefix. |
| `--json`    | switch          | off                 | Parent flag: print one JSON object instead of a line.                                                                                                                                                                   |

Example — a shared toy claim, and the same claim kept local by the prefix shorthand:

```
$ id claim set toy-document-event-id topic toy-plans
$ id claim set toy-document-event-id local:topic toy-plans
```

Failures: none specific to this subcommand beyond the common exit behaviour.

### `claim clear`

Clears the live claims with this name on a subject, whoever set them.

```
id claim clear <SUBJECT> <NAME>
```

| Flag        | Argument | Default             | Meaning                                               |
| ----------- | -------- | ------------------- | ----------------------------------------------------- |
| `<SUBJECT>` | event ID | required positional | The subject's event ID.                               |
| `<NAME>`    | tag name | required positional | The tag name.                                         |
| `--json`    | switch   | off                 | Parent flag: print one JSON object instead of a line. |

Behaviour: clearing stops future replication. It cannot unsend copies peers already hold.

Example:

```
$ id claim clear toy-document-event-id topic
```

Failures: none specific to this subcommand beyond the common exit behaviour.

### `claim search`

Lists the live claims with this name, and value if given, on any subject.

```
id claim search <NAME> [VALUE]
```

| Flag      | Argument | Default             | Meaning                                                                         |
| --------- | -------- | ------------------- | ------------------------------------------------------------------------------- |
| `<NAME>`  | tag name | required positional | The tag name.                                                                   |
| `[VALUE]` | string   | — (none)            | The tag value to match as a whole. Without one, any value and a bare tag match. |
| `--json`  | switch   | off                 | Parent flag: print one JSON array instead of lines.                             |

Example:

```
$ id claim search topic toy-plans --json
```

Failures: none specific to this subcommand beyond the common exit behaviour.

### `claim scope`

Changes the scope of this node's claims with this name on a subject.

```
id claim scope <SUBJECT> <NAME> <shared|local> [--yes]
```

| Flag        | Argument        | Default             | Meaning                                                                                                                     |
| ----------- | --------------- | ------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| `<SUBJECT>` | event ID        | required positional | The subject's event ID.                                                                                                     |
| `<NAME>`    | tag name        | required positional | The tag name.                                                                                                               |
| `<SCOPE>`   | `shared\|local` | required positional | The target scope. It is explicit, so it wins over any `local:` prefix shorthand used when a claim was set.                  |
| `--yes`     | switch          | off                 | Confirm publishing local claims as shared. Required when the move would publish a local claim: publishing cannot be undone. |
| `--json`    | switch          | off                 | Parent flag: print one JSON object instead of a line.                                                                       |

Behaviour: moving to `local` stops future replication but cannot unsend copies peers already hold. Moving to `shared` publishes this node's local claims and cannot be undone.

Example:

```
$ id claim scope toy-document-event-id topic shared --yes
```

Failures: moving to `shared` when a local claim would be published, without `--yes`, is refused, exit `1`. An unknown scope value is a clap error, exit `2`.

### `claim review`

Reviews every live claim visible to this node, with its scope. It takes no arguments.

```
id claim review
```

| Flag     | Argument | Default | Meaning                                              |
| -------- | -------- | ------- | ---------------------------------------------------- |
| `--json` | switch   | off     | Parent flag: print one JSON object instead of lines. |

Example:

```
$ id claim review
```

Failures: none specific to this subcommand beyond the common exit behaviour.

### `claim list`

Lists the live claims on a subject.

```
id claim list <SUBJECT>
```

| Flag        | Argument | Default             | Meaning                                             |
| ----------- | -------- | ------------------- | --------------------------------------------------- |
| `<SUBJECT>` | event ID | required positional | The subject's event ID.                             |
| `--json`    | switch   | off                 | Parent flag: print one JSON array instead of lines. |

Example:

```
$ id claim list toy-document-event-id
```

Failures: none specific to this subcommand beyond the common exit behaviour.

## `talk`

A talk page is the signed discussion attached to one object, where an object is any event ID this node holds, such as a document's or a note's. Each post is a signed `talk.post.v1` event in the event store (the global `--event-store`), attributed to this node's key. The record is the #5834 design's: a post is never edited, and a correction is a new post that supersedes the old one.

Visibility is the only gate. This node may post on, and list, the talk page of an object it can see: an event its store has applied, and, when that event belongs to a group, one whose group this node's key is a member of. An object it cannot see and an object it does not hold are refused with the same message, `the object is not visible to this node`, so the refusal never confirms that an object exists.

For `<OBJECT>`, use the object's event ID (64 hex characters) from the same event store. For `--reply-to` and `--supersedes`, use the `post` field from `talk post` or `talk list`, including the `content/raw-blake3-256.` prefix. The `event` field identifies the signed event that carries the post and is not the post ID.

### `talk post`

Posts on an object's talk page, signed by this node.

```
id talk post <OBJECT> <BODY> [--reply-to <POST>] [--supersedes <POST>]
```

| Flag           | Argument | Default             | Meaning                                                           |
| -------------- | -------- | ------------------- | ----------------------------------------------------------------- |
| `<OBJECT>`     | event ID | required positional | The object's event ID.                                            |
| `<BODY>`       | text     | required positional | The post text, at most 64 KiB.                                    |
| `--reply-to`   | post ID  | — (none)            | The post this one replies to. It must be on the same talk page.   |
| `--supersedes` | post ID  | — (none)            | This node's earlier post on the same page that this one corrects. |
| `--json`       | switch   | off                 | Parent flag: print one JSON object instead of a line.             |

Behaviour: prints `post object= post= author= authored_at= [reply_to=] [supersedes=] event= body=`. A superseded post is not changed: `talk list` keeps listing it and marks it `superseded_by=` the correction.

For example, set `OBJECT_ID` to the event ID of an object you can see.
Post once, then copy the returned `post` value into `POST_ID` before
sending the correction:

```sh
id talk post "$OBJECT_ID" "teh wording" --json
id talk post "$OBJECT_ID" "the wording" --supersedes "$POST_ID"
```

Failures: an object this node cannot see, a `--reply-to` or `--supersedes` post that is not on the page, a `--supersedes` post by another author, and an empty or oversized body are refused, exit `1`.

### `talk list`

Lists every post on an object's talk page, oldest first by the author's clock.

```
id talk list <OBJECT>
```

| Flag       | Argument | Default             | Meaning                                             |
| ---------- | -------- | ------------------- | --------------------------------------------------- |
| `<OBJECT>` | event ID | required positional | The object's event ID.                              |
| `--json`   | switch   | off                 | Parent flag: print one JSON array instead of lines. |

Behaviour: one line per post, with the fields `talk post` prints and no command word. A post that a later post by the same author supersedes carries `superseded_by=<POST>`; a display may collapse it, and it stays listed. A post synced from a peer is listed only if its signature verifies, its author is the event's signer and, for a group's object, its author is a member of that group.

Example:

```
id talk list "$OBJECT_ID" --json
```

Failures: an object this node cannot see is refused, exit `1`.

### Thread steps

A thread in a conversation group can end in a resolution, and a change to an object can be proposed out of it (#7849). Each step is a signed event in the group, written only by a member of it: `propose` (`chat.proposal.v1`), `resolve` (`chat.resolution.v1`), `reject` (`chat.proposal-rejection.v1`) and `withdraw` (`chat.proposal-withdrawal.v1`). `accept` is not an event of its own: it is the note revision that cites the proposal. Whether a step counts is decided on read: a member may resolve a thread, an object's writer may reject a proposal on it, and only the proposer may withdraw one. A key writes a note when it created it or this store holds a revision of it by that key.

Each step is one terminal line, and the command writes its arguments as that line, checks it with the same field rules the fold applies, and prints it back as `line=`. An object is `<object-id>/<author-key>`, a blob is `<hash>/<author-key>`, optionally followed by `@<hint>`, and every other ID is 64 hex characters.

#### `talk propose`

```
id talk propose <GROUP> <OBJECT> --base <REVISION> --content <BLOB> --thread <THREAD> [--supersedes <PROPOSAL>]
```

| Flag           | Argument | Default             | Meaning                                                        |
| -------------- | -------- | ------------------- | -------------------------------------------------------------- |
| `<GROUP>`      | event ID | required positional | The conversation group's ID.                                   |
| `<OBJECT>`     | object   | required positional | The object to change.                                          |
| `--base`       | event ID | required            | The exact revision the proposal is against.                    |
| `--content`    | blob     | required            | The full proposed content.                                     |
| `--thread`     | event ID | required            | The root of the thread the proposal came out of.               |
| `--supersedes` | event ID | — (none)            | This node's earlier proposal against the same object and base. |
| `--json`       | switch   | off                 | Parent flag: print one JSON object instead of a line.          |

Behaviour: prints `propose group= kind= event= line=`. The proposal's ID is `event=`.

#### `talk resolve`

```
id talk resolve <GROUP> <THREAD> (--edit <EDIT> --object <OBJECT> | --decision <BLOB> | --no-action)
```

| Flag          | Argument | Default             | Meaning                                               |
| ------------- | -------- | ------------------- | ----------------------------------------------------- |
| `<GROUP>`     | event ID | required positional | The conversation group's ID.                          |
| `<THREAD>`    | event ID | required positional | The thread's root event ID.                           |
| `--edit`      | event ID | — (none)            | The revision the thread produced. Needs `--object`.   |
| `--object`    | object   | — (none)            | The object the edit is on.                            |
| `--decision`  | blob     | — (none)            | The decision text.                                    |
| `--no-action` | switch   | off                 | The thread was considered and nothing changes.        |
| `--json`      | switch   | off                 | Parent flag: print one JSON object instead of a line. |

Behaviour: prints `resolve group= kind= event= line=`. Concurrent resolutions of one thread are all kept; `talk threads` shows them side by side and chooses none.

#### `talk reject` and `talk withdraw`

```
id talk reject <GROUP> <PROPOSAL> --because <BLOB>
id talk withdraw <GROUP> <PROPOSAL>
```

Behaviour: each prints `<step> group= kind= event= line=`. A rejection counts when its signer writes the proposal's object, and a withdrawal when its signer made the proposal.

#### `talk accept`

```
id talk accept <GROUP> <PROPOSAL> <FILE> --media-type <TYPE> [--parent <REVISION>]...
```

| Flag           | Argument   | Default             | Meaning                                               |
| -------------- | ---------- | ------------------- | ----------------------------------------------------- |
| `<GROUP>`      | event ID   | required positional | The conversation group's ID.                          |
| `<PROPOSAL>`   | event ID   | required positional | The proposal to accept, on a note.                    |
| `<FILE>`       | path       | required positional | The revision's content, normally the proposal's.      |
| `--media-type` | media type | required            | The media type of the file.                           |
| `--parent`     | event ID   | the proposal's base | A revision the edit builds on. Repeat for a merge.    |
| `--json`       | switch     | off                 | Parent flag: print one JSON object instead of a line. |

Behaviour: adds a revision to the proposal's note that cites the proposal, and prints `accept group= proposal= note= revision= matches_proposal= line=`, where `matches_proposal` says whether the file's bytes are the proposal's content. The proposal is accepted when this node writes the note.

#### `talk threads`

```
id talk threads <GROUP>
```

Behaviour: prints the group's threads as this node may see them: one line per resolved thread, or a heading and one indented line per head for concurrent resolutions, then one line per proposal with its state (`open`, `accepted by edit`, `rejected by`, `withdrawn by`, `superseded by`). An open proposal on a note whose base is no longer one of the note's heads ends `(stale: its base is no longer a head of the object)`; it can still be accepted. With `--json` it prints one JSON array of those lines.

Failures: a node that is not a member of the group is refused by every thread step, exit `1`.

## `writer-sets`

Writer sets stored in the event store (the global `--event-store`). A writer set is a signed `idset.writer` event whose body the store retains at ingest. `show` prints the stored object, `expand` runs the view projection over the store's resolved group state at the set's own publishing frontier, and `discover` lists every stored set for a scope with the writers each expands to. `--resolution` names the resolution snapshot the projection is pinned under; without one, the zero hash names the store's current resolved state.

### `writer-sets show`

Shows one stored writer set: its ID, version, owner, scope, and the counts of its admission entries and exclusions.

```
id writer-sets show <EVENT>
```

| Flag      | Argument | Default             | Meaning                                              |
| --------- | -------- | ------------------- | ---------------------------------------------------- |
| `<EVENT>` | event ID | required positional | The publishing event's ID.                           |
| `--json`  | switch   | off                 | Parent flag: print one JSON object instead of lines. |

Example:

```
$ id writer-sets show toy-writer-set-event-id
```

Failures: an unknown event ID fails the command, exit `1`.

### `writer-sets expand`

Expands one stored writer set at its publishing frontier: whether the expansion is public, and the explicit authors it admits after exclusions.

```
id writer-sets expand <EVENT> [--resolution <HEX>] [--retro]
```

| Flag           | Argument   | Default                 | Meaning                                                                                                                           |
| -------------- | ---------- | ----------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `<EVENT>`      | event ID   | required positional     | The publishing event's ID.                                                                                                        |
| `--resolution` | hex string | — (none; the zero hash) | The resolution snapshot to pin the projection under, as hex. Without one, the zero hash names the store's current resolved state. |
| `--retro`      | switch     | off                     | Expand retroactively: only entries marked include-history contribute. Exclusions always apply.                                    |
| `--json`       | switch     | off                     | Parent flag: print one JSON object instead of lines.                                                                              |

Example:

```
$ id writer-sets expand toy-writer-set-event-id --retro
```

Failures: an unknown event ID fails the command, exit `1`.

### `writer-sets discover`

Discovers stored writer sets by scope: one row per set, with the writers it expands to.

```
id writer-sets discover [--scope <SCOPE>] [--resolution <HEX>]
```

| Flag           | Argument   | Default                 | Meaning                                                                                                                           |
| -------------- | ---------- | ----------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `--scope`      | string     | — (none; all sets)      | The scope (subject) to match, exactly. Without `--scope`, every stored set matches.                                               |
| `--resolution` | hex string | — (none; the zero hash) | The resolution snapshot to pin each expansion under, as hex. Without one, the zero hash names the store's current resolved state. |
| `--json`       | switch     | off                     | Parent flag: print one JSON array instead of lines.                                                                               |

Example:

```
$ id writer-sets discover --scope toy-metrics
```

Failures: none specific to this subcommand beyond the common exit behaviour.

## `hosted`

Moves events between the local event store (the global `--event-store`) and your store on a hosted ID instance, over the signed-object bridge. Every request carries a fresh proof signed by the ID key your binding names, so the key file must be the one you bound. Each action takes the same target flags:

| Flag         | Argument | Default                            | Meaning                                                                                                |
| ------------ | -------- | ---------------------------------- | ------------------------------------------------------------------------------------------------------ |
| `--url`      | URL      | `ID_HOSTED_URL`, else required     | The instance's front-door origin. `http://` is accepted only for `localhost`, `127.0.0.1`, or `[::1]`. |
| `--binding`  | hex      | `ID_HOSTED_BINDING`, else required | Your binding id: 32 lowercase hex characters.                                                          |
| `--key-file` | path     | this node's key file               | The key file holding the ID key the binding names. A missing file fails; no key is generated.          |
| `--json`     | switch   | off                                | Parent flag: print one JSON object instead of lines.                                                   |

### `hosted heads`

Prints the hosted store's chain heads, one `head author=<HEX> next_seq=<N> head=<ID|->` line per author.

```
id hosted heads --url https://id.example --binding <HEX>
```

### `hosted push`

Sends every local event the hosted store has not applied, each author's chain from the hosted next sequence on, in batches within the bridge's bounds. Running it again is safe: a re-sent event counts as a duplicate.

```
id hosted push --url https://id.example --binding <HEX>
```

### `hosted pull`

Reads everything the hosted store holds that the local store lacks and ingests it into the local event store. By default it resumes from this node's consumer group on the hosted log (#29679): one poll reads the entries after the group's last commit, and the group commits each batch only after the local store holds it, so a pull reads only what is new. The first pull, or one the log cannot serve, reads past the local heads author by author instead; the first such pull also creates the group, so the next pull uses the log.

```
id hosted pull --url https://id.example --binding <HEX> [--log-group <NAME> | --per-author]
```

| Flag           | Argument | Default                               | Meaning                                                                                         |
| -------------- | -------- | ------------------------------------- | ----------------------------------------------------------------------------------------------- |
| `--log-group`  | name     | `peer:` and the ID key's first 16 hex | The consumer group to resume from: lowercase letters, digits and `:._-`, 64 characters at most. |
| `--per-author` | switch   | off                                   | Skip the log and read past the local heads author by author.                                    |

`push` and `pull` print one line, `<push|pull> events=<N> calls=<N> accepted=<N> duplicate=<N> waiting=<N> forks=<N> refused=<N>`, then one `refused <reason>: <message>` line per refused event. `pull` then prints `pull-path log committed=<N>`, or `pull-path per-author reason=<WHY>`, where the reason is `new_group`, `log_not_ready`, `group_busy`, `no_log_routes` or `requested`. With `--json`, `pull` adds `path`, `log_committed` and `fallback` to its object.

### `hosted sync`

Synchronizes local-first graph events and the offline outbox with the central hosted store, advancing verbatim custody states.

```
id hosted sync --url https://id.example --binding <HEX> [--direction <push|pull|both>]
```

| Flag          | Argument           | Default | Meaning                                                                |
| ------------- | ------------------ | ------- | ---------------------------------------------------------------------- |
| `--direction` | `push\|pull\|both` | `both`  | Sync direction. An invalid value fails with `invalid --direction ...`. |

Prints `sync pushed=<N> pulled=<N> accepted=<N> duplicate=<N> refused=<N> pending=<N>`, or pretty-printed JSON with `--json`. If any events are refused, exits `1` with `sync: <N> event(s) were refused` after printing the summary.

### `hosted custody`

Inspects local-first and hosted verbatim custody states (`saved`, `pending`, `accepted`, `retained-until`, `refused`) from the local coordinator state without loading `--key-file` or contacting the network.

```
id hosted custody --url https://id.example --binding <HEX>
```

Prints `custody binding=<HEX> saved=<N> pending=<N> accepted=<N> retained-until=<N> refused=<N>` followed by one `item id=<ID> state=<STATE> peer=<PEER|->` line per tracked record, or pretty-printed JSON with `--json`.

### `hosted export`

Exports everything the hosted store holds (#29830): every signed object and every blob the objects cite, read a page at a time so a store of any size can leave. It writes `objects.json` (the objects in the `ExportObject` wire shape, sorted by hash) and one file per cited blob under `blobs/`, named by its SHA-256, into `--out`. If the store changes between pages, the export starts again, up to three times. Every object and blob is checked against its hash.

```
id hosted export --url https://id.example --binding <HEX> --out <DIR>
```

Prints `export objects=<N> blobs=<N> watermark=<N> pages=<N> out=<DIR>`, or one JSON object with `--json`. Fails, exit `1`, if `--out` already holds an `objects.json`, or if the store keeps changing.

Failures: a wrong key or binding fails with the instance's error; an invalid `--direction` fails with `invalid --direction `<value>`; expected push|pull|both`, exit `1`; any refused event in `push`, `pull`, or `sync` fails the command, exit `1`, after the summary prints, so a script never mistakes a partial transfer for a complete one.

## `id`

Prints the local node's public ID. The command name collides with the binary name by design: the invocation is `id id`. The node ID is derived from the keypair and is what remote nodes connect to.

```
id id [--client]
```

| Flag       | Argument | Default | Meaning                                                                                                                                                                                                                                       |
| ---------- | -------- | ------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--client` | switch   | off     | Print the client identity instead of the server identity. The client identity is the one this machine uses when connecting to other nodes; a server owner adds it with `id serve --allow-node <ID>` so this machine may write to that server. |

Example:

```
$ id id
$ id id --client
```

Each prints one node ID (64 hex characters) on stdout.

Failures: none specific to this command beyond the common exit behaviour.

## `key`

Exports or imports a local identity key. Passphrases are always hidden prompts, never flags: no key subcommand accepts a passphrase on the command line. A passphrase must be at least `8` bytes; the exact refusal is `passphrase must be at least 8 bytes`. A mismatched confirmation is refused with `passphrases do not match`. A key file that is not 32 bytes is refused with `<path> is not a 32-byte key file`.

### `key export`

Exports the server identity (or, with `--client`, the client identity) to an encrypted file. The passphrase is entered at a hidden prompt.

```
id key export <OUTPUT> [--client]
```

| Flag       | Argument  | Default             | Meaning                                                    |
| ---------- | --------- | ------------------- | ---------------------------------------------------------- |
| `<OUTPUT>` | file path | required positional | Destination for the encrypted key envelope.                |
| `--client` | switch    | off                 | Export the client identity instead of the server identity. |

Example:

```
$ id key export ./toy-server-key-envelope
Passphrase: (hidden prompt)
```

Failures: a passphrase under 8 bytes, or a confirmation that does not match, fails the command, exit `1`, and no envelope is written by that attempt.

### `key import`

Imports an encrypted key envelope as the server or client identity. The passphrase is entered at a hidden prompt.

```
id key import <INPUT> [--client] [--replace]
```

| Flag        | Argument  | Default             | Meaning                                                       |
| ----------- | --------- | ------------------- | ------------------------------------------------------------- |
| `<INPUT>`   | file path | required positional | The encrypted key envelope to import.                         |
| `--client`  | switch    | off                 | Import as the client identity instead of the server identity. |
| `--replace` | switch    | off                 | Replace an existing identity key file atomically.             |

Example:

```
$ id key import ./toy-server-key-envelope --replace
Passphrase: (hidden prompt)
```

Failures: a wrong passphrase fails the command, exit `1`. An existing identity key file without `--replace` fails the command, exit `1`.

### `key export-seed`

Prints the server identity (or, with `--client`, the client identity) as a 24-word seed phrase. The phrase is the key: anyone holding it holds the identity. It is printed once, never written to a file by this command, and never taken on the command line.

```
id key export-seed [--client]
```

| Flag       | Argument | Default | Meaning                                                    |
| ---------- | -------- | ------- | ---------------------------------------------------------- |
| `--client` | switch   | off     | Export the client identity instead of the server identity. |

Example:

```
$ id key export-seed --client
```

The output is the 24-word phrase on stdout, once. This chapter does not print an example phrase: a seed phrase is a secret value, and only its shape (24 words, printed once, no file written) is documented here.

Failures: none specific to this subcommand beyond the common exit behaviour.

### `key import-seed`

Restores the server or client identity from a 24-word seed phrase entered at a hidden prompt, never on the command line.

```
id key import-seed [--client] [--replace]
```

| Flag        | Argument | Default | Meaning                                                       |
| ----------- | -------- | ------- | ------------------------------------------------------------- |
| `--client`  | switch   | off     | Import as the client identity instead of the server identity. |
| `--replace` | switch   | off     | Replace an existing identity key file atomically.             |

Example:

```
$ id key import-seed --replace
Seed phrase: (hidden prompt)
```

Failures: a phrase that does not decode to a key fails the command, exit `1`. An existing identity key file without `--replace` fails the command, exit `1`.

## `keyset`

Shows or changes this identity's keyset: its admin key and the device keys allowed to act for it. Each subcommand acts on the server identity, or the client identity with `--client`, and signs with that identity's key, which must be an active admin key of the keyset to change it.

First use: the first keyset use migrates a single-key account by writing a genesis record signed by the existing key. The identity ID does not change.

Every keyset subcommand takes `--client` except `keyset enrol-accept`, which runs on the joining device and has no `--client` flag at all, and `keyset recovery status`, which has none either.

### `keyset show`

Prints the identity ID, admin keys and device keys.

```
id keyset show [--client]
```

| Flag       | Argument | Default | Meaning                                                    |
| ---------- | -------- | ------- | ---------------------------------------------------------- |
| `--client` | switch   | off     | Show the client identity's keyset instead of the server's. |

Example:

```
$ id keyset show
```

Failures: none specific to this subcommand beyond the common exit behaviour, apart from the first-use migration described above, which is not a failure.

### `keyset explain`

Explains the keyset in plain terms (#18852): who can act for this identity now, how that changed over time, and — with `--key` — what one key may do. Read-only: every answer is derived from the folded chain, and every line cites the record (hash and lamport position) it derives from. The `--key` answer is at role level only (admin / device / guardian); the fine-grained scopes live in other crates and are not keyed back to keyset keys, and the output says so rather than inventing a mapping.

```
id keyset explain [--key <HEX>] [--client]
```

| Flag       | Argument | Default | Meaning                                                           |
| ---------- | -------- | ------- | ----------------------------------------------------------------- |
| `--key`    | string   | none    | Also answer what this key (hex public key) may do, at role level. |
| `--client` | switch   | off     | Explain the client identity's keyset instead of the server's.     |

Example:

```
$ id keyset explain --key ab12…
```

Failures: none specific to this subcommand beyond the common exit behaviour, apart from the first-use migration described above, which is not a failure.

### `keyset enrol`

Enrols another device key. The device's 32-byte key file is read to countersign the enrolment, proving the device holds the key. Prefer the `enrol-offer` / `enrol-accept` / `enrol-complete` pairing flow below when the secret must not travel: same record, but the new device only reveals a countersignature over a scanned offer.

```
id keyset enrol <DEVICE_KEY_FILE> --label <NAME> [--client]
```

| Flag                | Argument  | Default             | Meaning                                                                                  |
| ------------------- | --------- | ------------------- | ---------------------------------------------------------------------------------------- |
| `<DEVICE_KEY_FILE>` | file path | required positional | The new device's key file (the `.iroh-key` it was created with).                         |
| `--label`           | string    | required            | A name for the device, shown by `id keyset show`. Omitting it is a clap error, exit `2`. |
| `--client`          | switch    | off                 | Change the client identity's keyset instead of the server's.                             |

Example:

```
$ id keyset enrol ./toy-device.iroh-key --label toy-laptop
```

Failures: a device key file that is not 32 bytes is refused with `<path> is not a 32-byte key file`, exit `1`. A signing key that is not an active admin key of the keyset is refused, exit `1`.

### `keyset enrol-offer`

Mints an enrolment offer for a new device to scan (#2380 packet 2). Prints the `id:keyset-enrol?…` payload: show it as a QR code or paste it to the new device. It names the exact head the enrolment will extend, so a captured offer cannot enrol twice across a moved head. The device answers with `id keyset enrol-accept`; file its answer with `id keyset enrol-complete`.

```
id keyset enrol-offer --label <NAME> [--client]
```

| Flag       | Argument | Default  | Meaning                                                                                  |
| ---------- | -------- | -------- | ---------------------------------------------------------------------------------------- |
| `--label`  | string   | required | A name for the device, shown by `id keyset show`. Omitting it is a clap error, exit `2`. |
| `--client` | switch   | off      | Change the client identity's keyset instead of the server's.                             |

Example:

```
$ id keyset enrol-offer --label toy-laptop
```

Failures: a signing key that is not an active admin key of the keyset is refused, exit `1`.

### `keyset enrol-accept`

Answers an enrolment offer on the joining device. Countersigns the scanned offer with this device's key and prints the accept for the admin to file with `id keyset enrol-complete`. The secret never leaves this device: only the public key and its proof-of-possession signature travel. This subcommand takes no `--client`: it runs on the joining device, whose own key countersigns.

```
id keyset enrol-accept <OFFER> <DEVICE_KEY_FILE>
```

| Flag                | Argument  | Default             | Meaning                                                                              |
| ------------------- | --------- | ------------------- | ------------------------------------------------------------------------------------ |
| `<OFFER>`           | string    | required positional | The offer string, as printed by `id keyset enrol-offer` or scanned from its QR code. |
| `<DEVICE_KEY_FILE>` | file path | required positional | This device's key file (the `.iroh-key` it was created with).                        |

Example:

```
$ id keyset enrol-accept 'id:keyset-enrol?…' ./toy-device.iroh-key
```

Failures: a device key file that is not 32 bytes is refused with `<path> is not a 32-byte key file`, exit `1`.

### `keyset enrol-complete`

Files a scanned enrolment accept, printed by `id keyset enrol-accept` on the new device, as a `DeviceEnrolled` record.

```
id keyset enrol-complete <ACCEPT> [--client]
```

| Flag       | Argument | Default             | Meaning                                                      |
| ---------- | -------- | ------------------- | ------------------------------------------------------------ |
| `<ACCEPT>` | string   | required positional | The accept string, as printed or scanned.                    |
| `--client` | switch   | off                 | Change the client identity's keyset instead of the server's. |

Example:

```
$ id keyset enrol-complete 'id:keyset-enrol-accept?…'
```

Failures: stale accepts (the head moved on), accepts for another admin, and bad countersignatures are refused and change nothing, exit `1`. A signing key that is not an active admin key of the keyset is refused, exit `1`.

### `keyset device-qr`

Prints this identity's device payload for an admin to scan before `id keyset revoke`: the revocation half of pairing, so no hex is typed. The payload names only the public key.

```
id keyset device-qr [--client]
```

| Flag       | Argument | Default | Meaning                                                     |
| ---------- | -------- | ------- | ----------------------------------------------------------- |
| `--client` | switch   | off     | Show the client identity's payload instead of the server's. |

Example:

```
$ id keyset device-qr
```

Failures: none specific to this subcommand beyond the common exit behaviour.

### `keyset revoke`

Revokes a device key, given as its hex public key or its scanned `id:keyset-device?…` payload (as printed by `id keyset device-qr`). Records it signed before the revocation stay valid history.

```
id keyset revoke <DEVICE_KEY> [--reason <TEXT>] [--client]
```

| Flag           | Argument                          | Default             | Meaning                                                                                                  |
| -------------- | --------------------------------- | ------------------- | -------------------------------------------------------------------------------------------------------- |
| `<DEVICE_KEY>` | hex public key or scanned payload | required positional | The device's hex public key, as `id keyset show` prints it, or its scanned `id:keyset-device?…` payload. |
| `--reason`     | text                              | `revoked`           | Why it was revoked, kept in the record.                                                                  |
| `--client`     | switch                            | off                 | Change the client identity's keyset instead of the server's.                                             |

Example:

```
$ id keyset revoke fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210 \
    --reason "toy device retired"
```

Failures: an unknown device key fails the command, exit `1`. A signing key that is not an active admin key of the keyset is refused, exit `1`.

### `keyset rotate`

Hands admin power to another key. The new key's 32-byte key file is read to countersign the rotation; afterwards this key can no longer change the keyset.

```
id keyset rotate <NEW_ADMIN_KEY_FILE> [--client]
```

| Flag                   | Argument  | Default             | Meaning                                                      |
| ---------------------- | --------- | ------------------- | ------------------------------------------------------------ |
| `<NEW_ADMIN_KEY_FILE>` | file path | required positional | The new admin key's key file.                                |
| `--client`             | switch    | off                 | Change the client identity's keyset instead of the server's. |

Example:

```
$ id keyset rotate ./toy-new-admin.iroh-key
```

Failures: a new admin key file that is not 32 bytes is refused with `<path> is not a 32-byte key file`, exit `1`. A signing key that is not an active admin key of the keyset is refused, exit `1`.

### `keyset guardians`

Names the guardians who can approve a recovery of this identity, and how many must approve.

```
id keyset guardians <GUARDIANS>... --threshold <N> [--client]
```

| Flag             | Argument                       | Default                           | Meaning                                                                                   |
| ---------------- | ------------------------------ | --------------------------------- | ----------------------------------------------------------------------------------------- |
| `<GUARDIANS>...` | identity IDs (hex public keys) | required positional, at least one | Each guardian's identity ID.                                                              |
| `--threshold`    | integer                        | required                          | How many of the guardians must approve a recovery. Omitting it is a clap error, exit `2`. |
| `--client`       | switch                         | off                               | Change the client identity's keyset instead of the server's.                              |

Behaviour: adding guardians or raising the threshold takes effect at once. Removing a guardian or lowering the threshold waits out the recovery delay, so a stolen admin key cannot swap in guardians of its own.

Example:

```
$ id keyset guardians \
    fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210 \
    1111111111111111111111111111111111111111111111111111111111111111 \
    --threshold 2
```

Failures: a signing key that is not an active admin key of the keyset is refused, exit `1`.

### `keyset checkpoint`

Checkpoints the current keyset head with this identity's key, which must be an active device key. The head becomes final here: a fork that later arrives can no longer displace it.

```
id keyset checkpoint [--client]
```

| Flag       | Argument | Default | Meaning                                                          |
| ---------- | -------- | ------- | ---------------------------------------------------------------- |
| `--client` | switch   | off     | Checkpoint the client identity's keyset instead of the server's. |

Example:

```
$ id keyset checkpoint
```

Failures: a signing key that is not an active device key is refused, exit `1`.

### `keyset recovery`

Guardian recovery of an identity whose keys are all lost. Records go through a recovery relay file, which attests when it first saw each one; share that file among the devices and guardians taking part. `--relay` is required on all six recovery subcommands; omitting it is a clap error, exit `2`. Each recovery subcommand signs with this device's identity key, or the client key with `--client` — except `status`, which takes no `--client`.

#### `keyset recovery publish`

Copies this identity's keyset records into the relay, so a successor can pin its head and its approvals can be checked. Owners and guardians both publish.

```
id keyset recovery publish --relay <FILE> [--client]
```

| Flag       | Argument  | Default  | Meaning                                                       |
| ---------- | --------- | -------- | ------------------------------------------------------------- |
| `--relay`  | file path | required | The recovery relay file.                                      |
| `--client` | switch    | off      | Publish the client identity's keyset instead of the server's. |

Example:

```
$ id keyset recovery publish --relay ./toy-relay.json
```

Failures: an unwritable relay file fails the command, exit `1`.

#### `keyset recovery request`

From a new device, asks the guardians of an identity to recover it. This device's key becomes the identity's admin and device key once enough guardians approve and the recovery delay has passed.

```
id keyset recovery request <IDENTITY> --relay <FILE> [--reason <TEXT>] [--client]
```

| Flag         | Argument        | Default             | Meaning                                                      |
| ------------ | --------------- | ------------------- | ------------------------------------------------------------ |
| `<IDENTITY>` | hex identity ID | required positional | The identity to recover (its hex identity ID).               |
| `--relay`    | file path       | required            | The recovery relay file.                                     |
| `--reason`   | text            | `lost every key`    | Why, shown to every device and guardian told of the request. |
| `--client`   | switch          | off                 | Sign with the client key instead of the server key.          |

The command prints the request ID; that ID is the `<REQUEST>` argument of `approve`, `cancel`, `status` and `complete`.

Example:

```
$ id keyset recovery request \
    fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210 \
    --relay ./toy-relay.json
```

Failures: an identity with no keyset records in the relay fails the command, exit `1`.

#### `keyset recovery approve`

As a guardian, approves a recovery request. Also publishes this guardian identity's keyset, so the approval can be checked.

```
id keyset recovery approve <REQUEST> --relay <FILE> [--client]
```

| Flag        | Argument   | Default             | Meaning                                                 |
| ----------- | ---------- | ------------------- | ------------------------------------------------------- |
| `<REQUEST>` | request ID | required positional | The request ID, as `request` printed it.                |
| `--relay`   | file path  | required            | The recovery relay file.                                |
| `--client`  | switch     | off                 | Approve as the client identity instead of the server's. |

Example:

```
$ id keyset recovery approve toy-request-id --relay ./toy-relay.json
```

Failures: a signer who is not a named guardian of the identity is refused, exit `1`. An unknown request ID fails the command, exit `1`.

#### `keyset recovery cancel`

Cancels a recovery request with any surviving admin or device key of the identity being recovered.

```
id keyset recovery cancel <REQUEST> --relay <FILE> [--client]
```

| Flag        | Argument   | Default             | Meaning                                             |
| ----------- | ---------- | ------------------- | --------------------------------------------------- |
| `<REQUEST>` | request ID | required positional | The request ID.                                     |
| `--relay`   | file path  | required            | The recovery relay file.                            |
| `--client`  | switch     | off                 | Sign with the client key instead of the server key. |

Example:

```
$ id keyset recovery cancel toy-request-id --relay ./toy-relay.json
```

Failures: a signer holding no surviving admin or device key of the identity is refused, exit `1`. An unknown request ID fails the command, exit `1`.

#### `keyset recovery status`

Shows where a recovery request stands. This is the one keyset subcommand with no `--client` flag; passing `--client` is a clap error, exit `2`.

```
id keyset recovery status <REQUEST> --relay <FILE>
```

| Flag        | Argument   | Default             | Meaning                  |
| ----------- | ---------- | ------------------- | ------------------------ |
| `<REQUEST>` | request ID | required positional | The request ID.          |
| `--relay`   | file path  | required            | The recovery relay file. |

Example:

```
$ id keyset recovery status toy-request-id --relay ./toy-relay.json
```

Failures: an unknown request ID fails the command, exit `1`.

#### `keyset recovery complete`

On the requesting device, completes a recovery that is ready by relaying the rotation to the successor keys.

```
id keyset recovery complete <REQUEST> --relay <FILE> [--client]
```

| Flag        | Argument   | Default             | Meaning                                             |
| ----------- | ---------- | ------------------- | --------------------------------------------------- |
| `<REQUEST>` | request ID | required positional | The request ID.                                     |
| `--relay`   | file path  | required            | The recovery relay file.                            |
| `--client`  | switch     | off                 | Sign with the client key instead of the server key. |

Example:

```
$ id keyset recovery complete toy-request-id --relay ./toy-relay.json
```

Failures: a request that is not ready — too few guardian approvals, or the recovery delay has not passed — fails the command, exit `1`. An unknown request ID fails the command, exit `1`.

## `login`

Talks to a login authorizer's login routes over HTTP (#13710): reads the ID key bound to a login account, proves possession of that key, sets up or replaces a password (OPAQUE) login, unlocks the key a password protects, and — with the `web` feature — runs an authorizer itself. The wire and the stores behind the routes are covered in [The data crates](../library/data-crates.md); the hosted deployment of the same routes is covered in [The hosted worker](hosted-worker.md).

Every `login` subcommand accepts the family-level `--json` flag, defined on the `login` command itself: print JSON instead of lines.

### `login binding`

Read-only: sends `GET /login/bindings` to the authorizer and prints the ID key bound to the named account, or says the account is unbound. Nothing is signed and no session is opened.

```
id login binding --server <URL> (--opaque <ACCOUNT_ID> | --oidc-issuer <ISSUER> --oidc-subject <SUBJECT>) [--json]
```

| Flag             | Argument   | Default  | Meaning                                                       |
| ---------------- | ---------- | -------- | ------------------------------------------------------------- |
| `--server`       | URL        | required | The authorizer's base URL: https, or http on a loopback host. |
| `--opaque`       | account ID | none     | An OPAQUE (password) account identifier.                      |
| `--oidc-issuer`  | issuer     | none     | An OIDC account's issuer (`iss`); needs `--oidc-subject`.     |
| `--oidc-subject` | subject    | none     | An OIDC account's subject (`sub`); only its hash is sent.     |
| `--json`         | switch     | off      | Print JSON instead of lines (the family-level flag).          |

One account form is required: `--opaque`, or the `--oidc-issuer` / `--oidc-subject` pair together.

Example:

```
$ id login binding --server https://login.example --opaque alice
$ id login binding --server https://login.example \
    --oidc-issuer https://accounts.google.com --oidc-subject 1234 --json
```

Failures: an account with no binding is an answer, not an error — the command reports it as unbound.

### `login enrol`

Binds this node's ID key to a login account after a password or OIDC login, by signing the account's first `id/login-binding/v1` statement and enrolling it with the login's single-use session (`POST /login/session/bindings`). An account that is already bound is refused by the server: a login never replaces a binding.

With `--opaque`, prompts for the password once and runs an OPAQUE login; the wrapped key the password opens must be this node's ID key, or the enrolment is refused. With `--oidc`, asks the authorizer to start a login with its OIDC provider (`POST /login/oidc/start`, authorization code with PKCE), prints the provider's URL, and reads back the URL the browser was sent to after the login. Its `state` must be the one this login started; any other is refused before the code is sent (`POST /login/oidc/finish`). The account is the `(iss, sub)` pointer the provider's ID Token names.

```
id login enrol --server <URL> (--opaque <ACCOUNT_ID> | --oidc) --recovery-commitment <HEX> [--custody <PROFILE>] [--client] [--json]
```

| Flag                    | Argument   | Default       | Meaning                                                                                                                   |
| ----------------------- | ---------- | ------------- | ------------------------------------------------------------------------------------------------------------------------- |
| `--server`              | URL        | required      | The authorizer's base URL: https, or http on a loopback host.                                                             |
| `--opaque`              | account ID | none          | Log in with this OPAQUE (password) account identifier.                                                                    |
| `--oidc`                | switch     | off           | Log in with the authorizer's OIDC provider instead of a password.                                                         |
| `--recovery-commitment` | hex        | required      | SHA-256 of the identity's current recovery set, as 64 hex digits.                                                         |
| `--custody`             | profile    | `b-user-held` | The custody profile the identity was set up under (`a-service-held`, `b-user-held`, `c-security-code`, `d-pseudo-login`). |
| `--client`              | switch     | off           | Enrol the client key instead of the server key.                                                                           |
| `--json`                | switch     | off           | Print JSON instead of lines (the family-level flag).                                                                      |

Exactly one of `--opaque` and `--oidc` is required.

Examples:

```
$ id login enrol --server https://login.example --opaque alice \
    --recovery-commitment 5f1c…e2 --custody b-user-held
$ id login enrol --server https://login.example --oidc --recovery-commitment 5f1c…e2
```

Failures: a provider URL that is neither https nor loopback http, a returned URL whose `state` is another login's, a returned URL that carries an `error`, or an already-bound account fails the command, exit `1`.

### `login prove`

Proves to an authorizer that this node's ID key is the one bound to a login account. Asks for a fresh login challenge (`POST /login/challenges`), signs it with the local ID key and sends the answer back (`POST /login/challenges/verify`). The challenge is signed only if it is a login challenge for the named account and the `--audience` you expect, so a server cannot pass on another relying party's challenge. Nothing is enrolled or changed; the key never leaves this machine.

With `--device-key` and `--scope`, the challenge is a new-device enrolment instead: the bound key signs a challenge naming the new device's public key and the pseudo-login scope it requests, and nothing else is signed. The proof does not itself grant the scope.

```
id login prove --server <URL> (--opaque <ACCOUNT_ID> | --oidc-issuer <ISSUER> --oidc-subject <SUBJECT>) --audience <AUDIENCE> [--device-key <HEX> --scope <ENTRY>...] [--client] [--json]
```

| Flag             | Argument   | Default  | Meaning                                                                                   |
| ---------------- | ---------- | -------- | ----------------------------------------------------------------------------------------- |
| `--server`       | URL        | required | The authorizer's base URL: https, or http on a loopback host.                             |
| `--opaque`       | account ID | none     | An OPAQUE (password) account identifier.                                                  |
| `--oidc-issuer`  | issuer     | none     | An OIDC account's issuer (`iss`); needs `--oidc-subject`.                                 |
| `--oidc-subject` | subject    | none     | An OIDC account's subject (`sub`); only its hash is sent.                                 |
| `--audience`     | string     | required | The relying party the challenge must name; any other is refused unsigned.                 |
| `--device-key`   | hex        | none     | Prove a new-device enrolment for this device public key (64 hex digits); needs `--scope`. |
| `--scope`        | entry      | none     | A pseudo-login scope entry the new device requests; repeat for several.                   |
| `--client`       | switch     | off      | Sign with the client key instead of the server key.                                       |
| `--json`         | switch     | off      | Print JSON instead of lines (the family-level flag).                                      |

Example:

```
$ id login prove --server https://login.example --audience id-login --opaque alice
$ id login prove --server https://login.example --audience id-login --opaque alice \
    --device-key <64 hex digits> --scope world:alpha:read --scope world:alpha:post
```

Failures: a challenge that names another account, another audience or another purpose (a different device or scope) is refused unsigned.

### `login register`

Sets up (or changes) the password login for an OPAQUE account. Prompts for the password twice, runs OPAQUE registration with the authorizer and uploads this node's ID key wrapped under a key only the password can rebuild. The password and the unwrapped key never leave this machine. When the account is already bound to this node's key, the change is authorised by signing a password-replacement challenge, which must name the `--audience` you expect.

```
id login register --server <URL> --opaque <ACCOUNT_ID> [--audience <AUDIENCE>] [--client] [--json]
```

| Flag         | Argument   | Default  | Meaning                                                                                         |
| ------------ | ---------- | -------- | ----------------------------------------------------------------------------------------------- |
| `--server`   | URL        | required | The authorizer's base URL: https, or http on a loopback host.                                   |
| `--opaque`   | account ID | required | The OPAQUE (password) account identifier.                                                       |
| `--audience` | string     | none     | The relying party a password-replacement challenge must name; needed once the account is bound. |
| `--client`   | switch     | off      | Wrap the client key instead of the server key.                                                  |
| `--json`     | switch     | off      | Print JSON instead of lines (the family-level flag).                                            |

Examples:

```
$ id login register --server https://login.example --opaque alice
$ id login register --server https://login.example --opaque alice --audience id-login
```

Failures: none specific to this subcommand beyond the common exit behaviour.

### `login unlock`

Logs in with a password and saves the ID key the authorizer holds for the account. Prompts for the password once, runs an OPAQUE login and opens the wrapped ID key the server returns with a key only the password can rebuild. The password and the opened key never leave this machine. When the account is bound, the opened key must be the bound one. The key is written to the key file only if none exists; an existing different key is never replaced.

```
id login unlock --server <URL> --opaque <ACCOUNT_ID> [--client] [--json]
```

| Flag       | Argument   | Default  | Meaning                                                       |
| ---------- | ---------- | -------- | ------------------------------------------------------------- |
| `--server` | URL        | required | The authorizer's base URL: https, or http on a loopback host. |
| `--opaque` | account ID | required | The OPAQUE (password) account identifier.                     |
| `--client` | switch     | off      | Save to the client key file instead of the server key file.   |
| `--json`   | switch     | off      | Print JSON instead of lines (the family-level flag).          |

Examples:

```
$ id login unlock --server https://login.example --opaque alice
$ id login unlock --server https://login.example --opaque alice --client --json
```

Failures: none specific to this subcommand beyond the common exit behaviour.

### `login serve`

Runs a login authorizer: serves the login routes for one audience over HTTP. Built only with the `web` feature. Keeps its binding and OPAQUE account database and its OPAQUE server secrets under `--dir`; the secrets file is created owner-only on first start and reused after, so passwords registered once keep working across restarts.

With `--oidc-issuer`, it also takes OIDC logins (authorization code with PKCE) from that provider. Its authorization, token and JWKS endpoints are discovered from `<ISSUER>/.well-known/openid-configuration` at start, and the document must name the same issuer. Every provider URL must be https, or http on a loopback host. If the provider issued a client secret, it is read from `--oidc-client-secret-file` and sent to the token endpoint as HTTP Basic; it is never taken on the command line and never printed.

The listener speaks plain HTTP: clients accept it only on a loopback address, so put an HTTPS proxy in front of any other bind.

```
id login serve --audience <AUDIENCE> [--bind <ADDR>] [--dir <DIR>] [--ttl <SECONDS>]
    [--oidc-issuer <ISSUER> --oidc-client-id <CLIENT_ID> --oidc-redirect-uri <URI>
     [--oidc-client-secret-file <FILE>] [--oidc-leeway <SECONDS>]] [--json]
```

| Flag                        | Argument  | Default          | Meaning                                                                         |
| --------------------------- | --------- | ---------------- | ------------------------------------------------------------------------------- |
| `--bind`                    | address   | `127.0.0.1:8787` | The address to listen on.                                                       |
| `--audience`                | string    | required         | The relying-party name every challenge names; clients refuse to sign any other. |
| `--dir`                     | path      | `.id-login`      | The directory holding the login database and the OPAQUE server secrets.         |
| `--ttl`                     | seconds   | `300`            | Seconds a challenge, a pending login and a login session stay valid.            |
| `--oidc-issuer`             | URL       | none             | Also take OIDC logins from this provider (its exact issuer).                    |
| `--oidc-client-id`          | string    | none             | The client id registered with the provider; needed with `--oidc-issuer`.        |
| `--oidc-redirect-uri`       | URL       | none             | The redirect URI registered with the provider; needed with `--oidc-issuer`.     |
| `--oidc-client-secret-file` | file path | none             | A file holding the provider's client secret, for providers that issue one.      |
| `--oidc-leeway`             | seconds   | `60`             | Clock skew allowed when checking an ID Token's times.                           |
| `--json`                    | switch    | off              | Print JSON instead of lines (the family-level flag).                            |

Examples:

```
$ id login serve --audience id-login
$ id login serve --audience id-login --bind 127.0.0.1:8787 --dir /var/lib/id-login
$ id login serve --audience id-login --oidc-issuer https://accounts.google.com \
    --oidc-client-id 1234.apps.googleusercontent.com \
    --oidc-redirect-uri https://login.example/callback \
    --oidc-client-secret-file /etc/id-login/oidc-secret
```

Failures: with `--oidc-issuer`, a provider that cannot be discovered, a discovery document for another issuer, an endpoint that is neither https nor loopback http, or an unreadable or empty secret file stops the start, exit `1`.

## `setup`

Creates a native ID through the setup ceremony (#5884 §7, #20411). It generates a fresh Ed25519 key into its own key file (32 secret bytes, owner-only), records the custody variant you chose, shows the ten recovery codes once under the #5888 §7.1 disclosure, asks you to type one of them back, then signs and publishes the genesis record. The ID is not presented as created until that record is published.

```
id setup --variant <b|c|d-ready> [--key-file PATH] [--journal DIR] [--resume]
id setup --abort [--key-file PATH] [--journal DIR]
```

| Flag         | Argument | Default          | Meaning                                                                                                  |
| ------------ | -------- | ---------------- | -------------------------------------------------------------------------------------------------------- |
| `--variant`  | variant  | none             | Custody variant to attest: `b`, `c` or `d-ready`. Needed unless aborting. `a` is refused.                |
| `--key-file` | path     | `.id-native-key` | The native ID key file. Separate from the node keys `.iroh-key` and `.iroh-key-client`.                  |
| `--journal`  | dir      | `.id-genesis`    | Directory the public genesis record is written to, as `<identity hex>.genesis`.                          |
| `--resume`   | switch   | off              | Finish an incomplete setup with the key it already holds. New codes are shown.                           |
| `--abort`    | switch   | off              | Delete the key file of an incomplete setup. Refused once the ID is published. Conflicts with `--resume`. |

Variant `a`, service custody, starts only through a service's own enrolment, so a local setup refuses it at parse time.

Example (codes elided: they are secret values, and only their shape is documented here):

```
$ id setup --variant c
Keep these ten codes: they can get you back in if you lose access to your current key.
...
  Code 1 of 10   XXXX-XXXX-XXXX-XXXX-XXXX
  ...
  Code 10 of 10  XXXX-XXXX-XXXX-XXXX-XXXX

Print or write these down. ...

To check you can read them back, type Code 8 of 10: (typed code)
Your ID is created: <64 hex characters>
```

The typed code may be in any case, with or without dashes and spaces. A wrong code may be retried three times.

States and resumption:

- No key file: setup generates a key, then runs the ceremony.
- A key file whose ID has a published genesis: setup prints `This ID already exists` and changes nothing.
- A key file with no published genesis is an incomplete setup. Plain `id setup` refuses to continue and names `--resume` and `--abort`. Setup never generates a second key over it.
- If setup stops before publication (input ends, three wrong codes, a publication failure), the key file stays and nothing is published. Codes shown in that run are never used: `--resume` shows a new set.

Limitations: the key file needs a Unix filesystem with owner-only permissions; on other platforms custody refuses. The journal is a local directory; publishing it to a replicated store is later work.

Failures: a missing `--variant`, an incomplete setup without `--resume` or `--abort`, `--resume` or `--abort` with no key file, `--abort` after publication, a typed code that does not match after three tries, or a publication error fail the command, exit `1`.

## `peers`

Discovers and lists known peers. It discovers other `id` servers via gossip-based networking, RPC queries to a running serve instance, or both, and supports depth-based recursive crawling to find peers-of-peers.

```
id peers [NODE] [OPTIONS]
```

| Flag                     | Argument                 | Default                                                          | Meaning                                                                                                                                                                                                                                                                                                                                                                                                      |
| ------------------------ | ------------------------ | ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `[NODE]`                 | 64 hex characters        | — (none; the local serve)                                        | Remote node ID to query. When set, queries this specific node instead of the local serve instance.                                                                                                                                                                                                                                                                                                           |
| `--gossip`               | switch                   | off                                                              | Gossip-only discovery: join the topic and collect announcements, bypassing RPC entirely. Useful when no local serve is running.                                                                                                                                                                                                                                                                              |
| `--rpc`                  | switch                   | off                                                              | RPC-only discovery: query the server's `ListPeers` RPC. Fails if no local serve is running, unless a node ID is given.                                                                                                                                                                                                                                                                                       |
| `--depth`                | integer, `0..`           | `1`                                                              | Recursive depth for peer-of-peer crawling. `0` = no crawl, `1` = query direct peers, `N` = recursively query up to `N` levels deep. A negative value fails: clap's value parser rejects it (the handler also refuses a negative depth).                                                                                                                                                                      |
| `--max-peers`            | integer                  | `1000`                                                           | Maximum total peers to discover. A hard cap to prevent unbounded crawling.                                                                                                                                                                                                                                                                                                                                   |
| `--timeout`              | integer (seconds)        | `30`                                                             | Per-crawl timeout in seconds.                                                                                                                                                                                                                                                                                                                                                                                |
| `--bootstrap`            | comma-separated node IDs | — (none)                                                         | Node IDs for gossip bootstrapping, supplementary to DHT auto-discovery. These nodes are contacted first when joining the gossip topic.                                                                                                                                                                                                                                                                       |
| `--topic`                | string                   | from `defaults.json`, else the constant `id-peer-discovery-v1`   | Gossip topic name for peer discovery. Use a custom topic for private networks.                                                                                                                                                                                                                                                                                                                               |
| `--topic-secret`         | string                   | from `defaults.json`, else the constant `id-public-discovery-v1` | Shared secret for topic access control, used to encrypt DHT bootstrap records. The value is never echoed.                                                                                                                                                                                                                                                                                                    |
| `--no-default-bootstrap` | switch                   | off                                                              | Skip default bootstrap node IDs from `defaults.json`; only CLI-provided `--bootstrap` nodes are used.                                                                                                                                                                                                                                                                                                        |
| `--no-default-topic`     | switch                   | off                                                              | Skip the topic and secret from `defaults.json`; fall back to the hardcoded constant values.                                                                                                                                                                                                                                                                                                                  |
| `--no-relay`             | switch                   | off                                                              | Disable relay servers and use direct connections only.                                                                                                                                                                                                                                                                                                                                                       |
| `--no-mdns`              | switch                   | off                                                              | Disable mDNS local peer discovery, which is on by default.                                                                                                                                                                                                                                                                                                                                                   |
| `--dht`                  | switch                   | off                                                              | Enable BitTorrent Mainline DHT peer discovery (requires `--features dht`).                                                                                                                                                                                                                                                                                                                                   |
| `--abuse`                | switch                   | off                                                              | Show the local serve instance's per-peer abuse counters instead of listing peers: frames and bytes admitted by the abuse evaluator, split by direction, with the policy rates shown alongside. Read-only. Local serve only; cannot be combined with `--gossip` or a remote `[NODE]`. The counters cover world-protocol traffic only: a serve running without `--world` records none and the report is empty. |

Behaviour: the default mode is RPC-then-gossip: try RPC (query the local serve), then gossip as fallback. `--rpc` and `--gossip` each pin one mode. The topic and topic-secret defaults follow the same resolution as `serve`: file defaults from `defaults.json` are consulted first and the named constants are the fallback, which is why `--no-default-topic` exists (the same pattern as disagreement CLI-6 for `serve`).

Examples — list peers from the local serve, crawl three levels deep, and discover directly by gossip on a toy private topic:

```
$ id peers
$ id peers --depth 3
$ id peers --gossip --topic toy-net
$ id peers --abuse
```

Failures: an invalid `[NODE]` fails with `invalid node ID: must be 64 hex characters`, exit `1`. `--rpc` with no local serve running and no node ID fails the command, exit `1`. `--abuse` combined with `--gossip` or a remote `[NODE]` fails the command, exit `1`. A negative `--depth` is a clap error, exit `2`.

## `petname`

Lists the petnames one owner gave, read-only, from a `petnames.jsonl` journal. Petnames are private to their owner: the command changes no petname state and shares nothing with peers.

```
id petname list --file <PATH> --owner <ACCOUNT> [--json]
```

| Flag      | Argument          | Default      | Meaning                                                                                        |
| --------- | ----------------- | ------------ | ---------------------------------------------------------------------------------------------- |
| `--file`  | path              | — (required) | The `petnames.jsonl` journal to read.                                                          |
| `--owner` | 64 hex characters | — (required) | The owner whose petnames to list.                                                              |
| `--json`  | switch            | off          | Parent flag: print one JSON array of `{"account": ..., "name": ...}` objects instead of lines. |

## `moderation`

Signs, inspects and resolves `id.label/1` moderation labels from local files ([`cli/moderation.rs`](../../crates/id-cli/src/cli/moderation.rs), #21550). A label is a labeler's signed, advisory statement about one `id://` object, such as `spam` or `!hide`. Each user decides which labelers to follow and what each value means to them. These commands read and write only the files they are given: nothing is published, sent to peers, hidden or deleted.

```
id moderation sign --key <PATH> --target <URI> --value <VALUE> --out <PATH> [--hash <HEX>] [--retract] [--reason <CATEGORY>] [--created <SECS>] [--expires <SECS>]
id moderation inspect <FILE>
id moderation resolve --subscriptions <PATH> --target <URI> [--hash <HEX>] [--now <SECS>] <LABEL>...
```

`sign` signs with an existing raw 32-byte key file and refuses to replace an existing `--out` file. `--retract` writes a label that withdraws the labeler's earlier label with the same target and value. `inspect` verifies one envelope and prints its fields. `resolve` verifies each label file, reports any that do not verify, and prints the action the subscriptions give the target, with the labeler and value behind it. `--json` prints JSON instead of lines.

The subscriptions file is JSON. Each action is one of `allow`, `warn`, `collapse`, `blur` or `hide`; the most severe one wins, the newest label per labeler and value counts, and a retraction wins a tie. `clock_skew_secs` (default 300) is how far into the future a label's creation time may be.

```json
{
  "clock_skew_secs": 300,
  "labelers": {
    "<64 hex labeler key>": { "spam": "hide", "nsfw": "blur" }
  }
}
```

## Canonical living specifications and CI

- **Groups & identity CLI sources:** [`cli/groups.rs`](../../crates/id-cli/src/cli/groups.rs) (7 `GroupCommand` variants), [`cli/claim.rs`](../../crates/id-cli/src/cli/claim.rs) (6 `ClaimCommand` variants), [`cli/doc.rs`](../../crates/id-cli/src/cli/doc.rs) (5 `DocCommand` variants), [`cli/talk.rs`](../../crates/id-cli/src/cli/talk.rs), [`cli/writer_sets.rs`](../../crates/id-cli/src/cli/writer_sets.rs), [`cli/hosted.rs`](../../crates/id-cli/src/cli/hosted.rs), [`cli/login.rs`](../../crates/id-cli/src/cli/login.rs), [`cli/setup.rs`](../../crates/id-cli/src/cli/setup.rs), [`cli/petname.rs`](../../crates/id-cli/src/cli/petname.rs), and [`cli/moderation.rs`](../../crates/id-cli/src/cli/moderation.rs).
- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) specifies guest capability `wants` declarations, ceilings, and provider side-contracts paired with identity and group delegation.
- **Plaza Host ABI v1:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host ABI boundary for worlds consuming group memberships, claims, and signed identity envelopes (`16` `plaza_*` exports plus linear `memory`, `plaza_abi_version() -> 1`, and paired startup profile getters `plaza_compiler_dialect_version() -> 1` (`roc-v1`) and `plaza_state_codec_version() -> 1` (`utf8-text-v1`)).
- **Web Wasm & native stdio ABIs:** [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) defines the browser Wasm ABI v1 (`14` `web_*` exports plus linear `memory`, `web_abi_version() -> 1`, with `12` required exports and `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), and [`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) defines the native `x64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`).
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` UTC plus `workflow_dispatch`, `5`–`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `17 7 * * *` UTC plus `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.
