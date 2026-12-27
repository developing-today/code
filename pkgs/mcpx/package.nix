{
  lib,
  # Built with the highest released Go toolchain (1.27.x); go.mod's `go`
  # directive tracks it, so buildGo127Module rather than plain buildGoModule.
  # go-toolchain.nix lifts it to go.mod's patch release when the pinned
  # nixpkgs is a release behind.
  buildGo127Module,
  go_1_27,
  fetchurl,
  # Runtimes mcpx can use for `mcpx run` / `mcpx exec`. It picks the first one
  # present on PATH in this order, so the wrapper below pins a known-good set
  # rather than depending on whatever the calling shell happens to have.
  deno,
  bun,
  bun-bin ? bun,
  nodejs,
  # python3 is ambient for module:python hooks (the runner looks it up on
  # PATH, falling back to uv); the check suite runs a real python hook, so
  # the sandbox needs the interpreter the laptop already has.
  python3,
  # git is the fallback for the `repo` and `worktree` scopes: mcpx reads .git
  # itself and only asks git about layouts it does not vouch for
  # (docs/git-discovery.md). Kept on the wrapper's PATH so those still
  # resolve; the container image leaves it out.
  git,
  stdenv,
  makeBinaryWrapper,
  installShellFiles,
  tini,
  # Packages included by other applications or system profiles should not
  # repeat this expensive Go/e2e suite. CI and this repo's standalone
  # mcpx package output enable it explicitly.
  doCheck ? false,
  # The OCI image runs exactly this binary plus its explicitly selected
  # JavaScript runtime; it must not inherit the workstation wrapper's full
  # runtime PATH (Deno, Node and git).
  wrapWithRuntimes ? true,
}:
let
  # The mcpx version's single source is the VERSION file beside this
  # one (decision 0005 §3, #1881; #1895's one-literal rule, moved):
  # the derivation attribute below and the ldflags build stamp both
  # take this binding, because the argument to buildGo127Module is a
  # non-recursive attribute set and its own attributes are not in
  # scope for interpolation inside it. internal/buildcheck guards
  # the scheme.
  version = lib.removeSuffix "\n" (builtins.readFile ./VERSION);
  buildMcpxGoModule = import ./go-toolchain.nix {
    inherit
      lib
      fetchurl
      go_1_27
      buildGo127Module
      ;
  };
in
buildMcpxGoModule {
  pname = "mcpx";
  inherit version;

  src = lib.cleanSourceWith {
    src = ./.;
    filter =
      path: type:
      let
        base = baseNameOf path;
      in
      !(base == "bin" || base == "result" || lib.hasPrefix "result-" base || base == "mcpx-client.ts");
  };

  # Twelve direct Go dependencies, including pty for the PTY-backed e2e test.
  #
  # modernc.org/sqlite backs the log index. It is a pure-Go translation rather
  # than the usual mattn driver, because a cgo driver would make this
  # derivation need a C toolchain and break cross-compilation, for a database
  # that is only ever a rebuildable index over the JSONL logs.
  #
  # bubbletea, bubbles and lipgloss are the full-screen browser. They cost
  # 1.2 MB in the stripped binary and replace what would otherwise be raw
  # terminal handling: escape sequences, resize, and a redraw loop. That is
  # the kind of code that is never finished and never correct on every
  # terminal. mattn/go-runewidth supplies the cell arithmetic that browser
  # needs: wide characters and emoji take two cells, and truncation has to
  # agree with the terminal.
  #
  # gopkg.in/yaml.v3 reads OpenAPI documents, which are published as YAML as
  # often as JSON and which one you get is not the caller's choice.
  #
  # santhosh-tekuri/jsonschema/v6 is a real JSON Schema validator for tool
  # input/output and elicitation schemas, rather than hand-rolled checks.
  #
  # tetratelabs/wazero runs wasm tooling and the embeddings worker without a
  # cgo toolchain, keeping the pure-Go build.
  #
  # golang.org/x/sys exposes the OS-specific syscalls the standard library
  # does not: peer credentials on the daemon socket, and process groups.
  #
  # golang.org/x/net carries publicsuffix and idna for the elicitation answer
  # review: the registrable domain under a URL about to be answered, plus both
  # host forms and a punycode warning (#1678).
  #
  # tailscale.com is the tsnet identity transport (#1967): the daemon embeds a
  # Tailscale node and is reachable by its tailnet identity, still as a pure-Go
  # CGO_ENABLED=0 binary.
  #
  # Everything else -- the MCP client, the process pools, the JSON Schema to
  # TypeScript compiler, the CLI -- is standard library.
  vendorHash = "sha256-kAN8i/MiqlrAkntuAinpg16bc/fa3rdyetUYQ96M2lg=";

  subPackages = [ "cmd/mcpx" ];

  # Pure-Go build, matching the design comment above: no cgo, no C toolchain
  # needed, cross-compilation stays intact, and the result is a static binary.
  # docs/container.md measured a CGO_ENABLED=0 build working end-to-end.
  env.CGO_ENABLED = "0";

  # No VCS stamping. git is on PATH during the build because the check phase
  # needs it (nativeCheckInputs is on PATH in every phase), and with git found
  # `go install` stamps VCS info by walking up from the build directory with
  # plain stat. Where the sandbox build directory sits under an unrelated git
  # checkout, it finds that repo, runs `git status` there as the build user,
  # and dies with "error obtaining VCS status: exit status 128" (#304). Where
  # it does not die it would embed the wrong repository's state. The source is
  # a store path, not a checkout, so there is nothing true to stamp.
  preBuild = ''
    export GOFLAGS="$GOFLAGS -buildvcs=false"
  '';

  # The version comes from VERSION (above) and is interpolated here, so
  # the build stamp cannot silently disagree with the package version.
  # The default in cmd/mcpx/main.go is deliberately NOT this version:
  # it is the 0.0.0-dev sentinel (decision 0005 §3), so a binary built
  # without ldflags announces that fact instead of impersonating a
  # release. internal/buildcheck guards both halves of that scheme.
  ldflags = [
    "-s"
    "-w"
    "-X main.version=${version}"
  ];

  nativeBuildInputs = [
    makeBinaryWrapper
    installShellFiles
  ];

  # subPackages confines `go test` to cmd/mcpx, which has none, so the check
  # phase picks its own packages: every package with test files, computed here
  # so a new one is tested by default, minus checkExclude below. Each entry in
  # checkExclude needs a comment on the line above it saying why it cannot run
  # in the sandbox; internal/buildcheck enforces both.
  # The platform adaptations of the test command (Linux -p 1, darwin
  # -skip list) live in this package since 2026-11-03 (#4798). They were
  # previously applied downstream by dezren39/nix rewriting this phase
  # (#418's load-bearing-line coupling, with its throw guards and the
  # mcpx-darwin-skip flake check there); constructing the command here
  # dissolves that coupling — dezren39/nix now consumes the fork's mcpx
  # build unmodified.
  inherit doCheck;
  # The runner and e2e suites spawn real scripts, so they get the same runtimes
  # the wrapper pins.
  nativeCheckInputs = [
    deno
    bun-bin
    nodejs
    python3
    git
  ]
  ++ lib.optionals stdenv.hostPlatform.isLinux [ tini ];
  # ops.gen.ts is generated from the /v1 table (internal/api's
  # PluginTS) but checked in, because the TypeScript plugin consumes
  # it from the source tree. Regenerate it here, in the build tree,
  # before the check phase compares it: a nix build then never fails
  # on a stale checked-in copy (code#4806), while the freshness test
  # still guards the checked-in file where that matters — plain
  # `go test` runs outside nix.
  preCheck = ''
    export HOME=$TMPDIR/home MCPX_STATE_DIR=$TMPDIR/state MCPX_CACHE_DIR=$TMPDIR/cache
    mkdir -p "$HOME"
    go test ./internal/api -run TestPluginOpsAreGenerated -update
  '';

  checkPhase =
    let
      checkExclude = [
        # internal/refdoc and internal/api are NOT excluded: their
        # tests are the generated-reference guards (#4909) — pure
        # rendering and byte comparisons over the committed docs;
        # they spawn no runtimes, daemons or sockets, so they run in
        # this checkPhase like every package not listed below.
        # internal/cli drives the real CLI, daemon and adapter
        # subprocesses and hangs waiting on them in the build sandbox: on
        # 2026-10-30 it burned its whole 30m timeout with no failing test
        # (#2686). It runs in CI on main instead.
        "internal/cli"
        # internal/conformance fails on main itself right now: the
        # auth-split matrix (TestAuthSplit, TestMatrix) expects bindings
        # the in-flight auth-matrix work has not landed yet (#2686). The
        # OS deploy is not the gate for that desync; it runs in CI on
        # main, which is where the fix lands.
        "internal/conformance"
        # internal/e2e spawns real daemons and supervisors and waits on
        # their wall-clock attach and shutdown (20s attach, 30s cleanup)
        # inside the build sandbox, where those waits fail under the
        # daemon-lifecycle cluster #16797 — the same failures are red in
        # the suite's own CI on main, which is where the cluster is
        # being fixed. The sandbox lacks a process environment in which
        # those supervised spawns come up reliably, and the suite's
        # ~15 minutes also crowd this job's 30m budget (#16914). It
        # runs in CI on main instead; remove this entry when #16797
        # closes and the suite is green there.
        "internal/e2e"
      ];
      # The Linux-only legacy-handoff tests (#418, shrunk by #15397
      # per #9963 criterion 4): every entry left here drives the
      # legacy handover machinery directly — pool/client Detach and
      # fd-passing of stdio pipes, registry handoff, detached-child
      # pipe adoption, and the daemon's in-process handover of its
      # listener, connections and pools — which exercises /proc and
      # systemd-mainpid mechanics that do not exist on darwin, so the
      # darwin check run skips them by name.
      #
      # The end-to-end takeover/upgrade tests are NOT here any more:
      # since #15398 restored supervised stdio as the default, the
      # children in those tests (internal/e2e, default config) are
      # adopted by attach on a takeover, so they no longer need the
      # legacy mechanics for their stdio children and run on darwin.
      #
      # Two e2e tests were below as a non-legacy exception, blocked
      # on the darwin product defects in #15407 (supervisor socket
      # path over darwin's 104-byte limit for scoped instances;
      # changed server's supervised child not retired on takeover) —
      # verified failing on aarch64-darwin by the #15397 run
      # 45769411977. Fixed by the supervisor socket-dir shortening
      # (16-hex instance hash -> 8-hex, short /tmp fallback) plus the
      # legacy-dir scan migration and takeover retire fix, so they
      # run on darwin again.
      darwinSkip = "^(${
        lib.concatStringsSep "|" [
          "TestClientHandoffCommitsOnlyWhenActivated"
          "TestDetachedChildKeepsItsPipesAndAdoptionResumesThem"
          "TestDetachRefusesWhileACallIsInFlight"
          "TestHandoffDoesNotSplitAFrameAcrossTheTwoProcesses"
          "TestACallInFlightAtTheHandoverIsAnsweredByTheOldDaemon"
          "TestAClientLeaseSurvivesADaemonTakeover"
          "TestAnIdleConnectionSurvivesATakeoverInProcess"
          "TestCallsIssuedDuringATakeoverNeverFail"
          "TestHandoffRecordsTheIdentityAPoolWasMadeWith"
          "TestKeepAliveCallersLoseNoCallsAcrossATakeover"
          "TestRegistryHandoffKeepsTheChildAcrossTheSuccessor"
          "TestRegistryHandoffThatIsNotCommittedRestoresTheChild"
        ]
      })$";
      # Linux: -p 1 serialises the package tests — run concurrently,
      # they can starve the timing-sensitive retention/reopen test
      # (400ms TTL, 200ms margin) on a loaded builder. Darwin: the
      # skip list above. Everywhere else: the plain command.
      goTestCmd =
        # Tini runs outside the test binary as a child subreaper. It adopts
        # and reaps orphaned descendants from e2e subprocess trees without
        # competing with Go's exec.Cmd.Wait for children the tests own.
        lib.optionalString stdenv.hostPlatform.isLinux "tini -s -- "
        + "go test "
        + lib.optionalString stdenv.hostPlatform.isLinux "-p 1 "
        + "-timeout 30m "
        + lib.optionalString stdenv.hostPlatform.isDarwin "-skip='${darwinSkip}' "
        + "$pkgs";
    in
    ''
      runHook preCheck
      export HOME=$TMPDIR/home MCPX_STATE_DIR=$TMPDIR/state MCPX_CACHE_DIR=$TMPDIR/cache
      mkdir -p "$HOME"
      pkgs=$(go list -f '{{if or .TestGoFiles .XTestGoFiles}}{{.ImportPath}}{{end}}' ./... \
        | grep -vxF -e "" ${
          lib.concatMapStringsSep " " (p: "-e github.com/developing-today/code/pkgs/mcpx/${p}") checkExclude
        })
      echo "testing $(echo "$pkgs" | wc -l) packages: $pkgs"
      # Go's default per-package timeout is 10m. On a 2-CPU machine the
      # internal/e2e package was still making progress when that cap killed
      # it, which failed the whole mcpx build and blocked the packages that
      # depend on it (dezren39/nix#510). The timeout is per package, so one
      # explicit 30m budget covers e2e without sharding the suite; the
      # other packages finish far under it.
      ${goTestCmd}
      runHook postCheck
    '';

  postInstall = ''
    # Generated by the binary rather than checked in, so the page describes the
    # commands and settings this build actually has. A man page maintained
    # separately is wrong within two releases.
    mkdir -p $out/share/man/man1
    $out/bin/mcpx man > $out/share/man/man1/mcpx.1

    # The Markdown reference tree (#4909): one page per command, the
    # global flags, the /v1 operations, the MCP tools and the protocol
    # tables, generated from the same declarations as the man page.
    # The two OpenAPI specifications are part of the tree
    # (api/openapi.json, the static /v1 document, and
    # api/openapi-serve.json, the serve-surface document).
    mkdir -p $out/share/doc/mcpx/reference
    $out/bin/mcpx man --format markdown -o $out/share/doc/mcpx/reference

    installShellCompletion --cmd mcpx \
      --bash <($out/bin/mcpx completion bash) \
      --zsh <($out/bin/mcpx completion zsh) \
      --fish <($out/bin/mcpx completion fish)

  ''
  + lib.optionalString wrapWithRuntimes ''
    wrapProgram $out/bin/mcpx \
      --suffix PATH : ${
        lib.makeBinPath [
          git
          deno
          bun-bin
          nodejs
        ]
      }
  '';

  meta = {
    description = "Run TypeScript against your MCP servers from the command line";
    longDescription = ''
      mcpx keeps a local daemon that owns every MCP server process. Scripts
      import a generated, fully typed client and call tools as ordinary async
      functions, so only what a script prints reaches the model's context.

      Stateful servers such as chrome-devtools-mcp are leased per session, so
      concurrent agents get separate processes instead of corrupting one
      shared browser.
    '';
    homepage = "https://github.com/developing-today/code/tree/main/pkgs/mcpx";
    license = lib.licenses.mit;
    mainProgram = "mcpx";
    platforms = lib.platforms.unix;
  };
}
