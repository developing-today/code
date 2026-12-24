# ISO/IEC 39075 (GQL) Standard & SQL/PGQ Interop

- **Slug**: `iso-gql-39075-graph-query-language`
- **Category**: `protocols-standards`
- **Lane**: `lane-4` (`databases-authz-infra`)
- **Status**: `starter-draft` (`r1`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [Google Cloud Spanner Graph & ISO GQL Architecture](../topics-concepts/google-spanner-graph-iso-gql-39075-architecture.md)
  - [`id-graph-v1` Protocol Specification](./id-graph-v1.md)

## Overview

Published in 2024 as the first new ISO database query language standard since SQL, **ISO/IEC 39075:2024 (GQL)** defines a vendor-neutral, linearly composable query language for property graphs, paired with **ISO/IEC 9075-16:2023 (SQL/PGQ)** for embedding read-only property-graph pattern matching directly inside SQL ([Spanner Graph and ISO Standards](https://docs.cloud.google.com/spanner/docs/graph/iso-standards)).

## Initial Takeaways & Open Questions

- **Open vs. Closed Graph Types**: GQL supports both open (schemaless) and closed (strictly typed) graph schemas (`GG01` / `GG02`), mirroring real-world hybrid JSON + relational deployments.
- **Next Deep-Research Questions**:
  1. Map GQL's linear statement composition (`MATCH ... FILTER ... LET ... RETURN`) to `id-graph-v1`'s traversal primitives.
  2. Survey open-source GQL / SQL/PGQ parsers (DuckPGQ, MillenniumDB, Kùzu) for potential embedded/Wasm compilation.
