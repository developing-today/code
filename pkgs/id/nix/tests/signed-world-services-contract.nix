# Oracle: the VM topology must add four isolated signed fixture processes while
# retaining all four existing lobby instances. Pure evaluation: no VM or build.
let
  module = import ./playwright-e2e-test.nix;
  args = {
    idPackage = "/test/id";
    e2eTestRunner = "/test/e2e";
    playwrightBrowsers = "/test/browsers";
    signedWorldFixture = "/test/signed-fixture";
  };
  # Keep the test evaluable before the new fixture parameter exists: the red
  # result must be the missing services assertion, not an argument error.
  test = module (builtins.intersectAttrs (builtins.functionArgs module) args);
  servers = [
    {
      name = "chromium_server";
      ports = [
        4183
        4185
      ];
      lobbyPorts = [
        4173
        4175
      ];
    }
    {
      name = "firefox_server";
      ports = [
        4184
        4186
      ];
      lobbyPorts = [
        4174
        4176
      ];
    }
  ];
  checkServer =
    server:
    let
      node = test.nodes.${server.name} { };
      services = node.systemd.services or { };
      fixtures = map (suffix: services.${"signed-world-" + suffix} or null) [
        "primary"
        "secondary"
      ];
    in
    assert builtins.all (fixture: fixture != null) fixtures;
    assert
      builtins.genList (
        index:
        let
          fixture = builtins.elemAt fixtures index;
          port = builtins.elemAt server.ports index;
        in
        assert
          fixture.serviceConfig.ExecStart
          == "/test/signed-fixture/bin/signed_world_e2e ${toString port} screen --bind 0.0.0.0 --allowed-host ${server.name}";
        assert fixture.serviceConfig.DynamicUser;
        assert fixture.serviceConfig.PrivateTmp;
        assert fixture.wantedBy == [ "multi-user.target" ];
        assert builtins.elem port node.networking.firewall.allowedTCPPorts;
        true
      ) 2 == [
        true
        true
      ];
    assert node.services.id.package == "/test/id";
    assert node.services.id.instances.primary.port == builtins.elemAt server.lobbyPorts 0;
    assert node.services.id.instances.secondary.port == builtins.elemAt server.lobbyPorts 1;
    assert
      node.services.id.instances.primary.extraArgs == node.services.id.instances.secondary.extraArgs;
    true;
in
assert builtins.all checkServer servers;
{
  success = true;
  signedFixtures = 4;
  existingLobbies = 4;
}
