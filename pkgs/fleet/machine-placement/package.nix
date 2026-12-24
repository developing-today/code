{
  lib,
  stdenvNoCC,
  makeWrapper,
  python3,
}:

let
  python = python3.withPackages (ps: [ ps.pyyaml ]);
in
stdenvNoCC.mkDerivation {
  pname = "fleet-machine-placement";
  version = "0.1.0";
  dontUnpack = true;
  nativeBuildInputs = [ makeWrapper ];

  installPhase = ''
    mkdir -p "$out/bin" "$out/lib/fleet-machine-placement" "$out/share/fleet-machine-placement"
    install -m 0444 ${../../../scripts/fleet-machine-placement.py} \
      "$out/lib/fleet-machine-placement/fleet-machine-placement.py"
    install -m 0444 ${../../../scripts/validate-fleet-machine-registry.py} \
      "$out/lib/fleet-machine-placement/validate-fleet-machine-registry.py"
    install -m 0444 ${../../../scripts/fleet-machine-watchdog.py} \
      "$out/lib/fleet-machine-placement/fleet-machine-watchdog.py"
    install -m 0444 ${../../../scripts/fleet_turso.py} \
      "$out/lib/fleet-machine-placement/fleet_turso.py"
    makeWrapper ${python}/bin/python3 "$out/bin/fleet-machine-placement" \
      --add-flags "$out/lib/fleet-machine-placement/fleet-machine-placement.py"
  '';

  meta = {
    description = "Read and select eligible fleet execution machines";
    mainProgram = "fleet-machine-placement";
    platforms = lib.platforms.linux;
  };
}
