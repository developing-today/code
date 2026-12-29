# PostgreSQL `contrib/earthdistance`

- **Batch**: `21513-b222` (`offset-producer-seat`, Track H `H292`-`H294`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: PostgreSQL Documentation, _Appendix F.14: earthdistance -- calculate great-circle distances_ (`https://www.postgresql.org/docs/current/earthdistance.html`)

## 1. Overview and Spherical Model

The `earthdistance` contrib module computes great-circle distances on the surface of a perfectly spherical Earth. It requires the `cube` extension to be installed first (which can be done together via `CREATE EXTENSION earthdistance CASCADE`). For applications requiring ellipsoidal geodesy (WGS 84), polygon intersections, or spatial reference transformations, PostGIS is the appropriate tool; `earthdistance` targets lightweight radius queries with minimal extension footprint.

## 2. Two Representations: `cube`-Based vs. `point`-Based

| Aspect          | `cube`-Based (`earth` domain)                              | `point`-Based (`point` type)                      |
| --------------- | ---------------------------------------------------------- | ------------------------------------------------- |
| Storage         | 3D Cartesian `(x, y, z)` point in `cube` from Earth center | 2D `(longitude, latitude)` in degrees             |
| Units           | Meters by default (configurable via `earth()`)             | Hardwired statute miles (`<@>` ignores `earth()`) |
| Discontinuities | None at poles or +/-180 deg longitude                      | Edge conditions at poles and +/-180 deg longitude |
| GiST Indexing   | Supported via `earth_box()` and `cube @>` operator         | No native spherical bounding-box helper           |

## 3. Core `cube`-Based Functions and Index Pattern

The `cube`-based API stores surface coordinates as 3D Cartesian points on a sphere of radius `earth() -> float8` (in meters):

- `ll_to_earth(lat float8, lng float8) -> earth`: Converts latitude (arg 1) and longitude (arg 2) in degrees into a 3D `earth` point.
- `latitude(earth) -> float8`, `longitude(earth) -> float8`: Extract coordinates in degrees.
- `earth_distance(earth, earth) -> float8`: Computes exact great-circle distance in meters.
- `sec_to_gc(float8) -> float8` and `gc_to_sec(float8) -> float8`: Convert between straight-line 3D secant distance and great-circle arc distance.
- `earth_box(earth, radius float8) -> cube`: Returns a 3D bounding cube suitable for a GiST index scan with the `cube` containment operator `@>`.

Because a 3D bounding cube encloses corners slightly beyond the target great-circle radius, **every indexed radius query must combine two predicates**:

```sql
CREATE INDEX locations_earth_gist_idx
  ON locations USING gist (ll_to_earth(lat, lng));

SELECT id, earth_distance(ll_to_earth(lat, lng), ll_to_earth($1, $2)) AS dist_m
FROM locations
WHERE earth_box(ll_to_earth($1, $2), $3) @> ll_to_earth(lat, lng)
  AND earth_distance(ll_to_earth(lat, lng), ll_to_earth($1, $2)) <= $3;
```

## 4. `point`-Based Operator Pitfalls

The `point <@> point -> float8` operator takes `(longitude, latitude)` -- the reverse of `ll_to_earth(latitude, longitude)` -- because longitude aligns with the x-axis. Mixing argument order between `ll_to_earth` and `point` silently produces wrong coordinates. Additionally, `<@>` always returns statute miles and ignores overrides to `earth()`.

## 5. Security and Schema Hygiene

Install `cube` and `earthdistance` in a trusted schema controlled by administrators. PostgreSQL warns of installation-time security hazards if `earthdistance`'s target schema contains objects defined by an untrusted user.

- **Primary Source**: PostgreSQL Documentation, _Appendix F.14: earthdistance -- calculate great-circle distances_ (`https://www.postgresql.org/docs/current/earthdistance.html`)
  | Aspect | `cube`-Based (`earth` domain) | `point`-Based (`point` type) |
  | --- | --- | --- |
  | Storage | 3D Cartesian `(x, y, z)` point in `cube` from Earth center | 2D `(longitude, latitude)` in degrees |
  | Units | Meters by default (configurable via `earth()`) | Hardwired statute miles (`<@>` ignores `earth()`) |
  | Discontinuities | None at poles or +/-180 deg longitude | Edge conditions at poles and +/-180 deg longitude |
  | GiST Indexing | Supported via `earth_box()` and `cube @>` operator | No native spherical bounding-box helper |
