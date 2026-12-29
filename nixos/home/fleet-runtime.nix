# Laptop Fleet runtime consumption (auto-update system U3, code#14134).
# This NixOS module contributes Home Manager packages, links, and user
# units for amd. All Fleet consumers below use the root flake output;
# U5 owns unattended safe-window updates.
{ inputs, system, ... }:
let
  fleetPackage = inputs.self.packages.${system}.fleet;
  machinePlacementPackage = inputs.self.packages.${system}.fleet-machine-placement;
  placementRecordPackage = inputs.self.packages.${system}.fleet-placement-record;
  queuePlacementEnvironment = {
    FLEET_MACHINE_PLACEMENT_REGISTRY = "/home/user/git/code/doc/fleet-machine-registry.yaml";
    FLEET_MACHINE_PLACEMENT_BIN = "${machinePlacementPackage}/bin/fleet-machine-placement";
    FLEET_MACHINE_ID = "amd-6";
    FLEET_PLACEMENT_POLICY = "/home/user/git/code/doc/2026-11-03T15-10-56Z_design_task-placement-framework-v1/placement-policy.yaml";
    FLEET_PLACEMENT_RECORD_BIN = "${placementRecordPackage}/bin/placement-record";
    FLEET_PLACEMENT_LOG = "/home/user/.local/state/fleet/placement-records.jsonl";
  };
in
{
  home-manager.users.user = {
    # The automatic queue-claim machine gate and its placement recorder are
    # separate tools; pin both from the same flake revision as `fleet`.
    home.packages = [
      fleetPackage
      machinePlacementPackage
      placementRecordPackage
    ];
    imports = [ ./laptop-drift-census.nix ];
    # Shell-launched agents inherit the selector and record sink.
    home.sessionVariables = queuePlacementEnvironment;
    # User services and their child shells need the same machine identity.
    systemd.user.sessionVariables = queuePlacementEnvironment;
    home.file.".local/bin/fleet" = {
      source = "${fleetPackage}/bin/fleet";
      executable = true;
    };
    home.file."tools/fleet" = {
      source = "${fleetPackage}/bin/fleet";
      executable = true;
    };

    # Preserve the existing broker's D1 endpoint and migration hold as
    # declarative drop-ins while changing only its executable source.
    home.file.".config/systemd/user/queue-broker.service.d/d1.conf".text = ''
      [Service]
      Environment=QUEUE_BROKER_TURSO_URL=https://d1-gateway.developing-today.workers.dev/db/fleet-queue
    '';
    home.file.".config/systemd/user/queue-broker.service.d/hold.conf".text = ''
      [Unit]
      ConditionPathExists=!/home/user/d1-move/HOLD-BROKER
    '';

    # The existing Codex template and wrapper remain locally managed. Give
    # only its instances the Codex placement identity, without enabling lanes.
    home.file.".config/systemd/user/codex-fleet-lane@.service.d/placement.conf".text = ''
      [Service]
      ${builtins.concatStringsSep "\n" (
        builtins.map (name: "Environment=${name}=${queuePlacementEnvironment.${name}}") (
          builtins.attrNames queuePlacementEnvironment
        )
      )}
      Environment=FLEET_PLACEMENT_OPTION=aster-codex
    '';

    systemd.user.services = {
      queue-broker = {
        Unit = {
          Description = "Fleet queue broker from the root flake package (U3 #14134)";
          After = [ "network.target" ];
        };
        Service = {
          ExecStart = "${fleetPackage}/bin/fleet serve queue-broker";
          # Every lane's queue read waits on this daemon, and it shares
          # the laptop with lane builds (load 22+, queue reads 8-28s,
          # #13894 cause 2). Under contention it gets nine times a
          # default unit's CPU share, like the pm-stack control plane.
          CPUWeight = 900;
          Restart = "on-failure";
          RestartSec = "5s";
          Environment = [
            "PORT=4801"
            "QUEUE_BROKER_BACKEND=turso"
          ];
        };
        Install.WantedBy = [ "default.target" ];
      };

      # Keep the existing activation policy: the secrets broker unit
      # currently has no Install target and is started explicitly.
      secrets-broker = {
        Unit = {
          Description = "Fleet secrets broker from the root flake package (U3 #14134)";
          After = [ "network.target" ];
        };
        Service = {
          ExecStart = "${fleetPackage}/bin/fleet serve secrets-broker";
          # Same contention protection as the queue broker (#13894).
          CPUWeight = 900;
          Restart = "on-failure";
          RestartSec = "5s";
          Environment = [ "PORT=4800" ];
        };
      };

      fleet-gh-cache = {
        Unit = {
          Description = "Fleet GitHub credential cache daemon (code#10742)";
          After = [ "network-online.target" ];
          Wants = [ "network-online.target" ];
        };
        Service = {
          ExecStart = "${fleetPackage}/bin/fleet gh cache-serve";
          Restart = "on-failure";
          RestartSec = "5s";
        };
        Install.WantedBy = [ "default.target" ];
      };
    };

    services.queue-coverage-reconcile.fleetPackage = fleetPackage;
    services.lane-share-daily.fleetPackage = fleetPackage;
    services.laptop-backups.fleetPackage = fleetPackage;
    services.laptop-drift-census = {
      enable = true;
      inherit fleetPackage;
    };
  };
}
