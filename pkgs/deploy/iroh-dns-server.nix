# Self-hosted pkarr/DNS server binary + fleet-zone config - issue #14719.
#
# iroh-dns-server takes its config at a path (--config), and the
# generic systemd renderer only runs the package's entryPoint with
# fixed args, so the registration config rides inside this derivation
# next to the binary, mirroring iroh-relay.nix. The bundled config
# (iroh-dns-server.toml) binds DNS and pkarr HTTP to loopback while
# naming the `pkarr.security.cab` origin. The existing sandbox-link
# Tunnel serves that hostname over HTTP/DoH. No private keys or DNS
# credentials are stored; the server holds only signed public packets.
{
  runCommand,
  makeWrapper,
  irohDnsServerPkg,
}:
runCommand "iroh-dns-server-pkarr-zone-0.1.0"
  {
    nativeBuildInputs = [ makeWrapper ];
    meta = {
      description = "Self-hosted pkarr/DNS server, pkarr.security.cab origin behind the sandbox-link tunnel";
      mainProgram = "iroh-dns-server";
    };
  }
  ''
    mkdir -p $out/bin $out/etc/iroh-dns-server
    cp ${./iroh-dns-server.toml} $out/etc/iroh-dns-server/dns.toml
    makeWrapper ${irohDnsServerPkg}/bin/iroh-dns-server $out/bin/iroh-dns-server \
      --add-flags --config \
      --add-flags "$out/etc/iroh-dns-server/dns.toml"
  ''
