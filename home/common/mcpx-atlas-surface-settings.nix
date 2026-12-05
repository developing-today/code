{ baseSettings, binding }:
let
  servers = baseSettings.mcpServers;
in
baseSettings
// {
  daemon = baseSettings.daemon // { port = binding.port; };
  mcpServers = servers // {
    atlas = servers.atlas // {
      auth = servers.atlas.auth // {
        token = "\${${binding.token_env}}";
      };
    };
  };
}
