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

  # Loopback HTTP/WebSocket proxy for the worker and signed suites. Load the signed
  # world from http://127.0.0.1:<port> (a W3C Secure Context with crypto.subtle)
  # while keeping the server's strict --allowed-host and Origin checks intact.
  loopbackProxy =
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
      description = "Loopback secure-context proxy for ID browser tests";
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

          systemd.services.worker-loopback-primary = loopbackProxy pkgs 4173 "chromium_server";
          systemd.services.worker-loopback-secondary = loopbackProxy pkgs 4175 "chromium_server";
          systemd.services.signed-world-loopback-primary = loopbackProxy pkgs 4183 "chromium_server";
          systemd.services.signed-world-loopback-secondary = loopbackProxy pkgs 4185 "chromium_server";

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

          systemd.services.worker-loopback-primary = loopbackProxy pkgs 4174 "firefox_server";
          systemd.services.worker-loopback-secondary = loopbackProxy pkgs 4176 "firefox_server";
          systemd.services.signed-world-loopback-primary = loopbackProxy pkgs 4184 "firefox_server";
          systemd.services.signed-world-loopback-secondary = loopbackProxy pkgs 4186 "firefox_server";

          # Firefox needs resources for rendering
          virtualisation.memorySize = 4096;
          virtualisation.cores = if browser == "all" then 2 else 4;
        };
    } else { });

  globalTimeout = 3600; # 60 minutes: 4 lobby Playwright runs plus 4 signed world-surface runs (#19744)

  testScript = ''
    E2E_RUNNER = "${e2eTestRunner}"
    BROWSERS = "${playwrightBrowsers}"
    ID_BIN = "${idPackage}/bin/id"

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

    # All commands for a client share the NixOS driver's shell connection.
    # Start the two isolated Playwright processes *inside* that VM so no
    # Python threads read or write the same driver socket concurrently.
    import shlex

    def run_pair(client, commands):
        primary, secondary = commands
        pair = (
            f"({primary}) </dev/null >/tmp/e2e-primary.log 2>&1 & p=$!; "
            f"({secondary}) </dev/null >/tmp/e2e-secondary.log 2>&1 & s=$!; "
            "a=0; b=0; wait \"$p\" || a=$?; wait \"$s\" || b=$?; "
            "printf '%s %s\\n' \"$a\" \"$b\""
        )
        result = client.succeed(f"bash -c {shlex.quote(pair)}")
        a, b = map(int, result.split())
        return a, b

    def run_suites(client, server, project, lobby_ports, signed_ports):
        # Oracle: a failure in one child cannot hide or cancel its peer.
        assert run_pair(client, ["exit 17", "exit 23"]) == (17, 23)
        labels = ["primary", "secondary"]
        work = {}
        for label in labels:
            for kind in ["lobby", "signed"]:
                path = f"/tmp/e2e-{kind}-{project}-{label}"
                client.succeed(f"cp -r {E2E_RUNNER} {path} && chmod -R u+w {path}")
                work[kind, label] = path
        specs = client.succeed(
            f"cd {work['lobby', 'primary']} && ls -1 tests/*.spec.ts"
        ).splitlines()
        assert specs, f"[id-playwright-e2e] no {project} specs"
        failures = []

        def play(kind, spec, environments):
            commands = []
            for label, env in zip(labels, environments, strict=True):
                commands.append(
                    f"cd {work[kind, label]} && rm -rf test-results && "
                    f"PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1 "
                    f"PLAYWRIGHT_BROWSERS_PATH={BROWSERS} "
                    f"PLAYWRIGHT_VM_TEST=1 {env} "
                    f"node node_modules/@playwright/test/cli.js test "
                    f"--fail-on-flaky-tests --project={project} {spec}"
                )
            statuses = run_pair(client, commands)
            for label, status in zip(labels, statuses, strict=True):
                run_id = f"{kind}-{project}-{label}"
                print(f"[id-playwright-e2e] {run_id} {spec} exit {status}", flush=True)
                if status == 0:
                    # Record the actual count and wall time from each child.
                    # A recovered retry is a failure, not a clean pass.
                    summary = client.succeed(f"tail -n 2 /tmp/e2e-{label}.log")
                    print(f"[id-playwright-e2e] {run_id} {summary.strip()}", flush=True)
                    continue
                failures.append(f"{run_id} {spec} (exit {status})")
                output = client.succeed(f"cat /tmp/e2e-{label}.log")
                print(f"--- {run_id} failed spec: {spec} ---\n{output}", flush=True)
                contexts = client.execute(
                    f"find {work[kind, label]}/test-results -name 'error-context.md' -type f | sort",
                    check_return=False,
                )[1]
                for ctx in contexts.splitlines():
                    details = client.execute(f"cat {shlex.quote(ctx)}", check_return=False)[1]
                    print(f"--- {run_id} error-context: {ctx} ---\n{details}", flush=True)

        # #229: lobby data persists between specs. Restart both ephemeral
        # services, then finish both clients before the next restart.
        for idx, spec in enumerate(specs, start=1):
            print(f"[id-playwright-e2e] {project} [{idx}/{len(specs)}] {spec}", flush=True)
            server.succeed("systemctl restart id-primary.service id-secondary.service")
            environments = []
            for label, port in zip(labels, lobby_ports, strict=True):
                unit = f"id-{label}.service"
                url = f"http://{project}_server:{port}"
                server.wait_for_unit(unit)
                server.wait_for_open_port(port)
                wait_for_cross_vm_server(client, server, f"{url}/", unit)
                # The offline suites stop their own client-local servers.
                # Use separate port ranges in each concurrently running copy.
                # The worker activation case also needs a secure origin for
                # its regular lobby. Forward it to the same remote instance.
                extra = ""
                if spec in ("tests/offline-drafts.spec.ts", "tests/offline-service-worker.spec.ts"):
                    base = 4300 if label == "primary" else 4400
                    extra = f"ID_E2E_BIN={ID_BIN} TEST_PORT={base} "
                if spec == "tests/offline-service-worker.spec.ts":
                    url = f"http://127.0.0.1:{port}"
                    wait_for_cross_vm_server(client, server, f"{url}/", unit)
                environments.append(f"{extra}{project.upper()}_BASE_URL={url}")
            play("lobby", shlex.quote(spec), environments)

        # Each signed service receives one fresh, isolated suite via its
        # own secure loopback proxy. Neither shares the lobby state.
        play(
            "signed",
            "--config signed-world.config.ts signed-world/world-surface.spec.ts",
            [f"ID_SIGNED_WORLD_BASE_URL=http://127.0.0.1:{port}" for port in signed_ports],
        )
        if failures:
            raise AssertionError("[id-playwright-e2e] failed: " + ", ".join(failures))

    ${if includeChromium then ''
    run_suites(chromium_client, chromium_server, "chromium", [4173, 4175], [4183, 4185])
    '' else ""}
    ${if includeFirefox then ''
    run_suites(firefox_client, firefox_server, "firefox", [4174, 4176], [4184, 4186])
    '' else ""}
  '';
}
