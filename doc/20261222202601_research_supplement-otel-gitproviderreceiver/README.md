# OpenTelemetry Collector Contrib: Git Provider Receiver (`gitproviderreceiver`)

- **Batch**: `21513-b551` (`code-producer-seat`, Track G: `G730-G732`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## Scope and Primary Sources

This supplement documents the purpose, signal model, and scraper architecture of the OpenTelemetry Collector Contrib Git Provider Receiver (`gitproviderreceiver`), grounded in:

1. OpenTelemetry Collector Contrib Issue #22028 (_New component: Git Provider Receiver_): `https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/22028`.
2. OpenTelemetry Collector Contrib Go package index: `https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib`.
3. OpenTelemetry Collector Contrib v0.83.0 release notes introducing the `gitproviderreceiver` component skeleton and GitHub scraper: `https://newreleases.io/project/github/open-telemetry/opentelemetry-collector-contrib/release/v0.83.0`.

## Component Profile and Architecture

- **Module**: `receiver/gitproviderreceiver` in `open-telemetry/opentelemetry-collector-contrib`.
- **Telemetry signal**: Metrics (pull-based scraper receiver).
- **Primary use case**: Scrapes repository and engineering-workflow metrics from hosted Git providers (starting with GitHub via the GitHub GraphQL API) to feed DORA-aligned engineering effectiveness dashboards.
- **Representative metrics**: Pull request mean time, branch age, number of branches, number of repositories, and workflow deployments.

## Operational Considerations

- **API rate-limit awareness**: Because scraping relies on provider GraphQL APIs across organizations and repositories, operators should size scrape intervals and repository filters to stay within GitHub API rate budgets.
- **Credential hygiene**: Authentication tokens (such as GitHub Personal Access Tokens or GitHub App credentials) should be referenced via environment variables or secret providers rather than hardcoded in Collector YAML configs.
