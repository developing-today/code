---
title: "Workers VPC + Hyperdrive vs. D1 Sessions Routing for Launchpad & Fleet (Starter)"
lane: "databases-authz-infra"
batch: "lane4-b065"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
tags:
  - "starter"
  - "cloudflare"
  - "workers-vpc"
  - "hyperdrive"
  - "d1"
  - "launchpad"
---

# Workers VPC + Hyperdrive vs. D1 Sessions Routing for `launchpad` & `fleet` (Starter)

> **Status**: `r1` starter draft seeded from [Cloudflare Workers VPC, Hyperdrive Private Databases & D1 Sessions Global Read Replication (2026)](./cloudflare-workers-vpc-hyperdrive-and-d1-sessions-consistency-2026.md).

## Problem Statement

`launchpad` and `fleet` edge Workers need low-latency global reads alongside private access to backend Postgres clusters in GCP or the homelab without opening public database ports ([Connect Hyperdrive via Workers VPC](https://developers.cloudflare.com/hyperdrive/configuration/connect-to-private-database-vpc/), [Cloudflare D1 Global Read Replication](https://developers.cloudflare.com/d1/best-practices/read-replication/)).

## Starter Routing Checklist

- Stand up redundant `cloudflared` tunnels + a reusable TCP VPC Service (`cf workers-vpc services create --type tcp --app-protocol postgresql`) backed by TLS-enforced Postgres for Hyperdrive pooling.
- Enable `--read-replication-mode auto` on read-heavy D1 metadata databases and pass Sessions API bookmarks in HTTP response/request headers to prevent stale read-after-write views.
