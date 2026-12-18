# PostgreSQL `contrib/cube`: Multidimensional Cubes & GiST KNN Search

- **Batch**: `21513-b252` (`Track H`, cells `H331`-`H333`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - PostgreSQL Documentation -- GiST Indexes (`cube` operator class): https://www.postgresql.org/docs/current/gist.html
  - PostgreSQL `contrib/cube` Reference & Operators: https://pgext.cloud/ext/cube
  - PostgreSQL Contrib Modules Overview (`cube`, `earthdistance`): https://docs.percona.com/postgresql/14/contrib.html

## 1. Data Model & Capabilities

`contrib/cube` ships with core PostgreSQL and provides a `cube` data type for representing multidimensional points and hyper-rectangles (boxes) of up to **100 dimensions**. It is commonly used for low-to-moderate dimensional feature vectors, RGB/color-space lookups, spatial bounding boxes, and as the underlying coordinate representation for the cube-based implementation of `contrib/earthdistance` (3D Earth-surface great-circle distances).

```sql
CREATE EXTENSION cube;
```

## 2. Core Operators & Distance Metrics

`contrib/cube` exposes both set/containment predicates and three index-accelerated distance operators for k-nearest-neighbor (KNN) ordering:

| Operator | Semantics                       | Typical Use Case                                            |
| -------- | ------------------------------- | ----------------------------------------------------------- |
| `&&`     | Overlaps                        | Bounding-box intersection / spatial window queries          |
| `@>`     | Contains                        | Enclosing-region filters                                    |
| `<@`     | Contained in                    | Point-in-box or sub-region filters                          |
| `->`     | Extract `n`-th coordinate       | Coordinate projection / sorting along a single axis         |
| `<->`    | Euclidean ($L_2$) distance      | Standard geometric / feature-vector nearest-neighbor search |
| `<#>`    | Taxicab ($L_1$) distance        | Manhattan / grid distance metrics                           |
| `<=>`    | Chebyshev ($L_\infty$) distance | Maximum per-axis deviation queries                          |

## 3. GiST Indexing & KNN Query Pattern

Creating a GiST index on a `cube` column enables both bounding-box predicate pushdown (`&&`, `@>`, `<@`) and index-ordered KNN scans (`ORDER BY col <op> target LIMIT k`):

```sql
CREATE INDEX idx_points_location ON points USING gist (location);

SELECT *
FROM points
ORDER BY location <-> cube(ARRAY[0.5, 0.5, 0.5])
LIMIT 1;
```

## 4. Operational Trade-Offs

- **Dimensionality ceiling**: `cube` caps at 100 dimensions; GiST tree bounding-box overlap degrades in high dimensions ("curse of dimensionality"), so `cube` is best suited for compact feature spaces (2D--20D) rather than dense high-dimensional embeddings.
- **Zero external dependencies**: Because `contrib/cube` is bundled with standard PostgreSQL distributions, it is available in managed and air-gapped environments where third-party vector extensions cannot be installed.
