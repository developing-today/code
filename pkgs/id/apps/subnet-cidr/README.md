# Subnet, CIDR and IPv6 Calculator

Enter `subnet 192.168.1.0 26` to describe an IPv4 subnet: network, netmask, wildcard mask, broadcast, total and usable host counts, and the first and last usable addresses. A /26 spans 64 addresses, so 192.168.1.0/26 broadcasts at 192.168.1.63 with 62 usable hosts. Enter `split 192.168.1.0 24 26` to split a subnet into the subnets of a longer prefix (at most four bits longer): a /24 splits into four /26s stepping by 64.

Addresses are dotted quads with octets from 0 to 255 and prefixes from 0 to 32. Invalid entries leave the previous result intact. This slice covers IPv4 subnetting and splitting; IPv6 compression/expansion and CIDR aggregation remain for a follow-up slice.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
