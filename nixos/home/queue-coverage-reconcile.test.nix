# Evaluate the same module with deliberately different clients. The runner
# must put the configured home client in PATH and never shadow it with
# bare gh. No broker, network, secrets or production tasks are needed.
let
  module = import ./queue-coverage-reconcile.nix {
    config = {
      services.queue-coverage-reconcile = {
        enable = true;
        fleetPackage = "/fleet";
      };
      home.homeDirectory = "/home/test";
      programs.gh.package = "/gh-fleet";
    };
    lib.mkIf = cond: attrs: if cond then attrs else { };
    pkgs = {
      coreutils = "/coreutils";
      python3 = "/python";
      gh = "/unconfigured-gh";
      writeShellApplication =
        args:
        assert builtins.elem "/gh-fleet" args.runtimeInputs;
        assert !(builtins.elem "/unconfigured-gh" args.runtimeInputs);
        assert builtins.match ".*export GH_PROMPT_DISABLED=1.*" args.text != null;
        "/checked";
    };
  };
in
assert
  module.config.systemd.user.services.queue-coverage-reconcile.Service.ExecStart
  == "/checked/bin/queue-coverage-reconcile";
true
