{
  lib,
  buildEnv,
  playwright-mcp,
}:
# Keep browser software out of mcpx-real-servers: the Chromium closure is
# large, and the regular real-software nightly must remain browser-free.
buildEnv {
  name = "mcpx-real-browser-servers";
  pathsToLink = [ "/bin" ];
  paths = [ playwright-mcp ];
  meta = {
    description = "Nix-pinned Playwright MCP server and matching Chromium for the mcpx browser isolation test";
    license = lib.licenses.mit;
  };
}
