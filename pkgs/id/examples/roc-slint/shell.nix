# Optional build shell for the software-rendered Slint example. It inherits
# the pinned ID developer tools but adds fontconfig, which Slint's CPU text
# renderer discovers through pkg-config. This does not change the default ID
# package or workspace dependency graph.
let
  idFlake = builtins.getFlake (toString (./../..));
  system = builtins.currentSystem;
  pkgs = idFlake.inputs.nixpkgs.legacyPackages.${system};
in
pkgs.mkShell {
  inputsFrom = [ idFlake.devShells.${system}.default ];
  buildInputs = [ pkgs.fontconfig ];
}
