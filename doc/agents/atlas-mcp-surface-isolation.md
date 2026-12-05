# Atlas MCP surface isolation

home/common/mcpx-atlas-surfaces.json is the shared switch and endpoint map for
OpenCode, OpenChamber, OpenClaw, and the T3 Muse provider. Keep enabled false
until issue #17146 has provisioned all four Worker credentials and policies.
The credentials stay in Fleet Secrets; the generated configs contain only
secret references.

## Activation

1. Complete #17146's four Worker credentials and policy entries.
2. Set enabled to true in home/common/mcpx-atlas-surfaces.json.
3. Apply the Home Manager configuration. This creates the four loopback daemons,
   materializes each token into a mode-0600 runtime environment file, and merges
   the managed Muse MCP entry into ~/.config/muse/settings.json.
4. Restart the client services so existing processes pick up their bindings:

    systemctl --user restart opencode openchamber openclaw-gateway t3code

OpenClaw and T3 Muse receive their own endpoint and pinned-endpoint setting in
their process/provider configuration. OpenChamber uses its own OpenCode process
when isolation is on.

## Rollback

1. Set enabled to false and apply Home Manager. The activation removes the
   managed Muse MCP entry, and the T3 seed removes the Muse endpoint it wrote.
2. Stop the four surface daemons and restart the clients:

    systemctl --user stop mcpx-atlas-opencode mcpx-atlas-openchamber \
      mcpx-atlas-openclaw mcpx-atlas-muse
    systemctl --user restart opencode openchamber openclaw-gateway t3code

The shared mcpx.service and its existing Atlas gate remain available throughout
the rollback.
