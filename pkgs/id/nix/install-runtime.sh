# shellcheck shell=bash
# Sourced by the Linux ID packages after the separate ci-check profile.
# Match the top-level artifacts of nixpkgs cargoInstallHook, without
# staging another copy of Cargo's deps, build and incremental trees.
runHook preInstall
releaseDir="target/${idCargoTarget:?}/${cargoBuildType:?}"
if [[ ! -d $releaseDir ]]; then
  echo "Missing ID Cargo output directory: $releaseDir" >&2
  exit 1
fi
: "${out:?}"
mkdir -p "$out/bin" "$out/lib"
for artifact in "$releaseDir"/*; do
  [[ -f $artifact && ! -L $artifact ]] || continue
  if [[ $artifact =~ \.(so(\.[0-9.]+)?|a|dylib)$ ]]; then
    cp -- "$artifact" "$out/lib/"
  elif [[ -x $artifact ]]; then
    cp -- "$artifact" "$out/bin/"
  fi
done
rmdir --ignore-fail-on-non-empty "$out/lib" "$out/bin"
if [[ ! -d $out/bin && ! -d $out/lib ]]; then
  echo "No installable ID runtime outputs" >&2
  exit 1
fi
runHook postInstall
