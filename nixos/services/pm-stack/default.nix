# PM stack (Drew, 2026-10-27: "make nixos switch deploy all these
# components like everything else. enable projector and all the other
# features."; Drew, 2026-10-30: "make pm stack build run with nixos
# switch" — pm-dispatch, pm-tunnel, and the Kaneo stack join the module
# below, so one switch deploys the whole pm stack.)
#
# The project-management components for this host, declared as
# home-manager user services so `nixos-rebuild switch` deploys them like
# everything else on this machine — replacing the hand-written units
# that used to live in ~/.config/systemd/user (pm-aggregator,
# pm-projector, pm-git-sync, quota-gatherer, and — until the 2026-10-30
# extension — pm-dispatch and pm-tunnel; the pre-NixOS files are kept
# beside this history in git, and home-manager renames any same-named
# hand file to *.backup on the first switch that lands this module).
# The fleet-feed collector joins 2026-11-01 (code#3363): it moved from
# the sandbox to this host on 2026-10-31 as hand-written units and is
# folded in below like the rest.
# The Kaneo docker stack had no hand unit at all: it only ran when
# someone ran pm-stack/deploy.sh by hand, and stayed down otherwise.
#
# Code source (2026-11-10, code#8171 — Drew: "each thing should be
# built from code into a nix app"): the projector, aggregator,
# dispatch, and git-sync are Nix packages built from this repo
# (pkgs/pm-projector, pkgs/pm-aggregator, pkgs/pm-dispatch,
# pkgs/pm-git-sync) and the units below run their store wrappers.
# Code updates deploy by merge -> nixos-rebuild switch, like
# everything else on this machine. The checkout-run model this
# replaces (units `bun run`ning straight out of ~/git/code, pm-git-sync
# restarting services when a subtree pull landed, dependency steps
# improvised at deploy time) is retired: it is what left pm-projector
# crash-looping on a missing node_modules when a restart landed
# without an install (#8171). pm-git-sync remains, but only as clone
# hygiene — it keeps the primary checkout on a clean, current main
# for the tooling that still works in the tree, and for the one unit
# that stays checkout-coupled by design (fleet-feed-collector, below).
#
# Runtime state + secrets stay on the machine, never in this repo:
# ~/.local/state/pm-aggregator/.env and ~/.local/state/pm-projector/.env
# (mode 600, rendered from the pm-stack SOPS file; they carry the
# PM_AGG_*_FILE paths, Kaneo/Grist credentials, and the GitHub App
# credentials BY NAME, exactly as the hand units consumed them).
# pm-dispatch's env files are external the same way:
# ~/pm-stack/dispatch/.env (rendered by pm-stack/dispatch/install.sh
# from the same SOPS file — it carries the GitHub App material and the
# queue broker URL; the queue itself is the Turso-backed fleet queue
# broker, reached with the token in ~/.config/queue-broker/token) and
# ~/secrets/dispatch.env
# (operator-only secrets that are not in SOPS: DISPATCH_API_TOKEN). install.sh remains the env
# renderer and the fallback installer; this module owns the unit
# lifecycle.
#
# The Kaneo stack is the exception to the checkout model: pm-kaneo
# runs deploy.sh from the ~/pm-stack deployment dir, because the
# rendered .env, the compose project, and the pm-stack_postgres_data
# volume live there. deploy.sh also renders ~/pm-stack/tunnel.token,
# which pm-tunnel consumes via cloudflared's --token-file flag
# (#8933: the token never enters the tunnel's ExecStart argv; the
# older tunnel.env rendering is kept for rollback only). (The tunnel's ingress is managed in
# Cloudflare: kaneo.security.cab -> http://localhost:5173 and
# dispatch.security.cab -> http://localhost:4879.)
#
# CF-8 (code#14948, 2026-11-25): the beside-products joined the tunnel
# tier at their canonical names — pad.security.cab ->
# http://localhost:7777, grist.security.cab -> http://localhost:8484,
# ready-for-agent.security.cab -> http://localhost:6056 (the pm-apps
# module's ports; their stores did not move — #6816/#3142 own those).
# All four beside-product names sit behind one Cloudflare Access
# application, "PM beside-products" (the beside-products name class,
# per the #14107 design's D4 ruling: one application per name class),
# with the same identity providers and owner allow policy as the
# "PM stack" application; each app's own login stays as the second
# door. Tunnel configuration version 6 carries the three new ingress
# rules; the proxied CNAMEs point at the amd-6-pm-stack tunnel like
# the names above.
#
# The projector is ENABLED: the aggregator's environment pins
# PM_PROJECTOR_URL to the local projector service (the env file said
# "off" from the install.sh era, when no projector had ever been
# deployed; aggregator/install.sh no longer renders it off either).
# A 15-minute reconcile timer keeps the projection fresh from the
# GitHub API (the projector's webhook intake needs a public route,
# which this stack deliberately does not have; reconcile is its
# designed self-heal path).
#
# NO PATTERN KILLS -- Drew's rule, 2026-11-11 (code#8777). These
# services are only ever reset by a port-handover/takeover (the
# switch's designed path) or by an explicit, named systemctl action
# from an identified actor. Never pkill/killall on bun, server.ts, a
# service name, or a port: pm-aggregator and pm-dispatch share the
# identical command line `bun run src/server.ts`, so one pattern
# kill takes both down in the same second -- which is exactly what
# happened at 2026-11-11T22:01:09Z, when an actor no record could
# identify sent both units SIGTERM and the decisions page went dark
# mid-use. To make a repeat a matter of record, the aggregator and
# dispatch ExecStarts run under pkgs/sigterm-witness: a transparent
# wrapper whose SA_SIGINFO handler logs the sender (pid, uid,
# comm, parent pid, cmdline where capturable) of every signal
# delivered to the wrapper itself; a signal addressed directly to
# the child's pid is recorded as a child-killed event without
# sender details (the documented limit in sigterm-witness.c). The
# handler logs to
# sigterm-witness.log in the service's state dir, then forwards the
# signal and re-raises the child's death unchanged. The laptop has
# no auditd; the witness is the attribution of record until a
# declarative auditd lands (tracked on code#8777).
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.pm-stack;
  bun = "${pkgs.bun}/bin/bun";
  cloudflared = "${pkgs.cloudflared}/bin/cloudflared";
  docker = "/run/current-system/sw/bin/docker";
  home = "/home/${cfg.user}";
  repo = "${home}/git/code";
  aggState = "${home}/.local/state/pm-aggregator";
  disState = "${home}/.local/state/pm-dispatch";
  projState = "${home}/.local/state/pm-projector";
  stackDir = "${home}/pm-stack";

  pmProjector = pkgs.callPackage ../../../pkgs/pm-projector/package.nix { };
  pmAggregator = pkgs.callPackage ../../../pkgs/pm-aggregator/package.nix { };
  pmDispatch = pkgs.callPackage ../../../pkgs/pm-dispatch/package.nix { };
  pmGitSync = pkgs.callPackage ../../../pkgs/pm-git-sync/package.nix { };
  sigtermWitness = pkgs.callPackage ../../../pkgs/sigterm-witness/package.nix { };

  projectorReconcile =
    mode:
    pkgs.writeShellScript "pm-projector-reconcile-${mode}" ''
      # PM_PROJECTOR_API_TOKEN arrives via the unit's EnvironmentFile.
      exec ${pkgs.curl}/bin/curl -fsS -X POST \
        -H "Authorization: Bearer $PM_PROJECTOR_API_TOKEN" \
        "http://127.0.0.1:${toString cfg.projectorPort}/reconcile?mode=${mode}"
    '';

  # The port cloudflared serves its metrics + /ready endpoint on
  # (loopback only). The watchdog below reads /ready from it (#6992).
  tunnelMetricsPort = 20242;

  waitForTailnet = pkgs.writeShellScript "pm-wait-for-tailnet" ''
    # pm-dispatch binds the tailnet address (DISPATCH_HOSTS); at boot
    # that address does not exist until tailscaled assigns it, and the
    # server dies EADDRNOTAVAIL (#6992). Wait for tailscale0 to carry
    # an IPv4 address instead of crash-looping on Restart=. On timeout
    # start anyway: the loopback bind (what the tunnel uses) does not
    # need the tailnet, and Restart=on-failure stays the backstop.
    for i in $(seq 1 90); do
      if ${pkgs.iproute2}/bin/ip -4 addr show tailscale0 2>/dev/null | grep -q 'inet '; then
        exit 0
      fi
      sleep 2
    done
    echo "pm-wait-for-tailnet: tailscale0 has no IPv4 address after 180s; starting anyway" >&2
  '';

  waitForDns = pkgs.writeShellScript "pm-wait-for-dns" ''
    # cloudflared discovers the edge through DNS at start; when the
    # local stub resolver is not ready yet it cannot register and the
    # edge answers 502 for every ingress (#6992). Wait until the edge
    # hostname resolves. On timeout start anyway (cloudflared keeps
    # retrying internally; the watchdog below covers the rest).
    for i in $(seq 1 90); do
      if ${pkgs.glibc.getent}/bin/getent hosts region1.v2.argotunnel.com >/dev/null 2>&1; then
        exit 0
      fi
      sleep 2
    done
    echo "pm-wait-for-dns: region1.v2.argotunnel.com unresolvable after 180s; starting anyway" >&2
  '';

  # The origin socket units the watchdog repairs when they enter the
  # failed state (#17145): only the ones this host actually enables,
  # mirroring the WantedBy gates on systemd.user.sockets below.
  originSockets =
    lib.optional cfg.projectorSocketActivation "pm-projector.socket"
    ++ lib.optionals cfg.aggregatorSocketActivation [
      "pm-aggregator.socket"
      "pm-aggregator-freshness.socket"
    ]
    ++ lib.optional cfg.dispatchSocketActivation "pm-dispatch.socket";

  # The watchdog script and its rationale live in
  # pm-tunnel-watchdog.sh (#6992 /ready signal, #18494 end-to-end
  # signal); pm-tunnel-watchdog.test.sh exercises it with stubs.
  tunnelWatchdog = pkgs.writeShellScript "pm-tunnel-watchdog" (
    lib.replaceStrings
      [ "@curl@" "@systemctl@" "@readyUrl@" "@edgeUrl@" "@edgeCurlConfig@" "@originSockets@" ]
      [
        "${pkgs.curl}/bin/curl"
        "/run/current-system/sw/bin/systemctl"
        "http://127.0.0.1:${toString tunnelMetricsPort}/ready"
        cfg.tunnelWatchdogEdgeUrl
        cfg.tunnelWatchdogEdgeCurlConfig
        (lib.concatStringsSep " " originSockets)
      ]
      (builtins.readFile ./pm-tunnel-watchdog.sh)
  );
in
{
  options.services.pm-stack = {
    enable = lib.mkEnableOption "the PM stack (aggregator, projector, dispatch, tunnel, Kaneo, fleet-feed collector) as NixOS-managed user services";

    user = lib.mkOption {
      type = lib.types.str;
      default = "user";
      description = "The user whose home-manager session runs the PM stack services.";
    };

    projectorPort = lib.mkOption {
      type = lib.types.port;
      default = 7801;
      description = "Port the pm-projector listens on (loopback only).";
    };

    coreProjectorPort = lib.mkOption {
      type = lib.types.port;
      default = 7802;
      description = "Private loopback port for the embedded pm-aggregator projector listener.";
    };

    projectorBackendPort = lib.mkOption {
      type = lib.types.port;
      default = 17801;
      description = "Private loopback port for pm-projector behind its socket-activated proxy.";
    };

    projectorSocketActivation = lib.mkEnableOption "the pm-projector socket-proxy listener";

    aggregatorPort = lib.mkOption {
      type = lib.types.port;
      default = 4870;
      description = "Port the pm-aggregator listens on (its PM_AGG_PORT default; the deployed state .env may override it — the #1822 socket unit mirrors this value, so keep the two in step).";
    };

    aggregatorBackendPort = lib.mkOption {
      type = lib.types.port;
      default = 14870;
      description = "Private loopback port for pm-aggregator behind its socket-activated proxy.";
    };

    aggregatorFreshnessBackendPort = lib.mkOption {
      type = lib.types.port;
      default = 14871;
      description = "Private loopback port for the pm-aggregator freshness publisher listener behind its socket-activated proxy.";
    };

    aggregatorSocketActivation = lib.mkEnableOption "the pm-aggregator socket-proxy listeners";

    # M4 (#15827): leave only the aggregator service unit out of Home
    # Manager after the deploy generation takes ownership; its sockets
    # and proxies remain managed here.
    aggregatorDeployManaged = lib.mkEnableOption "pm-aggregator user service managed by the deploy target";

    dispatchPort = lib.mkOption {
      type = lib.types.port;
      default = 4879;
      description = "Port pm-dispatch listens on (its DISPATCH_PORT default; the deployed env files may override it — the #1822 socket unit mirrors this value, so keep the two in step).";
    };

    dispatchBackendPort = lib.mkOption {
      type = lib.types.port;
      default = 14879;
      description = "Private loopback port for pm-dispatch behind its socket-activated proxy.";
    };

    dispatchSocketActivation = lib.mkEnableOption "the pm-dispatch socket-proxy listeners";

    tunnelWatchdogEdgeUrl = lib.mkOption {
      type = lib.types.str;
      default = "https://queue-broker.security.cab/healthz";
      description = ''
        Public URL the pm-tunnel watchdog requests end to end through the
        tunnel, alongside cloudflared's local /ready (#18494). Only a 2xx
        counts as a pass. An empty string disables the end-to-end check.
      '';
    };

    tunnelWatchdogEdgeCurlConfig = lib.mkOption {
      type = lib.types.str;
      default = "${home}/.config/pm-tunnel-watchdog/edge.curlrc";
      defaultText = lib.literalExpression ''"/home/''${cfg.user}/.config/pm-tunnel-watchdog/edge.curlrc"'';
      description = ''
        curl config file (read with -K) carrying the Cloudflare Access
        service-token headers for the end-to-end check. Rendered by the
        operator outside the Nix store. If an edge URL is configured but
        this file is absent or unreadable, the watchdog treats the probe
        as failed rather than trusting /ready alone.
      '';
    };

    tailnetAddress = lib.mkOption {
      type = lib.types.str;
      default = "100.99.113.103";
      description = "The host's tailnet address; the aggregator and dispatch bind it alongside loopback (via their env files today), so their #1822 socket units listen on it too. Mirrors services.pm-apps.tailnetAddress.";
    };
  };

  config = lib.mkIf cfg.enable {
    # U2 (#18338): converge the full laptop to reviewed main once daily,
    # after the 01:23 America/Chicago flake-input update. The shared
    # agent-rebuild-switch service resolves one main revision and applies
    # the same time/session, build, dry-activation, and health gates to
    # timer and manual starts. Persistent catch-up is safe because the
    # service defers outside the 04:00–06:00 maintenance window.
    systemd.timers.pm-stack-follow-main = lib.mkIf (config.networking.hostName == "amd") {
      description = "Gated daily NixOS rebuild from reviewed main";
      wantedBy = [ "timers.target" ];
      timerConfig = {
        OnBootSec = "15min";
        OnCalendar = "*-*-* 05:00:00";
        AccuracySec = "1min";
        RandomizedDelaySec = "5min";
        Persistent = true;
        Unit = "agent-rebuild-switch.service";
      };
    };

    home-manager.users.${cfg.user} = {
      systemd.user.services = {
        pm-projector = {
          Unit = {
            Description = "PM projector + link registry — GitHub projection for the aggregator (NixOS; packaged, pkgs/pm-projector)";
            After = [ "network-online.target" ];
          };
          Service = {
            Type = "simple";
            # The DB is pinned by DATABASE_URL in the env file; the
            # state dir as cwd also keeps the code's cwd-relative
            # fallback (file:data/projector.db) out of any checkout.
            WorkingDirectory = projState;
            # Bun 1.4.4 cannot adopt a systemd-passed listener. Preserve
            # the direct public bind until the socket is explicitly
            # enabled; the socket and backend port switch together (#1822).
            ExecStart = "${pkgs.coreutils}/bin/env PORT=${
              toString (if cfg.projectorSocketActivation then cfg.projectorBackendPort else cfg.projectorPort)
            } ${pmProjector}/bin/pm-projector";
            EnvironmentFile = "${projState}/.env";
            Environment = [ "PM_AGG_FRESHNESS_URL=http://127.0.0.1:4871/publish" ];
            Restart = "on-failure";
            RestartSec = 5;
          };
          Install.WantedBy = [ "default.target" ];
        };

        pm-aggregator = lib.mkIf (!cfg.aggregatorDeployManaged) {
          Unit = {
            Description = "PM aggregator — board / roadmap / quota / needs-you (NixOS; packaged, pkgs/pm-aggregator)";
            After = [ "pm-projector.service" ];
            Wants = [ "pm-projector.service" ];
          };
          Service = {
            Type = "simple";
            # The management plane has to answer while the fleet is
            # compiling (load average 75 on 16 cores, 2026-11-22): under
            # contention this unit gets nine times a default unit's share.
            CPUWeight = 900;
            # Every state file is env-pinned below or in the .env
            # file; the state dir as cwd makes any unpinned cwd
            # default in the config land in state too, never in a
            # checkout or the (read-only) store.
            WorkingDirectory = aggState;
            # Runs under the sigterm witness (code#8777): every
            # signal delivered to this service is attributed in
            # ${aggState}/sigterm-witness.log before it is
            # forwarded to the app.
            # Refresh the collector's local OpenCode password when possible;
            # a missing/failing helper must not take the board offline.
            ExecStartPre = "-${home}/.local/bin/fleet-feed-oc-password.sh";
            # Bun 1.4.4 cannot adopt a systemd-passed listener.
            # Preserve the direct public binds until the socket is
            # explicitly enabled; with aggregatorSocketActivation the
            # env wrapper pins the app to the private loopback backend
            # ports and the sockets + socket-proxyd own the public
            # addresses (#1822, same pattern as the projector). The
            # wrapper is needed because PM_AGG_HOSTS/PM_AGG_PORT also
            # live in the state .env (EnvironmentFile), which must not
            # win over the backend pin.
            # EnvironmentFile takes precedence over Environment in the unit,
            # so pin the managed projector URL again in the launched process.
            # This is the managed service's source of truth; standalone runs
            # still use PM_PROJECTOR_URL as their config fallback.
            ExecStart =
              "${sigtermWitness}/bin/sigterm-witness --log ${aggState}/sigterm-witness.log "
              + "${pkgs.coreutils}/bin/env PM_PROJECTOR_URL=http://127.0.0.1:${toString cfg.projectorPort} "
              + (lib.optionalString cfg.aggregatorSocketActivation "PM_AGG_HOSTS=127.0.0.1 PM_AGG_PORT=${toString cfg.aggregatorBackendPort} PM_AGG_FRESHNESS_PORT=${toString cfg.aggregatorFreshnessBackendPort} ")
              + "${pmAggregator}/bin/pm-aggregator";
            # Type=simple becomes active before pm-aggregator binds its
            # private listener. The public socket stays open across a
            # restart, so keep the proxy's After dependency pending until
            # the backend accepts; otherwise its first cold connection is
            # reset by socket-proxyd (observed on #10383).
            ExecStartPost = lib.optional cfg.aggregatorSocketActivation "${pkgs.bash}/bin/bash ${./pm-aggregator-backend-ready.sh} ${toString cfg.aggregatorBackendPort} 30";
            # The in-process quota job also needs the optional Antigravity
            # credential file previously loaded by quota-gatherer.service.
            EnvironmentFile = [
              "${aggState}/.env"
              "-%h/.local/state/opencode/mistral-api-key.env"
            ];
            # The projector is a deployed service of this stack — never
            # render it off (see the header note). The coverage snapshot
            # is runtime state: keep it in the state dir, not the
            # checkout — written into the working tree it dirtied the
            # primary clone and failed pm-git-sync on every cycle
            # (2026-11-01; the aggregator's config already supports
            # PM_AGG_COVERAGE_SNAPSHOT_FILE for exactly this).
            Environment = [
              "PM_PROJECTOR_URL=http://127.0.0.1:${toString cfg.projectorPort}"
              # #8570: read the same local projection database in-process;
              # leave PM_PROJECTOR_URL as the fallback for standalone runs.
              "PM_CORE_PROJECTOR_PORT=${toString cfg.coreProjectorPort}"
              "PM_CORE_PROJECTOR_DATABASE_URL=file:${projState}/projector.db"
              # The Kaneo projects registry used to be reached through
              # the checkout working directory (../kaneo-projects.json
              # from pm-stack/aggregator); the package bundles the
              # file, and this pins the reader at the bundled copy.
              "PM_KANEO_PROJECTS_FILE=${pmAggregator}/libexec/pm-aggregator/kaneo-projects.json"
              "PM_AGG_COVERAGE_SNAPSHOT_FILE=${aggState}/coverage-snapshot.json"
              # Roadmap annotations (#1284) are runtime state too: the
              # first annotation would otherwise create
              # roadmap-annotations.json inside this checkout and block
              # pm-git-sync the same way (Codex P1 on PR #4054).
              "PM_AGG_ROADMAP_ANNOTATIONS_FILE=${aggState}/roadmap-annotations.json"
              # The event log and saved views are runtime state too
              # (2026-11-03, code#4906): events.json was still written
              # into the checkout, where a repo-keeper snapshot of it
              # onto main blocked every fast-forward of the primary.
              # Declared here like the two paths above; the same two
              # vars were also added to the state .env so the deployed
              # (pre-switch) unit resolves them identically.
              "PM_AGG_EVENTS_FILE=${aggState}/events.json"
              "PM_AGG_VIEWS_FILE=${aggState}/views.json"
              # Freshness notices are a separate bounded store; the
              # publisher listener binds only to loopback on this port.
              "PM_AGG_FRESHNESS_FILE=${aggState}/freshness.json"
              "PM_AGG_FRESHNESS_PORT=4871"
              # The activity-ingestion store (#3321) is runtime state
              # too: left at its cwd default its first persisted
              # delivery created activity-ingestion.json inside this
              # checkout (Codex P1 on PR #5141, same failure class as
              # code#4906 above).
              "PM_AGG_ACTIVITY_FILE=${aggState}/activity-ingestion.json"
              # #6815: the four aggregator stores that used to live only
              # in this state dir (actions, activity-ingestion, usage
              # snapshots, aa-last-good) are canonical in Turso
              # fleet-platform. The local files stay as a rebuildable cache
              # (see pm-stack/aggregator/README.md, "Store backend");
              # switching this back to "file" is the rollback.
              "PM_AGG_STORE_BACKEND=turso"
              "PM_AGG_STORE_WRITER=pm-aggregator.service"
              # DNS publication (#14968): D1 identifiers for the DNS snapshot publisher
              "CLOUDFLARE_ACCOUNT_ID=234b866b99ce2b142d7963d8d139cbfa"
              "PM_AGG_D1_DATABASE_ID=57d15925-b0b8-4466-a92c-c200a6af4c45"
              # #8570: preserve the old quota-gatherer service's state paths
              # when its main() runs inside pm-aggregator.
              "QUOTA_CURRENT_PATH=${aggState}/quota-current.json"
              "QUOTA_HEARTBEAT_PATH=${aggState}/quota-gatherer-heartbeat.json"
              "QUOTA_GATHERER_STATE_PATH=${aggState}/quota-gatherer-state.json"
              "QUOTA_SNAPSHOTS_DIR=${aggState}/snapshots"
              "POOL_STATE_PATH=${home}/.local/state/opencode-claimant/pool-state.json"
              # #8570: preserve the collector's source paths and runtime
              # credentials when it runs inside pm-aggregator rather than its
              # former oneshot unit.
              "QUOTA_VIEW_PATH=${home}/hatch-personal/workspace/goals/stewardship-commission-recurring-review-and-dispatch/hidden_files/visibility/quota-view.md"
              "QUOTA_REGISTRY_PATH=${home}/hatch-personal/workspace/goals/keep-the-four-repos-healthy/hidden_files/provider-quota-registry.md"
              "ORCHESTRATION_PATH=${home}/hatch-personal/workspace/goals/keep-the-four-repos-healthy/hidden_files/orchestration.json"
              "DNS_REGISTER_PATH=${home}/hatch-personal/workspace/goals/stand-up-lab-cluster-talm-talos-cozystack-postgres-rustfs/files/dns-domain-register.md"
              "AA_OPENCODE_CONFIG_PATH=${home}/git/code/.opencode/opencode.jsonc"
              "CHARGE_CANDIDATES_PATH=${home}/hatch-personal/workspace/goals/keep-the-four-repos-healthy/hidden_files/charges-candidates.json"
              "CHARGES_SURFACED_STATE_PATH=${home}/hatch-personal/workspace/goals/keep-the-four-repos-healthy/hidden_files/charges-surfaced-state.json"
              "CLAUDE_LAUNCH_RECORDS_PATH=${home}/hatch-personal/workspace/goals/keep-the-four-repos-healthy/hidden_files/claude-launch-records.jsonl"
              "USAGE_SNAPSHOT_OUTBOX_PATH=${aggState}/usage-snapshot-outbox.jsonl"
              "SANDBOX_OPENCODE_URL=http://127.0.0.1:13420"
              "OPENCODE_SERVER_URL=http://127.0.0.1:13420"
              "OPENCODE_SESSION_SOURCE=opencode-laptop"
              "OPENCODE_SERVER_PASSWORD_FILE=${aggState}/opencode-server-password"
              "PM_AGG_FRESHNESS_URL=http://127.0.0.1:4871/publish"
              "BWS_BIN=/run/current-system/sw/bin/bws"
              "BWS_ACCESS_TOKEN_FILE=${home}/.config/bws/access-token"
              # The digest archive (#1278) is runtime state too: one
              # JSON per day, rendered verbatim by /digest?date=<date>.
              "PM_AGG_DIGESTS_DIR=${aggState}/digests"
            ];
            Restart = "always"; # #8777: SIGTERM reads as a clean exit, so on-failure never self-healed the 2026-11-11 mid-session kill; always + RestartSec is the self-heal the live drop-ins carry until they retire
            RestartSec = 5;
          };
          Install.WantedBy = [ "default.target" ];
        };

        design-register-audit = {
          Unit = {
            Description = "Read-only design-register audit (#8986, slice 5)";
            After = [
              "network-online.target"
              "pm-aggregator.service"
            ];
          };
          Service = {
            Type = "oneshot";
            TimeoutStartSec = 20 * 60;
            WorkingDirectory = aggState;
            # The projector App is read-only for repository issues; the
            # CLI only uses its installation token for GET requests. If
            # credentials are unavailable, the audit writes an incomplete
            # report and exits nonzero rather than claiming a clean run.
            EnvironmentFile = "-${projState}/.env";
            UMask = "0077";
            ExecStart = "${pkgs.bun}/bin/bun run ${pmAggregator}/libexec/pm-aggregator/scripts/design-register-audit.ts --feed ${aggState}/fleet-feed.json --repo-root ${home}/git/code --out-dir ${aggState}/design-register-audits";
          };
        };

        pm-dispatch = {
          Unit = {
            Description = "pm-dispatch — authenticated intake: launch/track OpenCode sessions + queue intake (NixOS; packaged, pkgs/pm-dispatch)";
            After = [
              "network-online.target"
              "tailscaled.service"
            ];
            Wants = [ "network-online.target" ];
          };
          Service = {
            Type = "simple";
            # The management plane has to answer while the fleet is
            # compiling (load average 75 on 16 cores, 2026-11-22): under
            # contention this unit gets nine times a default unit's share.
            CPUWeight = 900;
            # The app has no cwd-relative access of its own (its
            # paths come from the env files below); the deployment
            # dir stays as cwd because that is where its rendered
            # .env lives and where an operator expects to find it.
            WorkingDirectory = "${stackDir}/dispatch";
            # Wait for the tailnet bind address to exist (#6992); the
            # 180s wait needs room beyond the 90s default start limit.
            TimeoutStartSec = 300;
            ExecStartPre = "${waitForTailnet}";
            # Runs under the sigterm witness (code#8777): every
            # signal delivered to this service is attributed in
            # ${disState}/sigterm-witness.log before it is
            # forwarded to the app. StateDirectory creates disState
            # (the witness log's home); the app keeps no state
            # there itself.
            StateDirectory = "pm-dispatch";
            # Bun 1.4.4 cannot adopt a systemd-passed listener.
            # Preserve the direct public binds until the socket is
            # explicitly enabled; with dispatchSocketActivation the
            # env wrapper pins the app to the private loopback backend
            # port and the socket + socket-proxyd own the public
            # addresses (#1822, same pattern as the aggregator). The
            # wrapper is needed because DISPATCH_HOSTS/DISPATCH_PORT
            # also live in the env files (EnvironmentFile), which must
            # not win over the backend pin.
            ExecStart =
              "${sigtermWitness}/bin/sigterm-witness --log ${disState}/sigterm-witness.log "
              + (lib.optionalString cfg.dispatchSocketActivation "${pkgs.coreutils}/bin/env DISPATCH_HOSTS=127.0.0.1 DISPATCH_PORT=${toString cfg.dispatchBackendPort} ")
              + "${pmDispatch}/bin/pm-dispatch";
            # The env files stay outside the module, exactly like the
            # aggregator's: install.sh renders the sops-derived file
            # (GitHub App + queue broker URL), and the operator file is
            # laptop-only (DISPATCH_API_TOKEN). The "-" keeps the hand
            # unit's semantics — a missing operator file degrades the
            # service instead of crash-looping it. systemd applies the
            # files in order, so the operator file wins on a collision.
            # The build version in
            # /health comes from the package wrapper, not these files.
            EnvironmentFile = [
              "${stackDir}/dispatch/.env"
              "-${home}/secrets/dispatch.env"
            ];
            Restart = "always"; # #8777: SIGTERM reads as a clean exit, so on-failure never self-healed the 2026-11-11 mid-session kill; always + RestartSec is the self-heal the live drop-ins carry until they retire
            RestartSec = 5;
          };
          Install.WantedBy = [ "default.target" ];
        };

        pm-git-sync = {
          Unit = {
            Description = "pm-git-sync — keep ~/git/code on clean main (PM services deploy by merge -> switch, #8171)";
            After = [ "network-online.target" ];
          };
          Service = {
            Type = "oneshot";
            ExecStart = "${pmGitSync}/bin/pm-git-sync";
          };
        };

        pm-projector-reconcile = {
          Unit = {
            Description = "PM projector reconcile — poll GitHub so the projection self-heals beyond webhook delivery";
            After = [ "pm-projector.service" ];
          };
          Service = {
            Type = "oneshot";
            # #10305: the timer fires every 15 minutes. Leave a minute of
            # slack so a stalled/backfill poll cannot hold this unit for hours.
            # The projector's single-flight pass may still finish server-side;
            # completed streams have persisted cursors for its next pass.
            TimeoutStartSec = 14 * 60;
            EnvironmentFile = "${projState}/.env";
            ExecStart = "${projectorReconcile "steady_state"}";
          };
        };

        # Explicit, manually triggerable full-history pass. It shares the
        # projector's single-flight gate and has no timer by design.
        pm-projector-backfill = {
          Unit = {
            Description = "PM projector full-history backfill — poll GitHub without stored cursors";
            After = [ "pm-projector.service" ];
          };
          Service = {
            Type = "oneshot";
            TimeoutStartSec = 6 * 60 * 60;
            EnvironmentFile = "${projState}/.env";
            ExecStart = "${projectorReconcile "backfill"}";
          };
        };

        quota-gatherer = {
          Unit = {
            Description = "Quota gatherer — provider quotas every ~15 minutes (NixOS; packaged pm-aggregator, #1151)";
            After = [ "network-online.target" ];
          };
          Service = {
            Type = "oneshot";
            TimeoutStartSec = 300;
            WorkingDirectory = aggState;
            # ANTIGRAVITY_OAUTH_CLIENT_SECRET for the quota subcommand's Antigravity token refresh (code#8086);
            # the file is materialized by the opencode unit's ExecStartPre (home/common).
            EnvironmentFile = "-%h/.local/state/opencode/mistral-api-key.env";
            Environment = [
              "QUOTA_CURRENT_PATH=${aggState}/quota-current.json"
              "QUOTA_HEARTBEAT_PATH=${aggState}/quota-gatherer-heartbeat.json"
              "QUOTA_GATHERER_STATE_PATH=${aggState}/quota-gatherer-state.json"
              "QUOTA_SNAPSHOTS_DIR=${aggState}/snapshots"
              # #1338: the claimant babysitter's pool-state.json — pinned
              # explicitly (the gather-quota.ts default is the same path)
              # so the writer/reader contract survives a HOME change.
              "POOL_STATE_PATH=${home}/.local/state/opencode-claimant/pool-state.json"
            ];
            ExecStart = "${pmAggregator}/bin/pm-aggregator-gather-quota";
          };
        };

        pm-digest-daily = {
          Unit = {
            Description = "PM daily digest — generate + archive + deliver the day's digest (NixOS; packaged pm-aggregator, #1278)";
            After = [
              "network-online.target"
              "pm-aggregator.service"
            ];
          };
          Service = {
            Type = "oneshot";
            TimeoutStartSec = 300;
            WorkingDirectory = aggState;
            EnvironmentFile = "${aggState}/.env";
            Environment = [
              "PM_AGG_SOURCE=live"
              "PM_AGG_DIGESTS_DIR=${aggState}/digests"
            ];
            ExecStart = "${pmAggregator}/bin/pm-aggregator-generate-digest --kind daily";
          };
        };

        pm-digest-weekly = {
          Unit = {
            Description = "PM weekly digest — generate + archive + deliver the week's roll-up (NixOS; packaged pm-aggregator, #1278)";
            After = [
              "network-online.target"
              "pm-aggregator.service"
            ];
          };
          Service = {
            Type = "oneshot";
            TimeoutStartSec = 300;
            WorkingDirectory = aggState;
            EnvironmentFile = "${aggState}/.env";
            Environment = [
              "PM_AGG_SOURCE=live"
              "PM_AGG_DIGESTS_DIR=${aggState}/digests"
            ];
            ExecStart = "${pmAggregator}/bin/pm-aggregator-generate-digest --kind weekly";
          };
        };

        # #13983: hourly mirror of the pending-questions ledger into the
        # standing open-questions decision set (the #9360 refresh path).
        # Reads the ledger, writes only the aggregator's decisions store.
        pm-standing-refresh = {
          Unit = {
            Description = "Standing decision-set refresh: mirror the pending-questions ledger hourly (NixOS; packaged pm-aggregator, #13983)";
            After = [
              "network-online.target"
              "pm-aggregator.service"
            ];
          };
          Service = {
            Type = "oneshot";
            TimeoutStartSec = 300;
            WorkingDirectory = aggState;
            Environment = [
              "PM_AGG_DECISIONS_FILE=${aggState}/decisions.json"
              "PM_AGG_PENDING_QUESTIONS_FILE=${home}/hatch-personal/workspace/goals/pending-decisions-hourly-questions-for-drew/hidden_files/pending-questions.json"
            ];
            ExecStart = "${pmAggregator}/bin/pm-aggregator-refresh-standing-decision-sets";
          };
        };

        quota-weekly-review = {
          Unit = {
            Description = "Quota weekly review — Stage-3 S7 forecast-accuracy report to epic #12694 (NixOS; packaged pm-aggregator, #12701)";
            After = [ "network-online.target" ];
          };
          Service = {
            Type = "oneshot";
            TimeoutStartSec = 900;
            WorkingDirectory = aggState;
            # The job reads the snapshot store + S1/S3 products from
            # the aggregator state dir, and — like the fleet-feed
            # collector — the route config and git operations from
            # the checkout: S6 proposal PRs are opened from the
            # checkout and NEAR_PCT is read from its derive.ts.
            # Snapshots follow the aggregator's store backend (#6815):
            # under turso the aggregator writes them to Turso and the
            # snapshots dir stops growing, so the review reads Turso
            # through the same bws-held token (#12694, #13591).
            Environment = [
              "PM_AGG_STORE_BACKEND=turso"
              "BWS_BIN=/run/current-system/sw/bin/bws"
              "BWS_ACCESS_TOKEN_FILE=${home}/.config/bws/access-token"
            ];
            ExecStart = builtins.concatStringsSep " " [
              "${pmAggregator}/bin/pm-aggregator-quota-weekly-review"
              "--store-dir ${aggState}/snapshots"
              "--route-config ${home}/git/code/.opencode/opencode.jsonc"
              "--forecast ${aggState}/quota-forecast.json"
              "--shadow ${aggState}/quota-shadow-placement.json"
              "--out-dir ${aggState}/weekly-review"
              "--repo-root ${home}/git/code"
              "--gh /etc/profiles/per-user/user/bin/gh"
              "--open-prs"
              "--post"
            ];
          };
        };

        # fleet-feed-collector is the one unit still running from
        # the checkout, deliberately (code#8171 follow-up): its script
        # derives repo-root paths from its own file location — it
        # reads the checkout's .opencode/opencode.jsonc and inspects
        # the checkout itself for drift (collect-fleet-feed.ts:
        # AA_OPENCODE_CONFIG_PATH default, computeCheckoutDrift) — so
        # a store copy would inspect the wrong tree. Packaging it
        # first needs a code change to take the checkout root from
        # the environment.
        fleet-feed-collector = {
          Unit = {
            Description = "Fleet feed collector for the PM aggregator — collect the fleet feed every ~5 minutes (NixOS; runs from ~/git/code checkout, #3363)";
            After = [ "network-online.target" ];
            Wants = [ "network-online.target" ];
          };
          Service = {
            Type = "oneshot";
            WorkingDirectory = "${repo}/pm-stack/aggregator";
            Environment = [
              "BWS_BIN=/run/current-system/sw/bin/bws"
              "BWS_ACCESS_TOKEN_FILE=${home}/.config/bws/access-token"
              # #6815: the collector writes the aa-last-good canonical
              # document to Turso fleet-platform (the local file stays a
              # rebuildable cache). Same writer identity as the
              # aggregator unit env; see "Store backend" in the README.
              "PM_AGG_STORE_BACKEND=turso"
              "PM_AGG_STORE_WRITER=fleet-feed-collector"
              "FLEET_FEED_OUT=${aggState}/fleet-feed.json"
              "PM_CORE_FEED_CREDENTIAL_REFRESH=${home}/.local/bin/fleet-feed-oc-password.sh"
              "PM_AGG_FRESHNESS_URL=http://127.0.0.1:4871/publish"
              "QUOTA_VIEW_PATH=${home}/hatch-personal/workspace/goals/stewardship-commission-recurring-review-and-dispatch/hidden_files/visibility/quota-view.md"
              "QUOTA_REGISTRY_PATH=${home}/hatch-personal/workspace/goals/keep-the-four-repos-healthy/hidden_files/provider-quota-registry.md"
              "ORCHESTRATION_PATH=${home}/hatch-personal/workspace/goals/keep-the-four-repos-healthy/hidden_files/orchestration.json"
              "DNS_REGISTER_PATH=${home}/hatch-personal/workspace/goals/stand-up-lab-cluster-talm-talos-cozystack-postgres-rustfs/files/dns-domain-register.md"
              "CHARGE_CANDIDATES_PATH=${home}/hatch-personal/workspace/goals/keep-the-four-repos-healthy/hidden_files/charges-candidates.json"
              "CHARGES_SURFACED_STATE_PATH=${home}/hatch-personal/workspace/goals/keep-the-four-repos-healthy/hidden_files/charges-surfaced-state.json"
              "CLAUDE_LAUNCH_RECORDS_PATH=${home}/hatch-personal/workspace/goals/keep-the-four-repos-healthy/hidden_files/claude-launch-records.jsonl"
              "USAGE_SNAPSHOT_OUTBOX_PATH=${aggState}/usage-snapshot-outbox.jsonl"
              "SANDBOX_OPENCODE_URL=http://127.0.0.1:13420"
              "OPENCODE_SERVER_URL=http://127.0.0.1:13420"
              "OPENCODE_SESSION_SOURCE=opencode-laptop"
              "OPENCODE_SERVER_PASSWORD_FILE=${aggState}/opencode-server-password"
            ];
            # Extracts the prod OpenCode server password into the bare
            # file the collector reads; the script itself stays
            # operator-managed in ~/.local/bin (mirrors oc-password-sync).
            ExecStartPre = "${home}/.local/bin/fleet-feed-oc-password.sh";
            ExecStart = "${bun} run scripts/collect-fleet-feed.ts --out ${aggState}/fleet-feed.json";
          };
        };

        pm-tunnel = {
          Unit = {
            Description = "Cloudflare Tunnel connector for the pm stack — kaneo + dispatch ingress (NixOS)";
            After = [
              "network-online.target"
              "docker.service"
            ];
            Wants = [ "network-online.target" ];
          };
          Service = {
            Type = "simple";
            # The management plane has to answer while the fleet is
            # compiling (load average 75 on 16 cores, 2026-11-22): under
            # contention this unit gets nine times a default unit's share.
            CPUWeight = 900;
            WorkingDirectory = "${stackDir}";
            # tunnel.token is rendered by the pm-kaneo deploy flow
            # (deploy.sh) from the same SOPS secret as the old
            # tunnel.env; cloudflared reads it via --token-file so
            # the token stays out of the process argv (#8933).
            # Wait until the edge hostname resolves (#6992).
            TimeoutStartSec = 300;
            ExecStartPre = "${waitForDns}";
            # --protocol http2 (#5647): the default QUIC transport kept
            # dropping on this host's network path - cloudflared logged
            # "failed to accept QUIC stream: timeout: no recent network
            # activity" and re-registered (2026-11-05 11:36Z), and while
            # its connections were down Cloudflare's edge answered
            # pm-dispatch callers with 502 ("error code: 502") even
            # though pm-dispatch itself was healthy. HTTP/2 runs over
            # TCP and does not depend on the UDP path QUIC needs.
            ExecStart = "${cloudflared} tunnel --no-autoupdate --protocol http2 --metrics 127.0.0.1:${toString tunnelMetricsPort} run --token-file ${stackDir}/tunnel.token";
            Restart = "on-failure";
            RestartSec = 5;
          };
          Install.WantedBy = [ "default.target" ];
        };

        pm-tunnel-watchdog = {
          Unit = {
            Description = "pm-tunnel watchdog — restart pm-tunnel when its edge connections stay down or unroutable, and restart a failed origin socket (#6992, #18494, #17145)";
            After = [ "pm-tunnel.service" ];
          };
          Service = {
            Type = "oneshot";
            ExecStart = "${tunnelWatchdog}";
          };
        };

        # The independent watchdog heartbeat checker (#14388, #14005
        # item 1): a separate oneshot process on its own timer, never
        # part of the aggregator process, so it still runs — and still
        # pages — while the aggregator is down. It reads only the SLO
        # journal. Its stdout IS the delivered report: systemd appends
        # it to the report file under the aggregator state dir (the
        # PAGE_DREW / NEEDS_ORCHESTRATOR lines the main-chat report
        # surfaces), instead of losing it in the journal.
        pm-watchdog-heartbeat-check = {
          Unit = {
            Description = "PM-stack watchdog heartbeat checker — independent five-minute check of the SLO journal (#14388)";
            After = [ "network-online.target" ];
          };
          Service = {
            Type = "oneshot";
            TimeoutStartSec = 120;
            WorkingDirectory = aggState;
            Environment = [
              "PM_AGG_SLO_JOURNAL_FILE=${aggState}/slo-journal.jsonl"
            ];
            ExecStart = "${pmAggregator}/bin/pm-aggregator-check-watchdog-heartbeat";
            StandardOutput = "append:${aggState}/watchdog-heartbeat-report.log";
            StandardError = "append:${aggState}/watchdog-heartbeat-report.log";
          };
        };

        # The Kaneo stack is a oneshot, not a daemon: deploy.sh renders
        # the env, pulls the images, and (re)creates the containers,
        # which then run under docker's own restart policy. A user unit
        # cannot order itself against the system docker.service, so if
        # dockerd is not ready when this first runs, the pm-kaneo timer
        # below retries it until it has succeeded once (a succeeded
        # oneshot stays active, so later timer elapses are no-ops) —
        # the same self-heal shape as the projector reconcile.
        pm-kaneo = {
          Unit = {
            Description = "Kaneo stack — render env + docker compose up via pm-stack/deploy.sh (NixOS)";
            After = [
              "network-online.target"
              "docker.service"
            ];
            Wants = [ "network-online.target" ];
          };
          Service = {
            Type = "oneshot";
            RemainAfterExit = true;
            # The first activation pulls both images and then waits
            # out deploy.sh's health gate; give it room.
            TimeoutStartSec = 1200;
            WorkingDirectory = "${stackDir}";
            ExecStart = "${stackDir}/deploy.sh";
            # No -v: stopping the stack never deletes the postgres
            # data volume.
            ExecStop = "${docker} compose down";
          };
          Install.WantedBy = [ "default.target" ];
        };
      };

      systemd.user.timers = {
        pm-git-sync = {
          Unit.Description = "Run pm-git-sync every 30 seconds";
          Timer = {
            OnBootSec = "30s";
            OnUnitActiveSec = "30s";
            AccuracySec = "5s";
            Unit = "pm-git-sync.service";
          };
          Install.WantedBy = [ "timers.target" ];
        };

        pm-projector-reconcile = {
          Unit.Description = "Reconcile the PM projector against GitHub every 15 minutes";
          Timer = {
            OnCalendar = "*:0/15";
            RandomizedDelaySec = 20;
            Persistent = true;
            Unit = "pm-projector-reconcile.service";
          };
          Install.WantedBy = [ "timers.target" ];
        };

        pm-digest-daily = {
          Unit.Description = "Run the PM daily digest every morning at 07:00 local (pm-stack, #1278)";
          Timer = {
            OnCalendar = "*-*-* 07:00:00";
            RandomizedDelaySec = 60;
            Persistent = true;
            Unit = "pm-digest-daily.service";
          };
          Install.WantedBy = [ "timers.target" ];
        };

        pm-digest-weekly = {
          Unit.Description = "Run the PM weekly digest on Mondays at 07:05 local (pm-stack, #1278)";
          Timer = {
            OnCalendar = "Mon *-*-* 07:05:00";
            RandomizedDelaySec = 60;
            Persistent = true;
            Unit = "pm-digest-weekly.service";
          };
          Install.WantedBy = [ "timers.target" ];
        };

        design-register-audit = {
          Unit.Description = "Run the read-only design-register audit every Sunday at 03:45 local (#8986)";
          Timer = {
            OnCalendar = "Sun *-*-* 03:45:00";
            RandomizedDelaySec = 600;
            Persistent = true;
            Unit = "design-register-audit.service";
          };
          Install.WantedBy = [ "timers.target" ];
        };

        pm-standing-refresh = {
          Unit.Description = "Run the standing decision-set refresh every hour (pm-stack, #13983)";
          Timer = {
            OnCalendar = "hourly";
            RandomizedDelaySec = 120;
            Persistent = true;
            Unit = "pm-standing-refresh.service";
          };
          Install.WantedBy = [ "timers.target" ];
        };

        quota-weekly-review = {
          Unit.Description = "Run the Stage-3 weekly forecast-accuracy review on Mondays at 07:20 local (pm-stack, #12701)";
          Timer = {
            OnCalendar = "Mon *-*-* 07:20:00";
            RandomizedDelaySec = 60;
            Persistent = true;
            Unit = "quota-weekly-review.service";
          };
          Install.WantedBy = [ "timers.target" ];
        };

        pm-kaneo = {
          Unit.Description = "Retry pm-kaneo until the Kaneo stack is up (docker-ordering self-heal)";
          Timer = {
            OnBootSec = "1min";
            OnUnitActiveSec = "30min";
            Unit = "pm-kaneo.service";
          };
          Install.WantedBy = [ "timers.target" ];
        };

        pm-tunnel-watchdog = {
          Unit.Description = "Check pm-tunnel edge readiness and routing every 2 minutes (#6992, #18494)";
          Timer = {
            OnBootSec = "2min";
            OnUnitActiveSec = "2min";
            Unit = "pm-tunnel-watchdog.service";
          };
          Install.WantedBy = [ "timers.target" ];
        };

        pm-watchdog-heartbeat-check = {
          Unit.Description = "Run the independent watchdog heartbeat checker every 5 minutes (#14388)";
          Timer = {
            OnBootSec = "2min";
            OnUnitActiveSec = "5min";
            Unit = "pm-watchdog-heartbeat-check.service";
          };
          Install.WantedBy = [ "timers.target" ];
        };
      };

      # Socket activation for the PM HTTP services (#1822, task 15848):
      # the socket units are DEFINED here but deliberately NOT enabled by
      # default. pm-projector's socket is enabled only by
      # projectorSocketActivation, which also switches its app to the
      # private backend port; this socket targets socket-proxyd because
      # Bun 1.4.4 cannot consume LISTEN_FDS. pm-aggregator follows the
      # same arrangement behind aggregatorSocketActivation (its freshness
      # publisher listener gets a separate socket + proxy because it
      # forwards to a different backend port). pm-dispatch follows
      # the same arrangement behind dispatchSocketActivation.
      # Listen
      # addresses mirror the services' live binds, verified on the
      # laptop 2026-11-14: projector 127.0.0.1:7801; aggregator
      # 127.0.0.1:4870 + tailnet:4870 + 127.0.0.1:4871 (the freshness
      # publisher listener, PM_AGG_FRESHNESS_PORT in the unit env);
      # dispatch 127.0.0.1:4879 + tailnet:4879.
      systemd.user.sockets = {
        pm-projector = {
          Unit.Description = "PM projector listener (#1822; inactive until slice 3)";
          Socket = {
            ListenStream = "127.0.0.1:${toString cfg.projectorPort}";
            Service = "pm-projector-proxy.service";
          };
          Install.WantedBy = lib.optionals cfg.projectorSocketActivation [ "sockets.target" ];
        };

        pm-aggregator = {
          Unit.Description = "PM aggregator listeners (#1822; inactive unless aggregatorSocketActivation)";
          Socket = {
            ListenStream = [
              "127.0.0.1:${toString cfg.aggregatorPort}"
              "${cfg.tailnetAddress}:${toString cfg.aggregatorPort}"
            ];
            Service = "pm-aggregator-proxy.service";
          };
          Install.WantedBy = lib.optionals cfg.aggregatorSocketActivation [ "sockets.target" ];
        };

        # The freshness publisher listener (loopback only; mirrors
        # PM_AGG_FRESHNESS_PORT in the service env above) gets its own
        # socket + proxy: it forwards to a different backend port than
        # the main listeners, and one socket-proxyd instance serves one
        # backend address.
        pm-aggregator-freshness = {
          Unit.Description = "PM aggregator freshness publisher listener (#1822; inactive unless aggregatorSocketActivation)";
          Socket = {
            ListenStream = "127.0.0.1:4871";
            Service = "pm-aggregator-freshness-proxy.service";
          };
          Install.WantedBy = lib.optionals cfg.aggregatorSocketActivation [ "sockets.target" ];
        };

        pm-dispatch = {
          Unit.Description = "pm-dispatch listeners (#1822; inactive unless dispatchSocketActivation)";
          Socket = {
            ListenStream = [
              "127.0.0.1:${toString cfg.dispatchPort}"
              "${cfg.tailnetAddress}:${toString cfg.dispatchPort}"
            ];
            Service = "pm-dispatch-proxy.service";
          };
          Install.WantedBy = lib.optionals cfg.dispatchSocketActivation [ "sockets.target" ];
        };
      };

      systemd.user.services.pm-projector-proxy = {
        Unit = {
          Description = "PM projector socket proxy (#1822)";
          Requires = [ "pm-projector.service" ];
          After = [ "pm-projector.service" ];
        };
        Service = {
          ExecStart = "${config.systemd.package}/lib/systemd/systemd-socket-proxyd 127.0.0.1:${toString cfg.projectorBackendPort}";
        };
      };

      systemd.user.services.pm-aggregator-proxy = {
        Unit = {
          Description = "PM aggregator socket proxy (#1822)";
          Requires = [ "pm-aggregator.service" ];
          After = [ "pm-aggregator.service" ];
        };
        Service = {
          ExecStart = "${config.systemd.package}/lib/systemd/systemd-socket-proxyd 127.0.0.1:${toString cfg.aggregatorBackendPort}";
        };
      };

      systemd.user.services.pm-aggregator-freshness-proxy = {
        Unit = {
          Description = "PM aggregator freshness publisher socket proxy (#1822)";
          Requires = [ "pm-aggregator.service" ];
          After = [ "pm-aggregator.service" ];
        };
        Service = {
          ExecStart = "${config.systemd.package}/lib/systemd/systemd-socket-proxyd 127.0.0.1:${toString cfg.aggregatorFreshnessBackendPort}";
        };
      };

      systemd.user.services.pm-dispatch-proxy = {
        Unit = {
          Description = "PM dispatch socket proxy (#1822)";
          Requires = [ "pm-dispatch.service" ];
          After = [ "pm-dispatch.service" ];
        };
        Service = {
          ExecStart = "${config.systemd.package}/lib/systemd/systemd-socket-proxyd 127.0.0.1:${toString cfg.dispatchBackendPort}";
        };
      };
    };
  };
}
