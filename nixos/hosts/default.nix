inputs:
let
  host = inputs.self.lib.nixos-host-configuration;
in
{
  nixos = host {
    profiles = "desktop";
    hardware = "framework/13-inch/12th-gen-intel";
    disks = [
      "nvme0n1/2t"
      "tmpfs/root"
    ];
    users = [
      "user"
      "backup"
      "root"
    ];
    wireless = "us-wi-1";
  };
  amd = host {
    profiles = [
      "desktop"
      # "printing"
      "services/flatpak"
      "services/id-mail"
      "services/pm-stack"
      "services/lab-tunnel"
      "services/sandbox-link-tunnel"
      "services/iroh-pilot"
      "services/pm-apps"
      "services/power-guard"
      "services/openai-cred-watchdog"
      "services/opencode-go-seating-guard"
      "services/opencode-watchdog"
      "services/keyring-auto-unlock"
      "services/signal-audit"
      "services/archer-slack"
      # "microvm"
      # "server"
      "networking/dhcp-nat"
      "specialisations/nvidia-egpu"
    ];
    hardware = "framework/13-inch/7040-amd";
    disks = [
      "nvme0n1/4t"
      "tmpfs/root"
    ];
    users = [
      "user"
      "backup"
      "muse"
      "dot-ssh"
      "root"
    ];
    wireless = [
      "us-wi-1"
      "us-mn-1"
      "global-mobile-1"
      "us-wi-2"
      "us-global-1"
      "us-global-2"
    ];
    modules = [
      {
        # Stamp the running system with the flake revision it was built
        # from so `nixos-version --json` reports configurationRevision
        # (absent by default on NixOS 26.11) and the drift census's
        # laptop plane can observe a converged match (#15926).
        # agent-rebuild builds from github:developing-today/code/main#amd,
        # so self.rev is exactly the commit the census compares against.
        system.configurationRevision = inputs.self.rev or inputs.self.dirtyRev or null;
      }
      {
        # Drew requested unattended local graphical startup on AMD on
        # 2027-01-02. This is only the local display-manager login;
        # no SSH/PAM authentication, screen locking, or root login change.
        services.displayManager.autoLogin = {
          enable = true;
          user = "user";
        };
      }
      # U3 (#14134): source the laptop CLI, Fleet brokers, and their
      # active user-service consumers from the root flake package.
      ../home/fleet-runtime.nix
      # The owner paused automatic agent-work schedules, not service health.
      ../home/agent-work-pause.nix
      {
        services.id-mail = {
          transport = "worker";
          workerUrl = "https://mail.security.cab";
        };
      }
      {
        # PM dashboard stack (aggregator + projector, git-sync and
        # quota-gatherer timers) as NixOS-managed user services.
        services.pm-stack = {
          enable = true;
          projectorSocketActivation = true;
          aggregatorSocketActivation = true;
          aggregatorDeployManaged = true;
          dispatchSocketActivation = true;
        };
      }
      {
        # Lab cluster Cloudflare Tunnel (code#6455): connector +
        # edge status service for lab.security.cab.
        services.lab-tunnel.enable = true;
      }
      {
        # Sandbox link Cloudflare Tunnel (code#10356): connector for
        # sandbox-link.security.cab — the sandbox -> laptop-agent
        # control path rides it as primary transport; Tailscale is
        # the client's fallback.
        services.sandbox-link-tunnel.enable = true;
      }
      {
        # PM app servers (code#1752): Kaneo + PostgreSQL, Grist, and
        # Pad as oci-containers, ready-for-agent as a user service —
        # the last hand-run servers, now flake-declared.
        services.pm-apps = {
          enable = true;
          readyForAgentSocketActivation = true;
        };
        # Power guard (code#1687): neutralize UPower's direct critical
        # action and confirm sustained battery readings before sleep.
        services.power-guard.enable = true;
      }
      {
        # OpenAI credential watchdog (code#3216): hourly user timer
        # asserting the OpenCode credential store never regains an
        # active token-sharing credential for the GPT providers.
        services.openai-cred-watchdog.enable = true;
      }
      {
        # OpenCode Go seating guard (code#5611): hourly user timer
        # asserting every Go leaf seated in a pool has an exact-id active
        # credential and has recorded a successful route attempt recently.
        services.opencode-go-seating-guard.enable = true;
      }
      {
        # OpenCode watchdog (code#7780): per-minute user timer asserting
        # opencode.service is active or port 13420 is serving; an
        # exit-0 non-serving restart sticks dark under Restart=on-failure,
        # so after a 120s dark grace window the watchdog alerts and
        # restarts the unit (Restart=always would race lifecycle
        # handovers — see the module).
        services.opencode-watchdog = {
          enable = true;
          # The build the watchdog's build-identity check (code#8255)
          # expects on the port, read from the name of the very
          # opencode package derivation the unit runs (openchamber's
          # nested opencode input — the same derivation home/common's
          # cascade wraps), so expectation and ExecStart resolve from
          # one derivation and cannot drift apart. This option lives
          # at the NixOS level (this module is a NixOS import); the
          # home-manager copy of this setting that #8255 landed in
          # home/common/default.nix named an option that does not
          # exist there and broke evaluation of the whole config.
          expectedVersion =
            let
              m = builtins.match "opencode-(.*)" inputs.openchamber.inputs.opencode.packages.x86_64-linux.opencode.name;
            in
            if m == null then "" else builtins.head m;
        };
      }
      {
        # Keyring auto-unlock (code#10724): re-unlock the GNOME login
        # keyring after out-of-session daemon restarts. Caches the
        # login password in the kernel user keyring at graphical login
        # (RAM-only, never disk) and replays it via a .path-triggered
        # user oneshot when the daemon control socket changes.
        services.keyring-auto-unlock.enable = true;
      }
      {
        # Archer Slack collector (code#2137 S2): the Socket Mode
        # listener as a user service, running the 3-day parallel run
        # beside the sandbox seat's watermark puller that the cutover
        # decision waits on.
        services.archer-slack-collector.enable = true;
        # Alignment request responder (code#6651): consume the collector
        # event store and respond only in the written #alignment scope.
        services.alignment-handler.enable = true;
      }
      {
        # Laptop backups (code#1516, dezren39/nix#976): the dashboard
        # backup (local + R2 + Drive) and the repo-archive restic job,
        # declared in this flake (nixos/home/laptop-backups.nix) as a
        # home-manager module so they deploy with the same switch.
        # (Moved out of dezren39/nix 2026-10-28 — that is Drew's
        # Darwin flake; laptop services live in this flake.)
        home-manager.users.user = {
          imports = [ ../home/laptop-backups.nix ];
          services.laptop-backups.enable = true;
          # AMD is the sole configured cold-store nightly writer/pruner.
          # Private Drive reference creation and exact synthetic restore
          # were verified for the same owner/app before enabling (#36596).
          services.laptop-backups.coldStoreNightly.reuseUnchangedTurso = true;
          # The class-B mesh timer is installed on the laptop; report its
          # latest cohort result independently of the incomplete restore matrix.
          services.laptop-backups.watchdog.meshClassBEnable = true;
        };
      }
      {
        # Twice-weekly ID restore drills (#13744): run as the data owner,
        # only after the host data root has been initialized.
        home-manager.users.user = {
          imports = [ ../home/id-host-drill.nix ];
          services.id-host-drill.enable = true;
          services.id-host-drill.package = inputs.self.packages.x86_64-linux.id-web;
        };
      }
      {
        # Codex remote control (code#1685, dezren39/nix#1028): the
        # Codex app-server daemon with remote control enabled, declared
        # in this flake (nixos/home/codex-remote-control.nix) as a
        # home-manager module so it deploys with the same switch,
        # like the laptop backups above. (Moved out of dezren39/nix
        # 2026-10-28, with the backups.)
        home-manager.users.user = {
          imports = [ ../home/codex-remote-control.nix ];
          services.codex-remote-control.enable = true;
        };
      }
      {
        # Stable deploy entrypoints (code#14187): the OpenChamber and
        # mcpx user units exec fixed state-home paths instead of
        # store paths, so a deploy app can repoint a service's
        # entrypoint and restart it without writing Home Manager's
        # unit files. The contract lives in
        # nixos/home/stable-entrypoints.nix and doc/fleet/services.md;
        # the coordinated consumer is dezren39/darwin-nix#1393.
        home-manager.users.user = {
          imports = [ ../home/stable-entrypoints.nix ];
          services.stable-entrypoints.enable = true;
        };
      }
      {
        # Laptop repo keeper (code#1723): hourly sweep keeping every
        # repo primary on this machine committed, pulled, pushed and
        # on its default branch.
        home-manager.users.user = {
          imports = [ ../home/laptop-repo-keeper.nix ];
          services.laptop-repo-keeper.enable = true;
        };
      }
      {
        # Queue coverage reconciliation (code#7016, #14929): report
        # uncovered issues and ready PRs hourly; the first runs are
        # observe-only until the import mode file is explicitly set.
        home-manager.users.user = {
          imports = [ ../home/queue-coverage-reconcile.nix ];
          services.queue-coverage-reconcile.enable = true;
        };
      }
      {
        # Daily lane-share report (code#1657): refresh the eight-day
        # document before the morning readout from the terminal ledger.
        home-manager.users.user = {
          imports = [ ../home/lane-share-daily.nix ];
          services.lane-share-daily.enable = true;
        };
      }
      {
        # Laptop autocommit (code#1723): every-minute tracked-file
        # sweeps for openclaw, hatch and hatch-personal, plus the
        # daily untracked-file review.
        home-manager.users.user = {
          imports = [ ../home/laptop-autocommit.nix ];
          services.laptop-autocommit.enable = true;
        };
      }
      {
        # Laptop scratch sweep (darwin-nix#373): daily reaping of
        # opencode test/build scratch (>72h) and mcpx binary dirs
        # (>24h) - the two un-reaped scratch growth sources behind
        # the 2026-11-11 disk catch.
        home-manager.users.user = {
          imports = [ ../home/laptop-scratch-sweep.nix ];
          services.laptop-scratch-sweep.enable = true;
        };
      }
      {
        # GitHub backup mirror timers (code#3215): webhook-queue
        # drain every 5 min, daily mirror fetch, weekly reconcile.
        # Folded into the flake 2026-11-01 (code#3720); the scripts
        # run from the primary checkout (infra/github-backup).
        home-manager.users.user = {
          imports = [ ../home/github-backup.nix ];
          services.github-backup.enable = true;
        };
      }
      {
        # Worktree reaper (code#3698): hourly retirement of dead
        # fleet worktrees under the 6-hour quiet rule. Folded into
        # the flake 2026-11-01 (code#3720); ExecStart points at the
        # primary checkout, retiring the bootstrap-worktree install.
        home-manager.users.user = {
          imports = [ ../home/worktree-reaper.nix ];
          services.worktree-reaper.enable = true;
        };
      }
      {
        # Quota exporter (code#1048): Cloudflare quota snapshots
        # every 15 min for the quota gatherer. Folded into the
        # flake 2026-11-01 (code#3720). (The Meta exporter was
        # retired 2026-11-03: quota is gathered by asking OpenCode,
        # PR #5040.)
        home-manager.users.user = {
          imports = [
            ../home/cloudflare-quota-export.nix
          ];
          services.cloudflare-quota-export.enable = true;
        };
      }
      {
        # Dashboard backup: consolidated into pm-dashboard-backup
        # (code#21059, option A). The older dashboard-backup job
        # (code#1459) wrote the same archive at the same 04:30 minute;
        # its sole extra coverage (meta-quota-export journal) now
        # rides pm-dashboard-backup, so it is no longer enabled here.
        home-manager.users.user = {
          imports = [ ../home/dashboard-backup.nix ];
          services.dashboard-backup.enable = false;
        };
      }
      {
        # OpenChamber password sync (openchamber#894): a .path unit
        # watches the prod OpenCode service file and triggers the
        # sync oneshot when the password rotates.
        # Folded into the flake 2026-11-01 (code#3720).
        home-manager.users.user = {
          imports = [ ../home/oc-password-sync.nix ];
          services.oc-password-sync.enable = true;
        };
      }
      (
        { config, ... }:
        let
          loginKeyringRules = config.security.pam.services.login.rules;
        in
        {
          # GNOME Keyring unlock at graphical login (code#5477):
          # the login password must reach pam_gnome_keyring in
          # SDDM's own PAM stack, or the login keyring collection
          # stays locked for the whole session and non-desktop
          # contexts (SSH, agents, user services) stall reading
          # keyring-held secrets (the gh token) on a prompter they
          # can never answer. enableGnomeKeyring states the intent,
          # but in this tree sddm's rule set is a custom delegation
          # set (every phase includes/substacks login), into which
          # the flag injects nothing - verified at eval: the
          # generated pam.d/sddm is byte-identical with the flag on
          # or off. So the keyring rules are added to sddm's stack
          # explicitly, mirroring the login service's own keyring
          # rules; module path and order are referenced from the
          # login service, not copied, so they track nixpkgs.
          security.pam.services.sddm.enableGnomeKeyring = true;
          security.pam.services.sddm.rules = {
            auth.gnome_keyring = {
              enable = true;
              control = "optional";
              modulePath = loginKeyringRules.auth.gnome_keyring.modulePath;
              order = loginKeyringRules.auth.gnome_keyring.order;
            };
            password.gnome_keyring = {
              enable = true;
              control = "optional";
              modulePath = loginKeyringRules.password.gnome_keyring.modulePath;
              order = loginKeyringRules.password.gnome_keyring.order;
              settings.use_authtok = true;
            };
            session.gnome_keyring = {
              enable = true;
              control = "optional";
              modulePath = loginKeyringRules.session.gnome_keyring.modulePath;
              order = loginKeyringRules.session.gnome_keyring.order;
              settings.auto_start = true;
            };
          };
        }
      )
      # KRdp remote desktop for this laptop (user service + package);
      # see the file for the one-time on-machine credential setup.
      ./amd-krdp.nix
      # Sunshine + Moonlight primary remote desktop (code#5924):
      # VAAPI-pinned streaming host, Moonlight client, encoder
      # watchdog. KRdp above remains the Plasma-side option.
      ./amd-sunshine.nix
      # RustDesk permanent-password re-assertion from the vault
      # (code#5694); RustDesk itself stays imperative, see the file.
      ./amd-rustdesk.nix
      ./amd-ipv4-preference.nix
      ./amd-openclaw-secrets.nix
      # Agent-triggered rebuilds to the amd config on main: passwordless
      # `sudo agent-rebuild-switch`, or start agent-rebuild-switch.service.
      ./amd-agent-rebuild.nix
    ];
  };
  # amd-server = host {
  #   # profiles = [ "server" ];
  #   profiles = [ "all" ];
  #   # hardware = "generic/amd";
  #   # disks = [
  #   #   # "nvme0n1/1t"
  #   #   # "tmpfs/root"
  #   # ];
  #   users = [ "user-for-vm" ];
  #   # wireless = "us-wi-1";
  # };
}
# apu2c3 = host {
#   profiles = ["server"];
#   hardware = "pcengines/apu";
#   disks = [
#     "sda1/small"
#     "tmpfs/root"
#   ];
#   users = [ "server" ];
# };
# apu2c4
# apu2c4-with-wifi
# apu2c3-with-modem
# apu2c3-with-wifi
# apu2c3-with-modem-and-wifi
# pi0
# pi2
# pi3
# pi4
# pi5
# fire3
# amd-server
# intel-server
# generic profile to connect/mount data disks
# generic script/process to apply a different config and use that for auto-upgrade going forward
