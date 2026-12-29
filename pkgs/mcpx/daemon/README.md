# mcpx daemon as a systemd user service

`mcpx.service` is a template user unit for running the mcpx daemon persistently
on a systemd host (see `../docs/configuration.md` for what the daemon does).

## Install

```sh
mkdir -p ~/.config/systemd/user
cp pkgs/mcpx/daemon/mcpx.service ~/.config/systemd/user/
# If mcpx is not on the default PATH, edit ExecStart to the full path first:
#   ExecStart=/home/USER/.nix-profile/bin/mcpx daemon
systemctl --user daemon-reload
systemctl --user enable --now mcpx
systemctl --user status mcpx
```

The daemon listens on its unix socket plus HTTP on `127.0.0.1:41001` and owns
every MCP server process; server definitions come from
`~/.config/mcpx/config.json`.

## Verify

```sh
systemctl --user is-active mcpx          # expect: active
curl -s http://127.0.0.1:41001/ | head -c 200
```

## Logs

```sh
journalctl --user -u mcpx -n 50
```

Restart behavior: `Restart=on-failure` with a 5s backoff.

## Scheduled verification & fleet registry

- **Service vs. timer:** `mcpx.service` is a persistent systemd user service (`Restart=on-failure`), not a scheduled timer.
- **Scheduled CI workflows:** `pkgs/mcpx` is tested nightly by [`.github/workflows/mcpx.yml`](../../../.github/workflows/mcpx.yml) (`23 3 * * *` / daily `03:23 UTC` + `workflow_dispatch`, `5–90 min` per-job timeouts) and [`.github/workflows/mcpx-test.yml`](../../../.github/workflows/mcpx-test.yml) (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`, `5–75 min` per-job timeouts).
- **Fleet schedule registry:** Indexed under Surface 4 in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md).
