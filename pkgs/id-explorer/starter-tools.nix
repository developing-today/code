{
  browser ? false,
  media ? false,
}:
# Only the web compiler tools. Use the same locked nixpkgs and Roc as
# pkgs/id without pulling the Rust, Android and CLI dev shells into a deploy.
let
  lock = builtins.fromJSON (builtins.readFile ../id/flake.lock);
  source = lock.nodes.nixpkgs.locked;
  pkgs = import (builtins.fetchTarball {
    url = "https://codeload.github.com/NixOS/nixpkgs/tar.gz/${source.rev}";
    sha256 = source.narHash;
  }) { };
in
pkgs.mkShell {
  packages = [
    (pkgs.callPackage ../id/nix/roc.nix { })
    pkgs.zig_0_16
    pkgs.binaryen
    pkgs.wasm-tools
    pkgs.nodejs_24
    (
      if media then
        pkgs.python3.withPackages (ps: [
          ps.av
          ps.pillow
        ])
      else
        pkgs.python3
    )
  ]
  ++ pkgs.lib.optional browser pkgs.chromium;
  ID_BROWSER_FONTS =
    if browser then pkgs.makeFontsConf { fontDirectories = [ pkgs.dejavu_fonts ]; } else "";
  # Direct Chromium and Playwright launchers use Fontconfig before any page loads.
  shellHook = pkgs.lib.optionalString browser ''
    export FONTCONFIG_FILE="$ID_BROWSER_FONTS"
  '';
}
