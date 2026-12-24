---
slug: k8s-136-user-namespaces-and-talos-114-image-factory-hardening
title: "Hardening Fleet & Homelab Clusters with Kubernetes 1.36 User Namespaces GA, CEL MutatingAdmissionPolicy & Talos 1.14 Image Factory"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - talos-linux-114-to-115-hypervisor-and-kubernetes-136-dra-user-namespaces-ga-2026.md
---

# Hardening `Fleet` & Homelab Clusters with `Kubernetes 1.36` User Namespaces GA, CEL `MutatingAdmissionPolicy` & `Talos 1.14` Image Factory

## Starter Summary

Applies [`Kubernetes 1.36` (`hostUsers: false` GA, CEL `MutatingAdmissionPolicy` GA, `DRA`) and `Talos 1.14` (Image Factory schematics, container-only edge mode)](talos-linux-114-to-115-hypervisor-and-kubernetes-136-dra-user-namespaces-ga-2026.md) to `Fleet` and homelab clusters.

## Key Questions for `r2` Promotion

1. **Default `hostUsers: false`**: Author a `MutatingAdmissionPolicy` that defaults `hostUsers: false` on untrusted agent pods.
2. **Schematic Pinning**: Version `factory.talos.dev` schematic IDs in Git and automate annual `talosconfig` cert rotation alerts.

## Primary Citations

- [Kubernetes Blog — `Kubernetes v1.36` Release (Apr 22, 2026)](https://kubernetes.io/blog/2026/04/22/kubernetes-v1-36-release/)
