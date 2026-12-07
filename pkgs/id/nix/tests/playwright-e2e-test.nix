# NixOS VM Playwright E2E test — full browser coverage.
#
# Architecture: 4 VMs communicating over a virtual network
#   - chromium_server: id service instances on ports 4173 + 4175
#   - firefox_server:  id service instances on ports 4174 + 4176
#   - chromium_client: Playwright + Chromium tests against chromium_server
#   - firefox_client:  Playwright + Firefox tests against firefox_server
#
# Each client runs the full Playwright suite against BOTH server instances
# (4 total runs: 2 browsers × 2 instances).
#
# Usage:
#   pkgs.testers.runNixOSTest (import ./playwright-e2e-test.nix {
#     inherit idPackage e2eTestRunner playwrightBrowsers;
#   })
{
  idPackage,
  e2eTestRunner,
  playwrightBrowsers,
  signedWorldFixture,
}:
let
  # Additional disposable signed worlds: never replace the existing file/iroh
  # lobby services. Browser consent/matrix wiring is a separate slice (#19744).
  signedFixtureService = port: host: {
    description = "Disposable signed world test fixture";
    wantedBy = [ "multi-user.target" ];
    serviceConfig = {
      ExecStart = "${signedWorldFixture}/bin/signed_world_e2e ${toString port} screen --bind 0.0.0.0 --allowed-host ${host}";
      DynamicUser = true;
      PrivateTmp = true;
    };
  };

  # World E2E (#1322): the world-surface spec joins the lobby world, so every
  # server instance hosts it with the roc-screen fixture program and the same
  # guest-invite admin token the spec expects by default
  # (ID_E2E_WORLD_ADMIN_TOKEN, see pkgs/id/e2e/playwright.config.ts).
  worldModule = ../../examples/roc-screen/roc-screen.wasm;
  #
  # `id serve` binds the web UI to loopback by default, and a loopback bind
  # also refuses any Host header but localhost. The clients reach each
  # server across the VM network by its host name, so every instance binds
  # all interfaces. The test network is private to the VMs.
  worldExtraArgs = [
    "--bind"
    "0.0.0.0"
    "--world"
    "--world-admin-token"
    "e2e-world-admin-token"
    "--world-module"
    "/etc/id-e2e/roc-screen.wasm"
  ];
in
{
  name = "id-playwright-e2e";

  # ── Server nodes: each runs two isolated id service instances ────────────
  nodes.chromium_server =
    { ... }:
    {
      imports = [ ../id-module.nix ];

      environment.etc."id-e2e/roc-screen.wasm".source = worldModule;
      systemd.services.signed-world-primary = signedFixtureService 4183 "chromium_server";
      systemd.services.signed-world-secondary = signedFixtureService 4185 "chromium_server";
      networking.firewall.allowedTCPPorts = [
        4183
        4185
      ];

      services.id = {
        package = idPackage;
        instances.primary = {
          enable = true;
          web = true;
          port = 4173;
          ephemeral = true;
          noRelay = true;
          noGossip = true;
          noMdns = true;
          openFirewall = true;
          extraArgs = worldExtraArgs;
        };
        instances.secondary = {
          enable = true;
          web = true;
          port = 4175;
          ephemeral = true;
          noRelay = true;
          noGossip = true;
          noMdns = true;
          openFirewall = true;
          extraArgs = worldExtraArgs;
        };
      };
    };

  nodes.firefox_server =
    { ... }:
    {
      imports = [ ../id-module.nix ];

      environment.etc."id-e2e/roc-screen.wasm".source = worldModule;
      systemd.services.signed-world-primary = signedFixtureService 4184 "firefox_server";
      systemd.services.signed-world-secondary = signedFixtureService 4186 "firefox_server";
      networking.firewall.allowedTCPPorts = [
        4184
        4186
      ];

      services.id = {
        package = idPackage;
        instances.primary = {
          enable = true;
          web = true;
          port = 4174;
          ephemeral = true;
          noRelay = true;
          noGossip = true;
          noMdns = true;
          openFirewall = true;
          extraArgs = worldExtraArgs;
        };
        instances.secondary = {
          enable = true;
          web = true;
          port = 4176;
          ephemeral = true;
          noRelay = true;
          noGossip = true;
          noMdns = true;
          openFirewall = true;
          extraArgs = worldExtraArgs;
        };
      };
    };

  # ── Client nodes: Playwright + browser, tests run here ──────────────────
  nodes.chromium_client =
    { pkgs, ... }:
    {
      environment.systemPackages = [
        pkgs.nodejs
        pkgs.curl
      ];

      # Chromium needs resources for rendering
      virtualisation.memorySize = 4096;
      virtualisation.cores = 2;
    };

  nodes.firefox_client =
    { pkgs, ... }:
    {
      environment.systemPackages = [
        pkgs.nodejs
        pkgs.curl
      ];

      # Firefox needs resources for rendering
      virtualisation.memorySize = 4096;
      virtualisation.cores = 2;
    };

  globalTimeout = 1800; # 30 minutes: 4 lobby Playwright runs plus 4 signed world-surface runs (#19744)

  testScript = ''
    E2E_RUNNER = "${e2eTestRunner}"
    BROWSERS = "${playwrightBrowsers}"

    # ── Wait for all server instances ──────────────────────────────────────
    start_all()

    chromium_server.wait_for_unit("id-primary.service")
    chromium_server.wait_for_unit("id-secondary.service")
    chromium_server.wait_for_open_port(4173)
    chromium_server.wait_for_open_port(4175)
    firefox_server.wait_for_unit("id-primary.service")
    firefox_server.wait_for_unit("id-secondary.service")
    firefox_server.wait_for_open_port(4174)
    firefox_server.wait_for_open_port(4176)

    # ── Verify all servers reachable from client VMs ───────────────────────
    # wait_for_open_port above runs on the SERVER VMs (local check); the first
    # probe runs on the CLIENT VM across the virtual network, so retry the
    # cross-VM hop here instead of failing on the first connection-refused
    # (nightly 40457980141: curl exit code 7 ~53s after VM start).
    # wait_until_succeeds retries until success or its timeout, covering
    # virtual-network/firewall bring-up skew.
    #
    # Each probe is a named, bounded wait (#1374; the #4913 legibility
    # pattern from integration-test.nix): the target and deadline are
    # logged before waiting, and a timeout fails with the server unit's
    # status and journal tail attached, instead of the driver's bare
    # "action timed out after N seconds" — the 40457980141 failure could
    # only be diagnosed from pkarr/DNS noise in the same window, because
    # the failure itself carried none of the server's state.
    # The deadline is 120 s: the server-side unit/port waits above have
    # already passed, so a probe only covers cross-VM network/firewall
    # bring-up skew (the observed refusal fired ~53 s after VM start).
    # A failed probe aborts the test, so one dead probe costs one
    # deadline — not the driver's implicit 900 s default, which would
    # eat most of this test's 1200 s globalTimeout before any
    # Playwright suite ran.
    READINESS_PROBE_DEADLINE_SECONDS = 120

    def wait_for_cross_vm_server(client, server, target, unit):
        print(
            f"[id-playwright-e2e] waiting on {target} "
            f"(probe from {client.name}, unit {unit} on {server.name}); "
            f"deadline {READINESS_PROBE_DEADLINE_SECONDS}s",
            flush=True,
        )
        try:
            client.wait_until_succeeds(
                f"curl -sf {target}",
                timeout=READINESS_PROBE_DEADLINE_SECONDS,
            )
        except Exception:
            unit_status = server.execute(
                f"systemctl status {unit} --no-pager", check_return=False
            )[1]
            unit_journal = server.execute(
                f"journalctl -u {unit} --no-pager -n 50", check_return=False
            )[1]
            raise AssertionError(
                f"[id-playwright-e2e] {target} not reachable from "
                f"{client.name} after {READINESS_PROBE_DEADLINE_SECONDS}s\n"
                f"--- systemctl status {unit} (on {server.name}) ---\n"
                f"{unit_status}\n"
                f"--- journalctl -u {unit} -n 50 (on {server.name}) ---\n"
                f"{unit_journal}"
            )

    wait_for_cross_vm_server(
        chromium_client,
        chromium_server,
        "http://chromium_server:4173/",
        "id-primary.service",
    )
    wait_for_cross_vm_server(
        chromium_client,
        chromium_server,
        "http://chromium_server:4175/",
        "id-secondary.service",
    )
    wait_for_cross_vm_server(
        firefox_client,
        firefox_server,
        "http://firefox_server:4174/",
        "id-primary.service",
    )
    wait_for_cross_vm_server(
        firefox_client,
        firefox_server,
        "http://firefox_server:4176/",
        "id-secondary.service",
    )

    # Signed fixture startup is checked from the separate browser VMs, not
    # inside the build sandbox. Each process installs its own freshly signed
    # bundle/trust key before serving. This is HTTP smoke, not consent proof.
    for client, server, host, ports in [
        (chromium_client, chromium_server, "chromium_server", [4183, 4185]),
        (firefox_client, firefox_server, "firefox_server", [4184, 4186]),
    ]:
        for suffix, port in zip(["primary", "secondary"], ports):
            unit = f"signed-world-{suffix}.service"
            server.wait_for_unit(unit)
            server.wait_for_open_port(port)
            wait_for_cross_vm_server(client, server, f"http://{host}:{port}/world", unit)
            # Verify an actual manifest-referenced JS asset, not just HTML: the
            # fixture binary must embed the web build for store-only execution.
            html = client.succeed(f"curl -fsS http://{host}:{port}/world")
            import re
            scripts = re.findall("<script[^>]+src=\"([^\"]+\\.js)\"", html)
            assert scripts, f"{unit} served no manifest-referenced JS asset"
            asset = scripts[0]
            # The web templates emit root-relative bundle paths
            # (`/assets/main.<hash>.js`); only a cross-origin asset is wrong.
            assert "://" not in asset and not asset.startswith("//"), f"unexpected cross-origin asset path: {asset}"
            asset_path = asset if asset.startswith("/") else f"/{asset}"
            client.succeed(f"curl -fsS http://{host}:{port}{asset_path}")
            # Oracle: the normal Host middleware rejects an unlisted host.
            status = client.succeed(
                f"curl -s -o /dev/null -w '%{{http_code}}' "
                f"-H 'Host: untrusted.invalid' http://{host}:{port}/world"
            ).strip()
            assert status == "421", f"{unit} on {host} accepted unexpected Host: {status}"

    # ── Helper: run the Playwright suite, one spec file per fresh server ───
    # The e2eTestRunner is a read-only nix store path; Playwright needs to
    # write test-results/ and playwright-report/ in the working directory.
    # Each run uses a unique directory (/tmp/e2e-{run_id}) to avoid conflicts
    # when the same client runs multiple sequential Playwright invocations.
    #
    # Spec files share their server's store, and the specs assume a fresh
    # one (an empty file list; their files on the first page). So, as the
    # test-e2e check and the justfile recipes do (#229), each spec file gets
    # its own invocation, and the ephemeral server unit is restarted before
    # each one so it starts with an empty store.
    def run_playwright(client, server, unit, port, project, base_url_var, base_url, run_id):
        work_dir = f"/tmp/e2e-{run_id}"
        client.succeed(
            f"cp -r {E2E_RUNNER} {work_dir} && "
            f"chmod -R u+w {work_dir}"
        )
        specs = sorted(
            name
            for name in client.succeed(f"ls {work_dir}/tests").split()
            if name.endswith(".spec.ts")
        )
        assert specs, f"no Playwright spec files in {E2E_RUNNER}/tests"
        for spec in specs:
            server.succeed(f"systemctl restart {unit}")
            server.wait_for_unit(unit)
            server.wait_for_open_port(port)
            wait_for_cross_vm_server(client, server, f"{base_url}/", unit)
            print(f"[id-playwright-e2e] {run_id}: {spec}", flush=True)
            client.succeed(
                f"cd {work_dir} && "
                f"PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1 "
                f"PLAYWRIGHT_BROWSERS_PATH={BROWSERS} "
                f"PLAYWRIGHT_VM_TEST=1 "
                f"{base_url_var}={base_url} "
                f"node node_modules/@playwright/test/cli.js test "
                f"--project={project} tests/{spec} 2>&1"
            )

    # ── Run Chromium tests against both server instances ───────────────────
    run_playwright(
        chromium_client, chromium_server, "id-primary.service", 4173, "chromium",
        "CHROMIUM_BASE_URL", "http://chromium_server:4173",
        "chromium-primary"
    )
    run_playwright(
        chromium_client, chromium_server, "id-secondary.service", 4175, "chromium",
        "CHROMIUM_BASE_URL", "http://chromium_server:4175",
        "chromium-secondary"
    )

    # ── Run Firefox tests against both server instances ────────────────────
    run_playwright(
        firefox_client, firefox_server, "id-primary.service", 4174, "firefox",
        "FIREFOX_BASE_URL", "http://firefox_server:4174",
        "firefox-primary"
    )
    run_playwright(
        firefox_client, firefox_server, "id-secondary.service", 4176, "firefox",
        "FIREFOX_BASE_URL", "http://firefox_server:4176",
        "firefox-secondary"
    )

    # ── Signed world surface (#19744) ──────────────────────────────────────
    # The five world-surface cases (screen grid, keypress, paste, records
    # cursor, resize) run from each browser VM against the signed fixture
    # services above, through the normal verified-release review and
    # accept-once step the spec drives. One invocation per fixture service
    # keeps each signed world fresh, as the signed config requires. The
    # lobby runs above are unchanged; this is not file/iroh equivalence.
    def run_signed_playwright(client, project, base_url, run_id):
        work_dir = f"/tmp/e2e-signed-{run_id}"
        client.succeed(
            f"cp -r {E2E_RUNNER} {work_dir} && "
            f"chmod -R u+w {work_dir} && "
            f"cd {work_dir} && "
            f"PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1 "
            f"PLAYWRIGHT_BROWSERS_PATH={BROWSERS} "
            f"PLAYWRIGHT_VM_TEST=1 "
            f"ID_SIGNED_WORLD_BASE_URL={base_url} "
            f"node node_modules/@playwright/test/cli.js test "
            f"--config signed-world.config.ts --project={project} "
            f"signed-world/world-surface.spec.ts 2>&1"
        )

    run_signed_playwright(
        chromium_client, "chromium", "http://chromium_server:4183", "chromium-primary"
    )
    run_signed_playwright(
        chromium_client, "chromium", "http://chromium_server:4185", "chromium-secondary"
    )
    run_signed_playwright(
        firefox_client, "firefox", "http://firefox_server:4184", "firefox-primary"
    )
    run_signed_playwright(
        firefox_client, "firefox", "http://firefox_server:4186", "firefox-secondary"
    )
  '';
}
