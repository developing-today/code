{ command, config }:
{
  inherit command;
  args = [ "serve" ];
  env = {
    MCPX_CONFIG = config;
    MCPX_DAEMON_ENDPOINT = "\${MCPX_DAEMON_ENDPOINT}";
    MCPX_SURFACE_BINDING = "muse";
  };
}
