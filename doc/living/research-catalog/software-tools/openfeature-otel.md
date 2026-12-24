# OpenFeature & OpenTelemetry Feature Flagging

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `software-tool`
- **Tracking Issue(s):** `#25896`
- **Related Entries:** [`cloudflare-workerd.md`](cloudflare-workerd.md), [`version-algebra-git-tags.md`](../topics-concepts/version-algebra-git-tags.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

OpenFeature is a CNCF vendor-neutral feature-flagging specification providing a uniform evaluation API, targeting context, hooks, and provider adapters. Pairing it with OpenTelemetry enables attaching flag-evaluation events and spans directly to traces and metrics.

## 2. Architecture / Mechanics / Specification

Pending dedicated research run covering Cloudflare-native storage backends (KV/D1/DO/Flagship), percentage rollouts, canary/alpha/beta/prerelease targeting, and deterministic evaluation snapshots for debugging.

## 3. State of the Art & Prior Art

Comparable to LaunchDarkly, Flagsmith, Unleash, GrowthBook, and Cloudflare Flagship.

## 4. Related Entities for Recursive Discovery

- Cloudflare Flagship
- OpenTelemetry Feature Flag Semantic Conventions

## Supplemental: Relevance to `developing-today/code`

- Epic `#25896` mandates evaluating OpenFeature + OpenTelemetry running natively on Cloudflare (no laptop dependency) with role-appropriate flag screens in both PM and ID apps.
