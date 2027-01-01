# Running a node: serve, worlds and the hosted edition

`id serve` is the only command that hosts anything. Every other command in [serve and publications](../reference/cli-serve.md) and in the world family is a client of a running serve, or works on a local store. This chapter is the operator version: what to pass, what it binds, what it writes to disk, and what stops working when the process stops. The full flag list is in [serve and publications](../reference/cli-serve.md); the data layout behind it is in [Backup, restore and data directories](backup-and-restore.md).

## The basic node

```text
id serve
```

With no flags, serve:

- opens the blob and name store in the data directory (the current directory by default, or the directory given to the global `--data-dir <DIR>` flag, or the directory created by the global `--new [<NAME>]` flag);
- takes the serve lock `.iroh-serve.lock` in that data directory (see "The serve lock" below);
- starts an Iroh QUIC endpoint on port `0`. Port `0` is the literal default of `--iroh-port <PORT>`: the operating system assigns the port. There is no fixed Iroh port to open in a firewall;
- announces and discovers peers with gossip, mDNS and the relay, all on by default;
- serves no web UI and hosts no world. Both are opt-in flags, below.

Serve runs until it is interrupted. The binary itself has no daemon mode and no stop verb: run it in the foreground, in a terminal multiplexer, or under a service supervisor. On NixOS, `pkgs/id/nix/id-module.nix` defines a `systemd.services` unit (`id-<name>`, such as `id-primary`) per configured `services.id.instances.<name>` entry (see "Running a world host under NixOS" below); there is no launchd plist in the repository.

On the NixOS host configuration, `nixos/services/id-mail/default.nix` configures the primary `id` instance on port `3005` (`services.id.instances.primary.port = 3005`). A second demo node on laptop loopback port `3210` appears only in operator standing notes and is not configured in the repository; a fresh `id serve --web` defaults to port `3000`.

## Choosing a self-hosted shape

The [self-hosting decision](https://github.com/developing-today/code/issues/5975) names four intended support shapes: full system (worlds, chat and registry), worlds without chat, chat only, and registry only. These are support boundaries, not four installation recipes. Leave out a surface only when the remaining peers can still resolve the references they need and agree on identity, capabilities and a supported wire version.

**Started is not interoperable.** A successful start proves the selected process can open its local state. A shared Rust library likewise does not prove compatibility with a peer. Before declaring a self-hosted shape interoperable, record the tested feature set and peer revisions, protocol version, negotiated capabilities, and matching [adapter conformance matrix](https://github.com/developing-today/code/issues/5814) result. A result for registry lookup alone does not certify world traffic, chat, another peer version or an untested direction. Mark those cells unverified until a matching test passes.

The [conformance research chapter](../research/federation.md) distinguishes scripted peer fixtures from evidence involving real peer implementations.

## Data directory selection

The global flags decide where a node lives, and they apply to every command, not only to `serve`:

| Flag                   | Effect                                                                                                                                                                                                                     |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `-d, --data-dir <DIR>` | Use `<DIR>` as the base directory for `.iroh-store`, `.iroh-key` and `.iroh-serve.lock`. The directory is created if missing. The process changes directory into it at startup. Conflicts with `--new`.                    |
| `--new [<NAME>]`       | Create `.iroh/<NAME>/` under the current directory and use it as the data directory. With no name, a random 8-hex name is used. Startup fails if the directory already exists. The name must not contain `/`, `\` or `..`. |

Running two nodes on one machine means two data directories. Two serves in one data directory do not work; the second one meets the serve lock and the single-opener store lock (see [Troubleshooting](troubleshooting.md)).

## The web UI

| Flag                     | Default     | Effect                                                                                                                                                                                                                                                                |
| ------------------------ | ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--web`                  | off         | Start the HTTP web UI. Startup fails on a build without the `web` feature; see [Troubleshooting](troubleshooting.md).                                                                                                                                                 |
| `--port <PORT>`          | `3000`      | Web port. `0` lets the operating system assign the port.                                                                                                                                                                                                              |
| `--bind <IP>`            | `127.0.0.1` | Web bind address. The default binds loopback only.                                                                                                                                                                                                                    |
| `--web-listen <IP:PORT>` | none        | Repeatable. Replaces the `web_bindings` list from `defaults.json`. Startup fails if `--web-listen` is combined with an explicitly set `--bind` or `--port`.                                                                                                           |
| `--web-token <TOKEN>`    | unset       | Gate token for the web UI, accepted as the `id_token` cookie, as `Authorization: Bearer`, or as a `?token=` query parameter that sets the cookie and redirects. The environment variable `ID_WEB_TOKEN` sets the same value. The value is never printed in this book. |
| `--web-cookie-secure`    | off         | Mark web cookies `Secure`. The environment variable `ID_WEB_COOKIE_SECURE` sets the same flag.                                                                                                                                                                        |

Startup prints a warning when a web listener is bound without `--web-token`. On a loopback bind the web layer also enforces a Host allow-list (`localhost`, `127.0.0.1`, `::1`, plus operator extras) and a same-origin check on requests that carry an `Origin` header. Binding to a non-loopback address without a token removes the loopback protection and leaves the token as the only gate; the book states the mechanism and makes no recommendation beyond that fact. The pages and routes themselves are in [The web UI: pages and HTTP API](../reference/web-ui.md).

## Hosting a world

| Flag                                        | Default                | Effect                                                                                                                                                              |
| ------------------------------------------- | ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--world`                                   | off                    | Host a multiplayer world. Requires the `world-state` capability and `--world-admin-token <TOKEN>`.                                                                  |
| `--world-admin-token <TOKEN>`               | unset                  | The admin token for the hosted world. The environment variable `ID_WORLD_ADMIN_TOKEN` sets the same value. The value is never printed in this book.                 |
| `--world-name <NAME>`                       | `lobby`                | Name of the default world. Its files live in `.id-worlds/<NAME>/` inside the data directory. The name uses the characters `a-z`, `0-9`, `-` and `_`.                |
| `--world-module <FILE>`                     | none                   | A precompiled Wasm module (Roc ABI) to load into the world. Requires `--world`, `world-state` and `sandbox-exec`.                                                   |
| `--world-checkpoint-every <N>`              | `1000`                 | Journal events between checkpoints. `0` never trims the journal.                                                                                                    |
| `--world-min-tick-ms <MS>`                  | `1000`                 | Minimum tick cadence for hosted worlds, in milliseconds (range `40..=60000`). Requires `--world`.                                                                   |
| `--world-max-open <N>`                      | `256`                  | Maximum open worlds.                                                                                                                                                |
| `--world-max-sessions <N>`                  | `1024`                 | Maximum world sessions.                                                                                                                                             |
| `--world-max-per-account <N>`               | `0`                    | Maximum open worlds one account may hold at once (#1067). `0` means no per-account bound. Requires `--world`.                                                       |
| `--world-storage-max-per-account <BYTES>`   | `0`                    | Maximum storage bytes one account may be charged at once (#1067). `0` means no per-account bound. Requires `--world`.                                               |
| `--world-idle-secs <N>`                     | `600`                  | Seconds before an idle world is closed. `0` keeps worlds open. With `--world-host` the default is `900` and `0` is refused; pin a world with `id host pin` instead. |
| `--world-boot-window-secs <N>`              | `600`                  | Replay-refusal window after startup, in seconds. `0` disables it.                                                                                                   |
| `--world-cap-policy <POLICY>`               | `deny`                 | Capability policy for the default world's program. The other documented value is `grant-on-use`.                                                                    |
| `--world-allowed-caps <NAMES>`              | none                   | Comma-separated server-wide capability ceiling. The value `*` is refused here.                                                                                      |
| `--world-cap <NAME>`                        | none                   | Repeatable. One capability for the default world's program. `*` means the whole catalog.                                                                            |
| `--world-ssh-port <PORT>`                   | none                   | Serve the world over SSH, bound to the `--bind` address. Requires `--world`. Actual SSH serving exists only in a build with the `ssh` feature.                      |
| `--world-native`                            | off                    | Accept native (ELF) module installs, in the OS-sandbox tier.                                                                                                        |
| `--world-source-only`                       | off                    | Accept Roc-source installs only. Conflicts with `--world-module`. The environment variable `ID_WORLD_SOURCE_ONLY` sets the same flag.                               |
| `--world-module-trust-key <HEX>`            | none                   | Repeatable. Ed25519 module-signing public key (hex) trusted by this server. Requires `--world`.                                                                     |
| `--world-partition <LABEL>`                 | none                   | Serve worlds inside one lowercase `[a-z0-9-]` jurisdiction partition (at most 63 bytes). Conflicts with `--ephemeral` and `--world-host`.                           |
| `--world-member-read-replica-config <FILE>` | none                   | JSON configuration for an already-synchronized member read replica. Requires both `--world` and `--world-host`.                                                     |
| `--world-http-request-bindings <FILE>`      | none                   | JSON array of host-bound `http.request` header bindings (secret names only; secret values live in separate private files). Requires `--world`.                      |
| `--world-http-request-secret-dir <DIR>`     | none                   | Private directory containing one `0600` file per bound secret name referenced by `--world-http-request-bindings`. Requires `--world`.                               |
| `--roc-bin <BIN>`                           | `roc`                  | Roc compiler binary used by `id world compile`. Defaults to `ID_ROC_BIN` or `roc` on `PATH`.                                                                        |
| `--roc-platform <DIR>`                      | `./examples/roc-world` | World platform directory used for on-the-fly `id world compile`. Defaults to `ID_ROC_PLATFORM` or `./examples/roc-world`.                                           |

The runtime limits for guest execution are flattened from `WorldRuntimeArgs` in the same family: `--world-fuel <UNITS>` (default `10000000`), `--world-memory-mib <MIB>` (default `16`), `--world-message-kib <KIB>` (default `1024`), `--world-total-memory-mib <MIB>` (default `64`), the concurrency bounds `--world-guest-burn-concurrency <COUNT>` (default `0` = auto, parallelism − 2) and `--world-guest-burn-per-account-concurrency <COUNT>` (default `0` = no per-account bound), and the native-tier limits `--world-native-memory-mib <MIB>` (default `256`), `--world-native-cpu-secs <SECS>` (default `10`) and `--world-native-deadline-ms <MS>` (default `10000`). Confirmation mail for world sign-up has three mutually conflicting sinks, all requiring `--world`: `--world-mail-outbox <DIR>`, `--world-mail-command <PROG>` and `--world-mail-smtp <IP:PORT>` (SMTP also requires `--world-mail-from <ADDR>` and must be loopback).

A toy world host, with invented values:

```text
id --data-dir toy-node serve --web --world --world-admin-token toy-admin-token --world-name lobby
```

Clients then join with the commands in [World commands: joining and playing](../reference/cli-worlds.md). Administration is in [World commands: administering and verifying](../reference/cli-worlds-admin.md).

### Running a world host under NixOS

`id serve --world-host` serves `.id-worlds` in the data directory as a host-mode data root. In that mode a client's connection wakes an asleep world unless its wake mode is `operator`. Pinned worlds are never closed, idle worlds are recorded asleep, and archived worlds are refused. The node also answers the operator CLI on `.id-worlds/host.sock`. That socket is readable and writable by the service's user alone. One process is the whole deployment: no separate `id host run` is needed, and a second host on the same root is refused.

The NixOS module in `pkgs/id/nix/id-module.nix` turns this on per instance:

```nix
services.id.instances.primary = {
  enable = true;
  environmentFile = "/run/secrets/id-world.env"; # sets ID_WORLD_ADMIN_TOKEN
  world = {
    enable = true;
    host = true;
    # idleSecs = 900; # the default under world.host; 0 is refused
  };
};
```

The module refuses `world.host` without `world.enable`, on an ephemeral instance, and without an `environmentFile`. Keep the environment file out of the Nix store. Alongside `enable`, `web`, `port`, `ephemeral`, `world.*` and `environmentFile`, each `services.id.instances.<name>` entry also accepts `irohPort` (default `0`), `noRelay`, `noGossip`, `noMdns`, `publicDiscovery.{services,dht,relay,bootstrap,index}`, `extraArgs` (list of extra flags passed to `id serve`) and `openFirewall` (default `false`). The service runs as a dynamic user, so the operator drives it as root, naming the instance's data root:

```text
id host list    /var/lib/id-primary/.id-worlds
id host stop    /var/lib/id-primary/.id-worlds lobby --actor alice
id host start   /var/lib/id-primary/.id-worlds lobby --actor alice
id host pin     /var/lib/id-primary/.id-worlds lobby
id host disk-limit /var/lib/id-primary/.id-worlds lobby 10737418240
id host jurisdiction /var/lib/id-primary/.id-worlds lobby eu
id host region  /var/lib/id-primary/.id-worlds lobby north lobby-north
id host export  /var/lib/id-primary/.id-worlds lobby /var/lib/id-primary/lobby.idworld
```

- **Start:** opens an asleep world whatever its wake mode is.
- **Stop:** records the world asleep and drains it. Sessions still attached see the world close.
- **Archive and restore:** follow the lifecycle. A live world is stopped before it is archived, and an archived world is restored before it starts.
- **Disk limit:** caps the bytes a world may hold on disk (journal, modules and other files, as `id host inspect` counts them). A world over its limit is not woken, by a client or by `id host start`, until the limit is raised or lifted with `off`. A live world is never paused for it.
- **Jurisdiction and regions:** `id host jurisdiction` binds a world to a jurisdiction label, and `id host region` binds a region of a coordinator world to a shard world with the same jurisdiction. Both bindings are permanent: repeating one changes nothing, and a different label or shard is refused without changing the host file. Owner registration, handoffs and their recovery read owner jurisdictions from these bindings, never from the caller.
- **CPU and memory limits:** come from the world's own execution profile, resolved beneath the host's ceilings; a request can only lower a bound. `id host inspect` prints them on its `run-limits` line, marked `(world request)` when the world asked for any. A guest call over its fuel or memory bound is refused and the world stays live.
- **Egress:** outbound paths (`http.fetch`, `http.request` with host-resolved credential bindings via `--world-http-request-bindings`, #21545, and `ws.connect`/`net.connect` up to eight open sockets per world, #21547) are all bounded by the host's fetch allowlist (`--world-http-fetch-host`). A host-mode data root lists no hosts, so `id host inspect` prints `egress none` and a hosted world makes no outbound request. Where hosts are listed, `http.fetch` grants each world at most 10 fetches a minute, with 2 KiB URLs and 32 KiB responses, and both `http.fetch` and `http.request` refuse `https`-to-`http` redirect downgrades with `redirect_downgrade` (#22909, #32191).
- **Storage pressure:** `id host propose-archive <root> <asleep-bytes>` lists the asleep worlds whose archiving would bring asleep storage within that budget, least recently changed first. Pinned worlds are never proposed. It only proposes: automation never archives, so nothing changes until you run `id host archive`.
- **Export:** the node writes the file itself, with the host key at `.id-worlds/host.key`. The path must be one the service may write, such as its state directory.
- **Restart:** worlds recorded live are reopened after a restart, and a world that fails replay fails the start loudly.

The VM test `nixos-world-host` (`pkgs/id/nix/tests/world-host-test.nix`) runs these steps against the module.

### What is public, what is private

The deployment pack draws the public/private split (design §3) at the process boundary. The public main endpoint is the world host itself: clients reach its worlds over iroh (and the web listener, when `--web` is on). Everything behind it is private by construction, not by firewall rule: the operator control plane is `host.sock`, a Unix socket in the data root that only the service's own user can read or write, and the data root itself is plain files under that user's state directory. There is no network listener for operating the host — a connection attempt to the node's backend pieces from outside can only reach the public endpoint, never the control socket or the journals. Deeper backend pieces (a second `id` server whose worlds are not public) follow the same rule: run them with no web listener and no relay on a host reachable only through a private tunnel, and drive them over their local `host.sock` from inside that tunnel.

### Copying a world in while it is asleep

A world is its directory, so moving one between hosts is a directory copy — done while the world is asleep, never while it is live:

1. At the source, stop the world (`id host stop <SRC-ROOT> <WORLD>`) and confirm `id host list <SRC-ROOT>` shows it asleep.
2. Copy the world's directory into the node's data root under the name it should have here, e.g. `cp -a <SRC-ROOT>/<WORLD> /var/lib/id-primary/.id-worlds/<WORLD>` (any faithful copy works; the journal is the world).
3. Adopt it: `id host adopt /var/lib/id-primary/.id-worlds <WORLD> --actor <YOU>`. The node records it asleep; a directory without a `journal.jsonl`, or a name the host already records, is refused.
4. Confirm `id host list /var/lib/id-primary/.id-worlds` shows the world asleep, then walk it once with the operator verbs alone: `id host start … <WORLD>` (it replays and serves), `id host stop … <WORLD>`.

### After a power cut: verifying recovery

Power events are ordinary host restarts (design §5); there is no recovery machinery to run, only state to verify:

1. Let the service come back on its own (`systemctl status id-primary`), then confirm the node answers: `id host list /var/lib/id-primary/.id-worlds`.
2. Check each world against what the host file recorded before the cut: worlds recorded live are live again (each replayed from its own journal; a world that was mid-append recovers to its last fsynced entry), worlds recorded asleep are still asleep and untouched, archived worlds are still archived.
3. For any world that was live, `id host inspect /var/lib/id-primary/.id-worlds <WORLD>` shows the replay's result as its last recovery entry; a world that fails replay fails the service start loudly instead — check `journalctl -u id-primary` for it.
4. Start one world that was asleep and stop it again, to prove the operator path end to end.

## Discovery: relay, gossip, mDNS and DHT

| Flag                             | Default              | Effect                                                                                                                                                                                                                                                                                                                      |
| -------------------------------- | -------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--no-relay`                     | relay on             | Direct connections only; no relay is used.                                                                                                                                                                                                                                                                                  |
| `--no-gossip`                    | gossip on            | No gossip discovery or announcement.                                                                                                                                                                                                                                                                                        |
| `--gossip`                       | —                    | Force gossip on. Conflicts with `--no-gossip`.                                                                                                                                                                                                                                                                              |
| `--no-mdns`                      | mDNS on              | Disable mDNS local discovery.                                                                                                                                                                                                                                                                                               |
| `--dht`                          | off                  | Enable mainline DHT address lookup and publishing. The flag parses in every build; the `dht` cargo feature controls the underlying behaviour in `id-sync`.                                                                                                                                                                  |
| `--bootstrap <IDS>`              | from `defaults.json` | Comma-separated bootstrap node IDs. Repeatable through the comma delimiter.                                                                                                                                                                                                                                                 |
| `--no-default-bootstrap`         | —                    | Ignore bootstrap IDs from `defaults.json`.                                                                                                                                                                                                                                                                                  |
| `--topic <TOPIC>`                | see below            | Gossip topic.                                                                                                                                                                                                                                                                                                               |
| `--topic-secret <SECRET>`        | see below            | Gossip topic secret. The value is never printed in this book.                                                                                                                                                                                                                                                               |
| `--no-default-topic`             | —                    | Ignore topic and secret from `defaults.json`; fall back to the hardcoded constants.                                                                                                                                                                                                                                         |
| `--journal-gossip-store <PATH>`  | off                  | Open this `GraphJournalStore`, seed each named journal's maintenance records into a verified `GossipState`, serve `/id-journal-gossip/1` (`JournalGossipProtocol`), and persist admitted peer-sent witness handovers back into the store via its after-exchange hook (#32369, #32387). Requires `--journal-gossip-journal`. |
| `--journal-gossip-journal <HEX>` | none                 | 64-hex `raw-blake3-256` genesis ID of a journal to gossip over `/id-journal-gossip/1`. Repeatable. Requires `--journal-gossip-store`.                                                                                                                                                                                       |

The topic defaults follow a two-step precedence (disagreement CLI-6, resolved in `crates/id-cli/src/cli/mod.rs`). Current `--help` states this directly: a stock `id serve` reads `topic` and `topic_secret` from the embedded `defaults.json` first, and falls back to the hardcoded constants `id-peer-discovery-v1` and `id-public-discovery-v1` only when `defaults.json` supplies no value or `--no-default-topic` is passed. The shipped `defaults.json` sets those same strings today, so if `defaults.json` changes, serve follows the file rather than the constants unless `--no-default-topic` is passed. The `--version` output reports which defaults source is in force, as a second line naming the file hash and mode (`append` or the built-in equivalent). The full configuration precedence is in [Configuration and environment](../reference/configuration.md).

## Who may write

| Flag                 | Default | Effect                                                                                                                                                                                             |
| -------------------- | ------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--allow-node <IDS>` | none    | Repeatable, comma-separated. Node IDs allowed to write the store. The file `.iroh-allowed` in the data directory (one node ID per line) adds more, and this machine's own keys are always allowed. |
| `--open-writes`      | off     | Any peer may write the store. The help text documents this as insecure.                                                                                                                            |

With neither flag, writes from other nodes are not accepted beyond this machine's own keys and the `.iroh-allowed` list.

## The gallery

| Flag                       | Default | Effect                                                                                                                                                                                                                                 |
| -------------------------- | ------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--gallery-dir <DIR>`      | unset   | Serve a program gallery from `<DIR>`: the Iroh registry plus the `/api/gallery/*` routes when `--web` is on. Every bundle file in the directory is verified at startup. The environment variable `ID_GALLERY_DIR` sets the same value. |
| `--gallery-accept-publish` | off     | Accept gallery publishes. Requires `--gallery-dir`. The environment variable `ID_GALLERY_ACCEPT_PUBLISH` sets the same flag.                                                                                                           |

Without a gallery directory, the gallery routes answer 404. Operating the gallery (approval, removal, reinstatement) is in [Gallery, match-audit and walk](../reference/cli-gallery-walk.md).

### Signed registry lists

| Flag                     | Default | Effect                                                                                                                                                                                           |
| ------------------------ | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `--registry-list <PATH>` | none    | Repeatable. Serve a signed registry list (or every list in a directory) read-only under `/api/registry` when `--web` is on (#18467). Argument order sets attribution order; verified at startup. |
| `--registry-key <HEX>`   | none    | Repeatable. Serve only registry lists signed by the given hex registry key. Requires `--registry-list`.                                                                                          |

## Standalone protocol listeners

Serve can expose unpacked multi-platform Roc apps (`app.toml` folders) over standalone HTML, Gopher, Gemini and Telnet listeners alongside the primary Iroh and web surfaces (`crates/id-cli/src/cli/mod.rs` `ServeArgs`, `crates/id-cli/src/commands/serve/protocols.rs`):

| Flag                               | Default  | Effect                                                                                                                                                                                                                          |
| ---------------------------------- | -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--apps-dir <DIR>`                 | `./apps` | Directory containing unpacked multi-platform Roc apps (`app.toml` folders). The environment variable `ID_APPS_DIR` sets the same value.                                                                                         |
| `--html-port <PORT>`               | unset    | Serve standalone zero-WASM semantic HTML apps (`roc-html` via `id-platform-html`) on this port (`0` = OS-assigned ephemeral port), bound to `--bind`. The environment variable `ID_HTML_PORT` sets the same value.              |
| `--gopher-port <PORT>`             | unset    | Serve standalone RFC 1436 Gopher apps (`roc-gopher` via `id-platform-gopher`) on this port (`0` = OS-assigned ephemeral port), bound to `--bind`. The environment variable `ID_GOPHER_PORT` sets the same value.                |
| `--gemini-port <PORT>`             | unset    | Serve standalone TLS 1.2/1.3 Gemini apps (`roc-gemini` via `id-platform-gemini`) on this port (`0` = OS-assigned ephemeral port), bound to `--bind`. The environment variable `ID_GEMINI_PORT` sets the same value.             |
| `--telnet-port <PORT>`             | unset    | Serve standalone RFC 854/1073/1091 Telnet apps (`roc-telnet` via `id-worlds::world_telnet`) on this port (`0` = OS-assigned ephemeral port). The environment variable `ID_TELNET_PORT` sets the same value.                     |
| `--telnet-bind <IP>`               | `--bind` | Bind address override for the standalone Telnet listener. Non-loopback binds are refused under `#13929 Q4` unless `--telnet-allow-encrypted-overlay` is set. The environment variable `ID_TELNET_BIND` sets the same value.     |
| `--telnet-allow-encrypted-overlay` | off      | Explicitly permit non-loopback plaintext Telnet binds and peers when running inside an encrypted overlay tunnel (`#13929 Q4` opt-in override). The environment variable `ID_TELNET_ALLOW_ENCRYPTED_OVERLAY` sets the same flag. |
| `--telnet-line-mode`               | off      | Run the standalone Telnet listener in escape-free NVT line mode (zero `0x1B` bytes). The environment variable `ID_TELNET_LINE_MODE` sets the same flag.                                                                         |
| `--telnet-app <APP>`               | unset    | Initial `roc-telnet` app ID selected for newly connected Telnet sessions. The environment variable `ID_TELNET_APP` sets the same value.                                                                                         |

See [Serve and standalone protocol listeners](../reference/cli-serve.md) for the full CLI reference.

## Server config and ephemeral mode

| Flag                     | Default | Effect                                                                                                                                                                                                                                                                                                                                     |
| ------------------------ | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `--server-config <FILE>` | none    | Load an operator server-config TOML file: provisioned users and groups, create policy, pull policy, budgets, residency and boundaries. A malformed file fails startup and names the parse error. Loading requires `world-state` (legacy alias `world`). The key list is in [Configuration and environment](../reference/configuration.md). |
| `--ephemeral`            | off     | Use an in-memory store. All content is lost when the process exits. No `.iroh-store` on disk is the record for an ephemeral node.                                                                                                                                                                                                          |

An ephemeral node is the right shape for a throwaway test peer and the wrong shape for anything whose files must survive the terminal closing. Nothing about `--ephemeral` is written to the data directory's store, because there is no store.

## Operator server-config and compile-cache environment

Serve reads two compile-cache environment variables outside the flag parser (`ID_APPS_DIR` is bound directly to `--apps-dir` above):

| Variable                           | Effect when set                                                                    |
| ---------------------------------- | ---------------------------------------------------------------------------------- |
| `ID_WORLD_COMPILE_CACHE_DIR`       | Directory for the shared compiled-world cache. Unset or empty disables that cache. |
| `ID_WORLD_COMPILE_CACHE_LRU_BYTES` | Size limit for that cache. An unparsable value falls back to the default of 2 GiB. |

For `--world-mail-command`, serve sets `ID_MAIL_TO`, `ID_MAIL_SUBJECT` and `ID_MAIL_BODY` in the child process environment. Those are outputs of serve, not settings an operator provides.

## File-descriptor headroom (Unix)

Before opening stores or listeners, `id serve` checks the inherited soft
`RLIMIT_NOFILE`. It warns to stderr if a finite limit is below the planning
estimate: **128 baseline FDs plus two per `--world-max-open` when `--world` is
on** (journal and journal lock). For example, 256 open worlds estimate 640
FDs. QUIC sessions share sockets and do not add one FD per session here.
This estimate is not an exact census or a guarantee against exhaustion.

The warning does not prevent startup or change limits. Raise the shell's
`ulimit -n` within its hard limit, or configure the service's systemd
`LimitNOFILE`; reducing `--world-max-open` also reduces the estimate. Infinite
soft limits do not warn; a failed limit probe warns but permits startup.
Non-Unix platforms do not run this check. Idle journal FD pooling is not
implemented by this warning. See the [slice decision and verification oracle](../../../../doc/2026-12-11T11-42-00Z_feature_serve_nofile_warning/2026-12-11T11-42-00Z_feature_serve_nofile_warning.md).

## The serve lock

While serve runs, the data directory holds `.iroh-serve.lock`. Two readers depend on it:

- a second `id serve` in the same data directory cannot take the store while the first holds it;
- the REPL detects the lock at startup and switches to its Remote mode, proxying operations to the running serve instead of opening the store directly. See [The interactive REPL](../reference/repl.md).

The lock file name is `.iroh-serve.lock`, from the constant `SERVE_LOCK` in `id-core` (historical disagreement CLI-5 noted a `serve.rs` module comment spelling it `.id-serve-lock`; `pkgs/id/crates/id-cli/src/commands/serve.rs` now spells it `.iroh-serve.lock`). Deleting a lock file by hand is not normally needed on Unix: the next serve start and the REPL's lock read both probe the recorded PID (and, on Linux when both start times are available, the process start time) and remove a lock whose owner is dead, so an ordinary crash does not require operator cleanup. Non-Unix platforms do not reclaim automatically, and a malformed or copied lock can need manual removal. What to do when a lock outlives its process, including the manual-removal fallback, is in [Troubleshooting](troubleshooting.md).

## Publications on a running serve

Three client commands operate on a live serve and on nothing else: `id publish <WORLD>`, `id unpublish` and `id publications`. They connect with the serve node's own key, fail when no serve is running, and never edit local state. `publish` requires exactly one placement, `--listen <ADDR>` or `--path <PATH>`; giving neither or both is the error `exactly one placement is required: --listen ADDR or --path PATH`. The full treatment is in [serve and publications](../reference/cli-serve.md).

## The hosted edition: what an operator can run today

The hosted edition is a Cloudflare Worker package, `pkgs/id/hosted-worker`, with per-user, tenant-operations, public-plane and plaintext blob-holder Durable Objects (`UserDO`, `TenantOpsDO`, `PublicPlaneDO`, `BlobHolderDO`). It separates local dev/test configuration from production deployment (#27686):

- **Production deployment (`wrangler.deploy.toml` + `.github/workflows/id-hosted-worker-deploy.yml`):** on `main` pushes touching `pkgs/id/hosted-worker/**` or the workflow (and on manual `workflow_dispatch`), the workflow runs `npm test`, deploys `id-hosted-worker` with `wrangler@4 deploy -c wrangler.deploy.toml` when Cloudflare credentials are configured, and smoke-checks fail-closed endpoints at `https://id-hosted-worker.developing-today.workers.dev` (`/v1/objects/smoke` returning `503 front_door_auth_unconfigured` or `401`, and `/v1/internal/migrations/status` returning `503 migration_operator_disabled`).
- **Local dev and tests (`wrangler.toml` + `wrangler.test.toml`):** `wrangler.toml` remains the local dev/test scaffold keeping all three jurisdiction R2 bindings (`us`/`eu`/`fedramp`) required by `test/routing.test.ts`. Locally, the Worker **fails closed**: local workerd does not implement jurisdiction restrictions, so the application Worker returns `503` with `jurisdiction_unavailable` for every fully valid request, by design. See [Troubleshooting](troubleshooting.md).
- **Front-door authentication (#15479):** the bearer credential is resolved through the `FRONT_DOOR_CALLERS` directory to the caller's binding and jurisdiction, and the central tenancy registry (`TENANCY_DB`) must show that binding and its account active; client-supplied context headers (`X-Binding-Id`, `X-Jurisdiction`, and `X-Iroh-Id`) grant nothing on their own. The binding ceremony is native code, in `pkgs/id/src/hosted_binding.rs`. The Worker strips every client-supplied internal header and re-sets them internally from the resolved record before forwarding to the `UserDO` through the jurisdiction-restricted namespace only.
- **Bindings:** `wrangler.deploy.toml` binds Durable Object namespaces `USERS` (`UserDO`), `TENANT_OPS` (`TenantOpsDO`), `PUBLIC_PLANE` (`PublicPlaneDO`) and `BLOB_HOLDERS` (`BlobHolderDO`, migration `v4`, #29536, #29557), D1 registry `TENANCY_DB` (`id-hosted-tenancy`), R2 buckets `BLOBS_US` (`id-hosted-blobs-us`), `WORLD_BLOBS_US` (`id-world-blobs-us`), `BLOBS_EU` (`id-hosted-blobs-eu`, `jurisdiction = "eu"`) and `WORLD_BLOBS_EU` (`id-world-blobs-eu`, `jurisdiction = "eu"`), `[vars]` `REGISTRY_CACHE_TTL_MS = "30000"` (#29625), and both Surface 7 cron triggers (`23 */6 * * *` for the six-hourly publication GC sweep plus holder/meter steps, and `41 * * * *` for hourly `BlobHolderDO` backfill/sweeps and metering rollup #23109, #29651). It intentionally omits `TENANT_WORKERS` (Workers for Platforms, HTTP 403 code 10121) and `BLOBS_FEDRAMP` / `WORLD_BLOBS_FEDRAMP` (R2 fedramp jurisdiction, HTTP 403 code 10003) due to Cloudflare account-entitlement blockers; `src/routing.ts` fails closed when those bindings are absent. Local `wrangler.toml` additionally declares `TENANT_WORKERS`, `BLOBS_FEDRAMP` and `WORLD_BLOBS_FEDRAMP` for local test coverage (with no `[vars]` section). Optional runtime `Env` string and secret bindings read across `src/worker.ts`, `src/user-do.ts`, `src/capabilities.ts` and `src/graph-session.ts` include `USER_CEILING_BYTES`, `USER_REQUEST_CEILING`, `USER_REQUEST_WINDOW_SECONDS`, `BLOB_HOLDER_GC`, `REGISTRY_CACHE_TTL_MS`, `TENANT_WORKER_LIMITS`, `BRIDGE_WAITING_PER_AUTHOR`, `BRIDGE_WAITING_TOTAL`, `BRIDGE_WAITING_MAX_AGE_MS`, `FRONT_DOOR_CALLERS`, `MIGRATION_OPERATOR_TOKEN`, `REBIND_SERVICE_PUBLIC_KEY`, `TENANCY_REGISTRY_WRITE_TOKEN`, `WORLD_CALLER_CONTEXT_SECRET` / `WORLD_CALLER_CONTEXT_ISSUER` / `WORLD_CALLER_CONTEXT_AUDIENCE`, `GRAPH_CALLER_CONTEXT_SECRET` / `GRAPH_CALLER_CONTEXT_ISSUER` / `GRAPH_CALLER_CONTEXT_AUDIENCE`, `PUBLICATION_CAPABILITY_KEY`, `PUBLICATION_CDN_KEY`, `ASSET_CDN_BASE_URL` and `R2_SIGNED_URL_SECRET`.

For a bound user, `UserDO` holds that user's key-value data, blob references and a signed-object bridge store. The routes are in [The hosted Worker API](../reference/hosted-worker.md) and the design is in [The hosted edition](../concepts/hosted.md).

A second package, `pkgs/id/worker-poc`, is a proof of concept that runs one example world in a Worker isolate and proves journal equality against the native wasmtime host. It is not a production path and an operator has no reason to run it outside its own tests.

## The mail Worker

Confirmation mail has one production Worker of its own, separate from the hosted edition above: the Worker named `mail` in `nixos/services/id-mail/worker/`, reached at `https://mail.security.cab` (one of its four declared routes). On the live host, the NixOS module `services.id-mail` wires the primary instance's `--world-mail-command` to `id-cloudflare-mail` with the `worker` transport, so each confirmation message is POSTed to that Worker with the caller token, and the Worker — not the host — delivers it through its send-email binding, in template mode: only the two configured code messages, one recipient at a time, under its rate limits. Its routes, caller grants, configuration, failure shapes and publish/promote deployment are in [The mail Worker API](../reference/mail-worker.md). An operator debugging confirmation mail that never arrives should check, in order: the sink the node was started with (this section and [serve and publications](../reference/cli-serve.md)), the command's transport selection and environment, and then the Worker's response — its JSON error names the refusal, including `401` for a caller-token mismatch and `400` with error `template` when the message no longer matches a configured template.

## Exit behaviour for operators

Serve has no special exit codes of its own. The `id` binary's contract, from [The id command line](../reference/cli.md), is:

| Exit | Meaning                                                                                                                                                                                                         |
| ---- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`  | Success, including `--help` and `--version`.                                                                                                                                                                    |
| `1`  | A handler error. The error chain is printed to stderr as `Error: <message>`. Startup failures (malformed `--server-config`, the `--web-listen` conflict, a build without a required feature) are in this class. |
| `2`  | A command-line parse error: unknown flag, missing required argument, conflicting flags, bad value. Usage is printed to stderr.                                                                                  |

A script that supervises serve should treat exit `1` at startup as a configuration fault to fix, not a transient fault to retry unchanged.

## Canonical living specifications and CI

- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) is the normative specification for declared capability wants and ceilings enforced on hosted `id serve` instances.
- **Host ABI:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host ABI boundary used by worlds hosted through `id serve` and `worker-poc`.
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check and service inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` UTC, plus `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.
