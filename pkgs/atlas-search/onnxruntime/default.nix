# ONNX Runtime prebuilt binary release, pinned to the exact upstream
# version certified for Atlas corpus search and Gate A (code#6765).
#
# Why pinned in-tree: nixpkgs ships an older ONNX Runtime than the
# upstream release under which the Atlas corpus and Gate A fixtures are
# embedded/certified. Drew's ruling (2026-11-08): the service aligns UP
# to the corpus, never the corpus down to nixpkgs.
#
# Why prebuilt release tarballs: microsoft/onnxruntime is public again
# (restored 2026-12-10 after the #12247 outage) and publishes official
# v1.31.1 release tarballs with the exact SONAME symlink chain
# (libonnxruntime.so -> libonnxruntime.so.1 -> libonnxruntime.so.1.31.1),
# libonnxruntime_providers_shared.so, headers, CMake configs, and
# pkg-config metadata. All Nix consumers (pkgs/atlas-search, pkgs/fleet)
# dlopen `${onnxruntime}/lib/libonnxruntime.so` via `ort`'s load-dynamic
# feature, so fetching the official release tarball and patching ELF
# RPATHs with autoPatchelfHook avoids a ~66-minute C++ source build on
# cold CI runners while preserving exact Gate A 1.31.1 compatibility.
#
# To bump versions: update `version` and refresh the three SRI hashes
# from https://github.com/microsoft/onnxruntime/releases/tag/v<version>.
{
  lib,
  stdenv,
  fetchurl,
  autoPatchelfHook,
}:

let
  version = "1.31.1";

  sources = {
    x86_64-linux = {
      url = "https://github.com/microsoft/onnxruntime/releases/download/v${version}/onnxruntime-linux-x64-${version}.tgz";
      hash = "sha256-yEnjah7z4i1P8he50c5KPPW5RnuXVhCROulZrVsWvck=";
    };
    aarch64-linux = {
      url = "https://github.com/microsoft/onnxruntime/releases/download/v${version}/onnxruntime-linux-aarch64-${version}.tgz";
      hash = "sha256-UxdQXi2pm+Zfjid1ujwq/W0pYf14q6G9j1YVn0iCDHg=";
    };
    aarch64-darwin = {
      url = "https://github.com/microsoft/onnxruntime/releases/download/v${version}/onnxruntime-osx-arm64-${version}.tgz";
      hash = "sha256-LhNEoZJu5Q6yWzgVPLaZLDVnUVrvDmd6GlIKF5iJbW8=";
    };
  };

  sourceInfo = sources.${stdenv.hostPlatform.system} or null;
in
stdenv.mkDerivation {
  pname = "onnxruntime";
  inherit version;

  # Avoid an eager eval-time throw on unsupported platforms (e.g.
  # x86_64-darwin under flake-utils.lib.eachDefaultSystem); meta.platforms
  # marks them unsupported cleanly.
  src =
    if sourceInfo != null then
      fetchurl {
        inherit (sourceInfo) url hash;
      }
    else
      null;

  nativeBuildInputs = lib.optionals stdenv.hostPlatform.isLinux [
    autoPatchelfHook
  ];

  buildInputs = lib.optionals stdenv.hostPlatform.isLinux [
    stdenv.cc.cc.lib
  ];

  strictDeps = true;
  dontConfigure = true;
  dontBuild = true;
  dontStrip = true;

  installPhase = ''
    runHook preInstall

    mkdir -p "$out/include" "$out/lib"
    cp -a include/. "$out/include/"
    cp -a lib/. "$out/lib/"
    rm -rf "$out"/lib/*.dSYM

    if [ -f "$out/lib/pkgconfig/libonnxruntime.pc" ]; then
      substituteInPlace "$out/lib/pkgconfig/libonnxruntime.pc" \
        --replace-quiet 'prefix=/usr/local' "prefix=$out" \
        --replace-quiet 'libdir=''${prefix}/lib64' 'libdir=''${prefix}/lib' \
        --replace-quiet 'includedir=''${prefix}/include/onnxruntime' 'includedir=''${prefix}/include'
    fi

    runHook postInstall
  '';

  meta = {
    description = "Cross-platform, high performance scoring engine for ML models (official prebuilt release)";
    homepage = "https://github.com/microsoft/onnxruntime";
    changelog = "https://github.com/microsoft/onnxruntime/releases/tag/v${version}";
    platforms = builtins.attrNames sources;
    license = lib.licenses.mit;
  };
}
