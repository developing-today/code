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
  browser ? "all",
}:
assert builtins.elem browser [
  "all"
  "chromium"
  "firefox"
];
let
  includeChromium = browser == "all" || browser == "chromium";
  includeFirefox = browser == "all" || browser == "firefox";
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

  # Loopback HTTP/WebSocket proxy on each client VM so browsers load the signed
  # world from http://127.0.0.1:<port> (a W3C Secure Context with crypto.subtle)
  # while keeping the server's strict --allowed-host and Origin checks intact.
  signedLoopbackProxy =
    pkgs: port: targetHost:
    let
      proxyScript = pkgs.writeText "signed-world-loopback-proxy.js" ''
        "use strict";
        const http = require("node:http");
        const net = require("node:net");

        const port = Number(process.argv[2]);
        const targetHost = process.argv[3];
        if (!Number.isInteger(port) || port < 1 || port > 65535 || !targetHost) {
          throw new Error("usage: signed-world-loopback-proxy.js <port> <target-host>");
        }

        const localOrigin = "http://127.0.0.1:" + port;
        const targetAuthority = targetHost + ":" + port;
        const targetOrigin = "http://" + targetAuthority;

        function rewriteOrigin(value) {
          return value === localOrigin ? targetOrigin : value;
        }

        const server = http.createServer((req, res) => {
          const headers = { ...req.headers, host: targetAuthority };
          if (typeof headers.origin === "string") {
            headers.origin = rewriteOrigin(headers.origin);
          }
          const upstream = http.request(
            {
              hostname: targetHost,
              port,
              path: req.url,
              method: req.method,
              headers,
            },
            (upstreamRes) => {
              const resHeaders = { ...upstreamRes.headers };
              if (
                typeof resHeaders.location === "string" &&
                resHeaders.location.startsWith(targetOrigin + "/")
              ) {
                resHeaders.location =
                  localOrigin + resHeaders.location.slice(targetOrigin.length);
              }
              res.writeHead(upstreamRes.statusCode || 502, resHeaders);
              upstreamRes.pipe(res);
            },
          );
          upstream.on("error", (err) => {
            if (!res.headersSent) {
              res.writeHead(502, { "content-type": "text/plain" });
            }
            res.end("upstream error: " + err.message + "\n");
          });
          req.on("aborted", () => upstream.destroy());
          req.pipe(upstream);
        });

        server.on("upgrade", (req, clientSocket, head) => {
          const upstream = net.connect(port, targetHost, () => {
            const lines = [req.method + " " + req.url + " HTTP/1.1"];
            for (let i = 0; i < req.rawHeaders.length; i += 2) {
              const name = req.rawHeaders[i];
              let value = req.rawHeaders[i + 1];
              const lower = name.toLowerCase();
              if (lower === "host") {
                value = targetAuthority;
              } else if (lower === "origin") {
                value = rewriteOrigin(value);
              }
              lines.push(name + ": " + value);
            }
            upstream.write(lines.join("\r\n") + "\r\n\r\n");
            if (head && head.length > 0) upstream.write(head);
            upstream.pipe(clientSocket);
            clientSocket.pipe(upstream);
          });
          const teardown = () => {
            upstream.destroy();
            clientSocket.destroy();
          };
          upstream.on("error", teardown);
          clientSocket.on("error", teardown);
        });

        server.listen(port, "127.0.0.1");
      '';
    in
    {
      description = "Loopback secure-context proxy for signed world test fixture";
      wantedBy = [ "multi-user.target" ];
      serviceConfig = {
        ExecStart = "${pkgs.nodejs}/bin/node ${proxyScript} ${toString port} ${targetHost}";
        DynamicUser = true;
        PrivateTmp = true;
      };
    };

  # World E2E (#1322): the world-surface spec joins the lobby world, so every
  # server instance hosts it with the roc-screen fixture program and the same
  # guest-invite admin token the spec expects by default
  # (ID_E2E_WORLD_ADMIN_TOKEN, see pkgs/id/e2e/playwright.config.ts).
  worldModule = ../../examples/roc-screen/roc-screen.wasm;
  worldExtraArgs = [
    "--world"
    "--world-admin-token"
    "e2e-world-admin-token"
    "--world-module"
    "/etc/id-e2e/roc-screen.wasm"
  ];
  # `id serve` defaults --bind to 127.0.0.1 (loopback-only), so cross-VM
  # clients (chromium_client / firefox_client) cannot reach the server VMs
  # unless each instance explicitly binds 0.0.0.0.
  serverExtraArgs = [
    "--bind"
    "0.0.0.0"
  ]
  ++ worldExtraArgs;
in
{
  name = if browser == "all" then "id-playwright-e2e" else "id-playwright-e2e-${browser}";

  # ── Server & client nodes (optionally filtered by browser) ───────────────
  nodes =
    (if includeChromium then {
      chromium_server =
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
              extraArgs = serverExtraArgs;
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
              extraArgs = serverExtraArgs;
            };
          };
        };

      chromium_client =
        { pkgs, ... }:
        {
          environment.systemPackages = [
            pkgs.nodejs
            pkgs.curl
          ];

          systemd.services.signed-world-loopback-primary = signedLoopbackProxy pkgs 4183 "chromium_server";
          systemd.services.signed-world-loopback-secondary = signedLoopbackProxy pkgs 4185 "chromium_server";

          # Chromium needs resources for rendering
          virtualisation.memorySize = 4096;
          virtualisation.cores = if browser == "all" then 2 else 4;
        };
    } else { })
    // (if includeFirefox then {
      firefox_server =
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
              extraArgs = serverExtraArgs;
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
              extraArgs = serverExtraArgs;
            };
          };
        };

      firefox_client =
        { pkgs, ... }:
        {
          environment.systemPackages = [
            pkgs.nodejs
            pkgs.curl
          ];

          systemd.services.signed-world-loopback-primary = signedLoopbackProxy pkgs 4184 "firefox_server";
          systemd.services.signed-world-loopback-secondary = signedLoopbackProxy pkgs 4186 "firefox_server";

          # Firefox needs resources for rendering
          virtualisation.memorySize = 4096;
          virtualisation.cores = if browser == "all" then 2 else 4;
        };
    } else { });

  globalTimeout = 3600; # 60 minutes: 4 lobby Playwright runs plus 4 signed world-surface runs (#19744)

  testScript = ''
    E2E_RUNNER = "${e2eTestRunner}"
    BROWSERS = "${playwrightBrowsers}"

    # ── Wait for all server instances ──────────────────────────────────────
    start_all()

    ${if includeChromium then ''
    chromium_server.wait_for_unit("id-primary.service")
    chromium_server.wait_for_unit("id-secondary.service")
    chromium_server.wait_for_open_port(4173)
    chromium_server.wait_for_open_port(4175)
    '' else ""}
    ${if includeFirefox then ''
    firefox_server.wait_for_unit("id-primary.service")
    firefox_server.wait_for_unit("id-secondary.service")
    firefox_server.wait_for_open_port(4174)
    firefox_server.wait_for_open_port(4176)
    '' else ""}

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

    ${if includeChromium then ''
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
    '' else ""}
    ${if includeFirefox then ''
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
    '' else ""}

    # Signed fixture startup is checked from the separate browser VMs, not
    # inside the build sandbox. Each process installs its own freshly signed
    # bundle/trust key before serving. This is HTTP smoke, not consent proof.
    for client, server, host, ports in [
        ${if includeChromium then ''(chromium_client, chromium_server, "chromium_server", [4183, 4185]),'' else ""}
        ${if includeFirefox then ''(firefox_client, firefox_server, "firefox_server", [4184, 4186]),'' else ""}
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
            assert asset.startswith("/assets/") and ".." not in asset.split("/"), (
                f"unexpected asset path: {asset}"
            )
            client.succeed(f"curl -fsS http://{host}:{port}{asset}")
            # Oracle: the normal Host middleware rejects an unlisted host.
            status = client.succeed(
                f"curl -s -o /dev/null -w '%{{http_code}}' "
                f"-H 'Host: untrusted.invalid' http://{host}:{port}/world"
            ).strip()
            assert status == "421", f"{unit} on {host} accepted unexpected Host: {status}"
            proxy_unit = f"signed-world-loopback-{suffix}.service"
            client.wait_for_unit(proxy_unit)
            client.wait_for_open_port(port)
            client.wait_until_succeeds(
                f"curl -sf http://127.0.0.1:{port}/world",
                timeout=READINESS_PROBE_DEADLINE_SECONDS,
            )

    # ── Helper: copy test runner to writable dir and run Playwright ────────
    # The e2eTestRunner is a read-only nix store path; Playwright needs to
    # write test-results/ and playwright-report/ in the working directory.
    # Each run uses a unique directory (/tmp/e2e-{run_id}) to avoid conflicts
    # when the same client runs multiple sequential Playwright invocations.
    #
    # NOTE (#229): playwright.config.ts isolates browsers, not spec files.
    # Running all specs against one shared ephemeral server lets earlier specs
    # populate /files and push later alphabetically named files past page 1
    # (DEFAULT_PER_PAGE = 50). Match flake.nix (test-e2e) and justfile
    # (test-e2e*) by restarting the ephemeral server unit before each spec
    # file and invoking Playwright with that single spec.
    def run_playwright(client, server, unit, port, project, base_url_var, base_url, run_id):
        import shlex

        work_dir = f"/tmp/e2e-{run_id}"
        client.succeed(f"cp -r {E2E_RUNNER} {work_dir} && chmod -R u+w {work_dir}")
        spec_output = client.succeed(f"cd {work_dir} && ls -1 tests/*.spec.ts")
        specs = [line.strip() for line in spec_output.splitlines() if line.strip()]
        assert specs, f"[id-playwright-e2e] {run_id}: no spec files found in {work_dir}/tests"

        failed_specs = []
        for idx, spec in enumerate(specs, start=1):
            print(
                f"[id-playwright-e2e] {run_id} [{idx}/{len(specs)}]: "
                f"restarting {unit} on {server.name} before {spec}",
                flush=True,
            )
            server.succeed(f"systemctl restart {unit}")
            server.wait_for_unit(unit)
            server.wait_for_open_port(port)
            wait_for_cross_vm_server(client, server, f"{base_url}/", unit)

            quoted_spec = shlex.quote(spec)
            status, output = client.execute(
                f"cd {work_dir} && "
                f"rm -rf test-results && "
                f"PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1 "
                f"PLAYWRIGHT_BROWSERS_PATH={BROWSERS} "
                f"PLAYWRIGHT_VM_TEST=1 "
                f"{base_url_var}={base_url} "
                f"node node_modules/@playwright/test/cli.js test "
                f"--project={project} {quoted_spec} 2>&1",
            )
            if status != 0:
                failed_specs.append((spec, status))
                print(
                    f"--- [id-playwright-e2e] {run_id} failed spec: {spec} (exit {status}) ---\n"
                    f"{output}\n"
                    f"--- end {spec} ---",
                    flush=True,
                )
                ctx_files = client.execute(
                    f"find {work_dir}/test-results -name 'error-context.md' -type f | sort",
                    check_return=False,
                )[1].strip()
                for ctx in ctx_files.splitlines():
                    ctx = ctx.strip()
                    if not ctx:
                        continue
                    ctx_body = client.execute(
                        f"cat {shlex.quote(ctx)}", check_return=False
                    )[1]
                    print(
                        f"--- [id-playwright-e2e] {run_id} error-context: {ctx} ---\n"
                        f"{ctx_body}\n"
                        f"--- end {ctx} ---",
                        flush=True,
                    )
            else:
                print(
                    f"[id-playwright-e2e] {run_id} [{idx}/{len(specs)}]: {spec} passed",
                    flush=True,
                )

        if failed_specs:
            summary = ", ".join(f"{spec} (exit {code})" for spec, code in failed_specs)
            raise AssertionError(
                f"[id-playwright-e2e] {run_id} failed {len(failed_specs)}/{len(specs)} "
                f"spec(s): {summary}"
            )

    # ── Run Chromium tests against both server instances ───────────────────
    ${if includeChromium then ''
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
    '' else ""}

    # ── Run Firefox tests against both server instances ────────────────────
    ${if includeFirefox then ''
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
    '' else ""}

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

    ${if includeChromium then ''
    run_signed_playwright(
        chromium_client, "chromium", "http://127.0.0.1:4183", "chromium-primary"
    )
    run_signed_playwright(
        chromium_client, "chromium", "http://127.0.0.1:4185", "chromium-secondary"
    )
    '' else ""}
    ${if includeFirefox then ''
    run_signed_playwright(
        firefox_client, "firefox", "http://127.0.0.1:4184", "firefox-primary"
    )
    run_signed_playwright(
        firefox_client, "firefox", "http://127.0.0.1:4186", "firefox-secondary"
    )
    '' else ""}
  '';
}
