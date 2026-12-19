# The released Roc compiler pinned for ID's tests and guest platform. The
# release archives are fetched directly so pkgs/id does not depend on the root
# flake's Roc input.
{
  lib,
  stdenv,
  fetchurl,
  makeWrapper,
  coreutils,
}:

let
  # Shared with the example build scripts so the executable guard and Nix
  # package cannot silently pin different Roc versions.
  tag = lib.removeSuffix "\n" (builtins.readFile ./roc-version);
  sources = {
    x86_64-linux = {
      asset = "roc-linux_x86_64-${tag}.tar.gz";
      hash = "sha256-QPPkP3YtvxhZcgFzmm9kW63NBe2/nqNTgFxUU6kzbP0=";
    };
    aarch64-linux = {
      asset = "roc-linux_arm64-${tag}.tar.gz";
      hash = "sha256-Y1w4oBKP3HfP5PIl7NLiE+JPBP5l48y6/qXKIOBB0B8=";
    };
  };

  source =
    sources.${stdenv.hostPlatform.system}
      or (throw "no Roc ${tag} binary for ${stdenv.hostPlatform.system}");
in
stdenv.mkDerivation {
  pname = "roc";
  version = tag;

  src = fetchurl {
    url = "https://github.com/roc-lang/nightlies/releases/download/${tag}/${source.asset}";
    inherit (source) hash;
  };

  # A prebuilt binary: there is nothing to configure or compile.
  dontConfigure = true;
  dontBuild = true;
  dontStrip = true;

  nativeBuildInputs = [ makeWrapper ];

  installPhase = ''
    runHook preInstall

    install -Dm755 roc "$out/bin/roc"
    if test -f LICENSE; then
      install -Dm644 LICENSE "$out/share/licenses/roc/LICENSE"
    fi
    install -Dm644 legal_details "$out/share/doc/roc/legal_details"

    runHook postInstall
  '';

  # roc runs cc and coreutils when it links a program, so they go on its PATH.
  postFixup = ''
    wrapProgram "$out/bin/roc" --prefix PATH : ${
      lib.makeBinPath [
        coreutils
        stdenv.cc
      ]
    }
  '';

  passthru = { inherit tag; };

  meta = {
    description = "Official Roc compiler release ${tag}";
    homepage = "https://github.com/roc-lang/roc";
    changelog = "https://github.com/roc-lang/roc/releases/tag/${tag}";
    license = lib.licenses.upl;
    mainProgram = "roc";
    platforms = builtins.attrNames sources;
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
  };
}
