{
  pkgs,
  ...
}:
{
  microvm = {
    hypervisor = "qemu";
    # hypervisor = "cloud-hypervisor";
    vcpu = 2;
    mem = 1024;
    # console = "tty"; # or try "serial"
    # socket = "prometheus.sock";
    interfaces = [
      {
        type = "tap";
        id = "vm-prometheus";
        mac = "02:22:de:ad:be:ea";
      }
    ];

    shares = [
      {
        source = "/nix/store";
        mountPoint = "/nix/.ro-store";
        tag = "ro-store";
        proto = "virtiofs";
      }
    ];

    volumes = [
      {
        image = "prometheus-var.img";
        mountPoint = "/var";
        size = 8192;
      }
    ];
  };

  # Normal NixOS configuration past this point

  systemd.network.enable = true;

  systemd.network.networks."20-lan" = {
    matchConfig.Type = "ether";
    networkConfig = {
      DHCP = "yes";
      IPv6AcceptRA = true;
    };
  };

  networking = {
    hostName = "prometheus";
    firewall.package = pkgs.nftables;
    #firewall.allowedTCPPorts = [9090];
    nftables.enable = true;
  };

  services.prometheus = {
    enable = true;

    # TSDB size cap, right-sized for the 8192 MB /var volume above (#24831):
    # retention.size = 5GB leaves ~3.2 GB (~39%) of the volume outside the
    # TSDB budget for the space Prometheus needs next to the retained
    # blocks: transient compaction coexistence (budgeted at up to 10% of
    # retained data) and the 2-hour WAL / chunks_head peaks, plus the rest
    # of /var. Without an explicit cap Prometheus fills the volume until
    # the time-based retention (15d default) happens to win.
    # Backups of this TSDB must use the snapshot API
    # (POST /api/v1/admin/tsdb/snapshot, requires --web.enable-admin-api)
    # or exclude wal/, chunks_head/ and wbl/ from the copy: a raw copy of
    # the live WAL/head is not a consistent backup.
    extraFlags = [
      "--storage.tsdb.retention.size=5GB"
    ];
  };

  system.stateVersion = "26.11";
}
