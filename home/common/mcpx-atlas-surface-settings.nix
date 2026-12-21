{ baseSettings, binding }:
let
  servers = baseSettings.mcpServers;
in
baseSettings
// {
  daemon = baseSettings.daemon // {
    inherit (binding) port;
  };
  mcpServers = servers // {
    atlas = servers.atlas // {
      auth = servers.atlas.auth // {
        token = "\${${binding.token_env}}";
      };
    };
  };
}
