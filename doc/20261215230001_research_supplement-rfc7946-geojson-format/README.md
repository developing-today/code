# RFC 7946: The GeoJSON Format (`application/geo+json`)

- **Batch**: `21513-b226` (`offset-producer-seat`, Track C `C298`-`C300`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: H. Butler, M. Daly, A. Doyle, S. Gillies, S. Hagen, and T. Schaub, IETF RFC 7946 (August 2016), _The GeoJSON Format_ (`https://www.rfc-editor.org/rfc/rfc7946`)

## 1. Object Model and Media Type

RFC 7946 standardizes GeoJSON under the `application/geo+json` media type (replacing the 2008 community spec) and recommends I-JSON (RFC 7493) interoperability constraints. Every GeoJSON object is a JSON object with a required `"type"` member representing one of:

- **Geometry objects (7 types)**: `Point`, `MultiPoint`, `LineString`, `MultiLineString`, `Polygon`, `MultiPolygon`, and `GeometryCollection` (which carries `"geometries"` instead of `"coordinates"`).
- **Feature**: Pairs a `"geometry"` (a Geometry object or JSON `null` for unlocated features) with `"properties"` (a JSON object or `null`).
- **FeatureCollection**: Wraps an ordered `"features"` array of `Feature` objects.

Objects may include an optional `"bbox"` array and foreign extension members, provided extensions do not alter the semantics of GeoJSON members or introduce defining members of other GeoJSON types.

## 2. Coordinate Reference System and Position Order

- **WGS 84 only**: RFC 7946 fixes the Coordinate Reference System (CRS) to **World Geodetic System 1984 (WGS 84)** in decimal degrees and removes the legacy 2008 `"crs"` member.
- **Position array order**: Every position is `[longitude, latitude]` (never `[lat, lng]`), with an optional third element for altitude/elevation in meters above the WGS 84 reference ellipsoid.
- **Precision guidance (Section 3.1.10)**: Excessive decimal digits bloat payloads without meaningful geographic precision (6 decimal places corresponds to ~0.11 m).

## 3. Polygon Linear Rings and Right-Hand Rule (Section 3.1.6)

A `Polygon`'s `"coordinates"` is an array of closed linear rings (first and last positions identical; at least 4 positions):

- **Index `0` (exterior ring)**: MUST be wound **counterclockwise (CCW)** -- following the right-hand rule.
- **Indices `1..n` (interior rings / holes)**: MUST be wound **clockwise (CW)**.

Strict winding-order compliance is required by modern vector renderers and spatial engines (e.g., PostGIS `ST_ForcePolygonCCW`, Mapbox GL, Turf.js).

## 4. Antimeridian Cutting (Section 3.1.9)

Geometries crossing the +/-180 degree longitude antimeridian MUST NOT wrap longitudes outside `[-180, 180]`. Instead, RFC 7946 specifies splitting antimeridian-crossing LineStrings and Polygons into separate parts (such as `MultiLineString` or `MultiPolygon`) at the +/-180 degree boundary so planar and spherical parsers avoid cross-globe rendering artifacts.

- **Primary Source**: H. Butler, M. Daly, A. Doyle, S. Gillies, S. Hagen, and T. Schaub, IETF RFC 7946 (August 2016), _The GeoJSON Format_ (`https://www.rfc-editor.org/rfc/rfc7946`)
