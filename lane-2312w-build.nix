# TEMP lane 2312-W build harness (removed before merge): build pkgs/desktop-commander
# with the repo-pinned nixpkgs from flake.lock (runner has no NIX_PATH).
let
  flakeLock = builtins.fromJSON (builtins.readFile ./flake.lock);
  resolveInput =
    nodeName: inputName:
    let
      value = flakeLock.nodes.${nodeName}.inputs.${inputName};
    in
    if builtins.isList value then
      builtins.foldl' (current: name: resolveInput current name) "root" value
    else
      value;
  nixpkgsLock = flakeLock.nodes.${resolveInput "root" "nixpkgs-unstable"}.locked;
  nixpkgs = fetchTarball {
    url = "https://github.com/${nixpkgsLock.owner}/${nixpkgsLock.repo}/archive/${nixpkgsLock.rev}.tar.gz";
    sha256 = nixpkgsLock.narHash;
  };
  pkgs = import nixpkgs { config.allowUnfree = true; };
in
pkgs.callPackage ./pkgs/desktop-commander { }
