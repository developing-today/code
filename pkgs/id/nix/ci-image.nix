# Build via .github/workflows/container-images.yml from the ID flake's locked
# inputs. No project source, credentials or developer caches enter the image.
{ inputs }:
let
  pkgs = import inputs.nixpkgs {
    system = "x86_64-linux";
    overlays = [ (import inputs.rust-overlay) ];
  };
  inherit (pkgs) dockerTools;
  inherit (import ../nix-common.nix { inherit pkgs; }) rustToolchain rocCompiler;
  python = pkgs.python312.withPackages (ps: [
    ps.jsonschema
    ps.pyyaml
  ]);
  tools = pkgs.buildEnv {
    name = "id-ci-tools";
    pathsToLink = [ "/bin" ];
    paths = with pkgs; [
      bash
      coreutils
      diffutils
      file
      findutils
      gawk
      gitMinimal
      gnugrep
      gnused
      gnutar
      gzip
      jq
      just
      ripgrep
      unzip
      zstd
      curl
      openssl
      nix
      cmake
      gnumake
      pkg-config
      stdenv.cc
      lld
      mold
      rustToolchain
      cargo-nextest
      zig_0_16
      rocCompiler
      binaryen
      wasm-tools
      bun
      nodejs_24
      playwright-test
      prettier
      python
    ];
  };
in
dockerTools.buildLayeredImage {
  name = "id-ci";
  tag = "candidate";
  includeNixDB = true;
  contents = [
    tools
    dockerTools.usrBinEnv
    dockerTools.caCertificates
    (dockerTools.fakeNss.override {
      extraPasswdLines = [ "ci:x:1000:1000:CI:/tmp:/bin/bash" ];
      extraGroupLines = [ "ci:!:1000:" ];
    })
  ];
  extraCommands = ''
    mkdir -p tmp work etc/nix
    chmod 1777 tmp work
    ln -sf ${pkgs.bash}/bin/bash bin/sh
    printf '%s\n' 'experimental-features = nix-command flakes' > etc/nix/nix.conf
  '';
  fakeRootCommands = ''
    chown -R 1000:1000 ./nix
  '';
  config = {
    User = "1000:1000";
    WorkingDir = "/work";
    Cmd = [ "/bin/bash" ];
    Env = [
      "HOME=/tmp"
      "PATH=/bin:/usr/bin"
      "SSL_CERT_FILE=${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt"
      "OPENSSL_LIB_DIR=${pkgs.openssl.out}/lib"
      "OPENSSL_INCLUDE_DIR=${pkgs.openssl.dev}/include"
      "PKG_CONFIG_PATH=${pkgs.openssl.dev}/lib/pkgconfig"
      # Match the ID dev shell so headless browsers lay out real text.
      "FONTCONFIG_FILE=${pkgs.makeFontsConf { fontDirectories = [ pkgs.dejavu_fonts ]; }}"
      "FONTCONFIG_PATH=${pkgs.fontconfig}/etc/fonts"
      "TZDIR=${pkgs.tzdata}/share/zoneinfo"
      "PYTHONTZPATH=${pkgs.tzdata}/share/zoneinfo"
      "NODE_PATH=${pkgs.playwright-test}/lib/node_modules"
      "PLAYWRIGHT_BROWSERS_PATH=${pkgs.playwright-driver.browsers}"
      "PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1"
    ];
  };
}
