# Starter Draft: Talos 1.15 P-384 / ML-DSA Rotation & CIS v2.0.0 Audit for Homelab

- **Slug**: `talos-115-p384-ml-dsa-rotation-and-cis-v2-audit-for-homelab-starter`
- **Category**: Talos Linux PKI & Compliance Operations
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Talos Linux 1.15 Post-Quantum Cryptography (`P-384`, `ML-DSA`, `X25519MLKEM768`) & CIS Benchmark v2.0.0 (Dec 2026 Refresh)](./talos-linux-115-post-quantum-ca-p384-ml-dsa-and-cis-v2-2026-refresh.md)
  - [Omni 1.15 Host Pools, etcd CA Rotation & SideroLink PSK Starter](./omni-115-host-pools-etcd-ca-rotation-and-siderolink-psk-starter.md)
- **Tracking**: `Refs #20785`

## Seed Notes & Actionable Checklist

1. **P-384 Baseline First**: Rotate existing Talos clusters to `P-384` via `talosctl rotate-ca` and `talosctl rotate-ca --etcd`, tracking the unrotated `P-256` Aggregator CA as an explicit compliance exception until upstream adds rotation support.
2. **Gate ML-DSA on Uniform `1.15+`**: Only test `--with-pqc` (`ML-DSA-65`) on a staging cluster where every node and `talosctl` binary is `>= 1.15`.
3. **Automate CIS v2.0.0 Checks**: Run `talosctl get securitystate` to confirm Trusted Boot (Secure Boot + TPM PCR 7), enable rebootless `KmsgLogConfig`, and keep maintenance-mode nodes behind Omni/SideroLink PSK.
