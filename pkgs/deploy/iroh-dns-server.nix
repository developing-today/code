# Self-hosted pkarr/DNS server binary + loopback config - issue #14719, slice 3.
#
# iroh-dns-server takes its config at a path (--config), and the
# generic systemd renderer only runs the package's entryPoint with
# fixed args, so the registration config rides inside this derivation
# next to the binary, mirroring iroh-relay.nix. The bundled config
# (iroh-dns-server.toml) binds the DNS and pkarr HTTP planes to
# loopback and carries the upstream example origin names as
# placeholders: the real zone names are chosen by the publication
# slice (#14717) and set at activation time. No secrets, no live
# DNS state: the server stores only signed public pkarr packets.
{
  runCommand,
  makeWrapper,
  irohDnsServerPkg,
}:
runCommand "iroh-dns-server-loopback-0.1.0"
  {
    nativeBuildInputs = [ makeWrapper ];
    meta = {
      description = "Self-hosted pkarr/DNS server, loopback registration config (fleet transport pilot)";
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
