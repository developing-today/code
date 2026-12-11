# Read-only Muse sandbox plane of the #14134 U1 drift census.
# The deploy generation carries the exact bootstrap pin source used by
# this build, so the probe does not depend on a checkout's mutable ref.
{
  runCommand,
  writeShellApplication,
  python3,
  fleet,
}:
let
  censusRoot = runCommand "sandbox-drift-census-source" { } ''
    mkdir -p $out/scripts/muse
    cp ${../../scripts/muse/bootstrap.sh} $out/scripts/muse/bootstrap.sh
  '';
in
writeShellApplication {
  name = "sandbox-drift-census";
  runtimeInputs = [
    python3
    fleet
  ];
  text = ''
    # Command line: no arguments.
    if (($# != 0)); then
      printf 'Unknown argument: %q\n' "$1" >&2
      printf 'Usage: %s\n' "$0" >&2
      exit 2
    fi

    # Probe the installed seat binaries, which are separate from the
    # packaged Fleet CLI used below to post findings.
    export PATH="/home/hatch/.local/share/muse-bootstrap/bin:/home/hatch/tools/bin:/home/hatch/tools:/home/hatch/.local/bin:$PATH"

    report="$(python3 -I ${../../scripts/drift-census.py} \
      --plane sandbox --root ${censusRoot} --format json)"
    body="$(printf '%s\n' "$report" | \
      python3 -I ${../../scripts/fleet/drift-census-report.py} --report -)"
    if [[ -z "$body" ]]; then
      echo "sandbox drift census converged; no issue comment needed"
      exit 0
    fi

    ${fleet}/bin/fleet gh issue comment 14134 --body "$body"
    echo "sandbox drift census report filed on #14134"
  '';
}
