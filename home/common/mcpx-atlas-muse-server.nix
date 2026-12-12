{ command, config }:
{
  inherit command;
  args = [ "serve" ];
  env = {
    MCPX_CONFIG = config;
    MCPX_DAEMON_ENDPOINT = "\${MCPX_DAEMON_ENDPOINT}";
    MCPX_PLUGIN_PINNED_ENDPOINT = "1";
    MCPX_SURFACE_BINDING = "muse";
  };
}
