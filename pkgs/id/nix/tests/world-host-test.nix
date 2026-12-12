# NixOS VM test for a deployed world host (#10697, P5 of the hosted-worlds
# v1 design): one `id serve --world-host` instance under the NixOS module,
# driven by the operator CLI over its control socket as root.
#
# Usage:
#   pkgs.testers.runNixOSTest (import ./world-host-test.nix { inherit idPackage; })
{ idPackage }:
{
  name = "id-world-host";

  nodes.server =
    { ... }:
    {
      imports = [ ../id-module.nix ];

      # A test token only: a real deployment keeps this file out of the store.
      environment.etc."id-world.env".text = "ID_WORLD_ADMIN_TOKEN=vm-test-admin-token\n";

      services.id = {
        package = idPackage;
        instances.primary = {
          enable = true;
          web = false;
          noRelay = true;
          noGossip = true;
          noMdns = true;
          environmentFile = "/etc/id-world.env";
          world = {
            enable = true;
            host = true;
          };
        };
        instances.secondary = {
          enable = true;
          web = false;
          noRelay = true;
          noGossip = true;
          noMdns = true;
          environmentFile = "/etc/id-world.env";
          extraArgs = [
            "--world-name"
            "spare"
          ];
          world = {
            enable = true;
            host = true;
          };
        };
      };

      environment.systemPackages = [ idPackage ];
    };

  # 900: the power-cut scenario below reboots the node once.
  globalTimeout = 900;

  testScript = ''
    import json

    ROOT = "/var/lib/id-primary/.id-worlds"
    SECONDARY_ROOT = "/var/lib/id-secondary/.id-worlds"

    def state(world, root=ROOT):
        seen = json.loads(server.succeed(f"id host inspect {root} {world} --json"))
        return seen["state"]

    def wait_for_node(root=ROOT, unit="id-primary.service"):
        server.wait_for_unit(unit)
        server.wait_until_succeeds(f"test -S {root}/host.sock", timeout=120)

    start_all()
    wait_for_node()
    # Keep the second root available as a real NixOS service, but stop it
    # while primary-only power-cut recovery is under test.
    server.systemctl("stop", "id-secondary.service")

    # The default world opens at startup and is recorded live.
    census = json.loads(server.succeed(f"id host list {ROOT} --json"))
    assert [w["name"] for w in census["worlds"]] == ["lobby"], census
    assert state("lobby") == "live"

    # A second host on the same data root is refused while the node answers.
    server.fail(f"timeout 30 id host run {ROOT}")

    # The node exports a live world with its own host key.
    server.succeed(f"id host export {ROOT} lobby /var/lib/id-primary/lobby.idworld")
    server.succeed("test -s /var/lib/id-primary/lobby.idworld")

    # Operator acts reach the serving node: stop, operator-only wake, start.
    server.succeed(f"id host stop {ROOT} lobby --actor vm-operator")
    assert state("lobby") == "asleep"
    server.succeed(f"id host wake-mode {ROOT} lobby operator")
    server.succeed(f"id host start {ROOT} lobby --actor vm-operator")
    assert state("lobby") == "live"
    seen = json.loads(server.succeed(f"id host inspect {ROOT} lobby --json"))
    assert seen["history"][-1]["actor"] == "vm-operator", seen

    # Archive needs the world asleep, then refuses a start until restored.
    server.fail(f"id host archive {ROOT} lobby")
    server.succeed(f"id host stop {ROOT} lobby")
    server.succeed(f"id host archive {ROOT} lobby")
    server.fail(f"id host start {ROOT} lobby")
    server.succeed(f"id host restore {ROOT} lobby")
    server.succeed(f"id host start {ROOT} lobby")

    # Worlds recorded live come back live after a restart.
    server.succeed(f"id host pin {ROOT} lobby")
    server.systemctl("restart id-primary.service")
    wait_for_node()
    assert state("lobby") == "live"
    seen = json.loads(server.succeed(f"id host inspect {ROOT} lobby --json"))
    assert seen["pinned"] is True, seen

    # A world the operator stopped stays asleep across a restart, even the
    # default world, and the node still comes up.
    server.succeed(f"id host stop {ROOT} lobby")
    server.systemctl("restart id-primary.service")
    wait_for_node()
    assert state("lobby") == "asleep"
    server.succeed(f"id host start {ROOT} lobby")
    assert state("lobby") == "live"

    # The public/private split (#10697): the operator plane is the
    # filesystem socket alone — the node opens no TCP listener at all,
    # so nothing behind the public endpoint is reachable over the
    # network.
    listeners = server.succeed(
        "cat /proc/net/tcp /proc/net/tcp6 2>/dev/null | awk '$4 == \"0A\" {n++} END {print n+0}'"
    )
    assert int(listeners.strip()) == 0, listeners

    # Simulated power cut (#10697, design §5): a live world returns live.
    # Flush acknowledged journal and node-store writes before cutting power;
    # the recovery oracle concerns completed writes, not an in-flight device
    # cache flush.
    server.succeed("sync")
    server.crash()
    server.start()
    wait_for_node()
    server.systemctl("stop", "id-secondary.service")
    assert state("lobby") == "live"

    # An asleep world remains asleep across an unclean termination; the
    # operator path still works after the host returns.
    server.succeed(f"id host stop {ROOT} lobby")
    assert state("lobby") == "asleep"
    server.succeed("sync")
    server.crash()
    server.start()
    wait_for_node()
    assert state("lobby") == "asleep"
    server.succeed(f"id host start {ROOT} lobby")
    assert state("lobby") == "live"
    server.succeed(f"id host stop {ROOT} lobby")
    assert state("lobby") == "asleep"

    # Copy-in while asleep (#10697): preserve the world name encoded in
    # its journal while copying it to a separate host root. The copied
    # directory is not a world until the destination operator adopts it;
    # then it lists, starts, serves and stops by the runbook steps.
    server.systemctl("stop", "id-primary.service")
    server.systemctl("start", "id-secondary.service")
    wait_for_node(SECONDARY_ROOT, "id-secondary.service")
    census = json.loads(server.succeed(f"id host list {SECONDARY_ROOT} --json"))
    assert [w["name"] for w in census["worlds"]] == ["spare"], census
    server.succeed(f"cp -a {ROOT}/lobby {SECONDARY_ROOT}/lobby")
    server.succeed(f"id host adopt {SECONDARY_ROOT} lobby --actor vm-operator")
    census = json.loads(server.succeed(f"id host list {SECONDARY_ROOT} --json"))
    assert [w["name"] for w in census["worlds"]] == ["lobby", "spare"], census
    assert state("lobby", SECONDARY_ROOT) == "asleep"
    seen = json.loads(server.succeed(f"id host inspect {SECONDARY_ROOT} lobby --json"))
    assert seen["history"][-1]["actor"] == "vm-operator", seen
    server.succeed(f"id host start {SECONDARY_ROOT} lobby --actor vm-operator")
    assert state("lobby", SECONDARY_ROOT) == "live"
    server.succeed(f"id host stop {SECONDARY_ROOT} lobby")
    assert state("lobby", SECONDARY_ROOT) == "asleep"
  '';
}
