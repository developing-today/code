# RFC 10040: Locator/ID Separation Protocol (LISP) Geo-Coordinates

## Metadata

- **Document:** RFC 10040
- **Title:** Locator/ID Separation Protocol (LISP) Geo-Coordinates
- **Status:** Experimental (IETF Stream, LISP Working Group, Routing Area)
- **Published:** September 2026
- **DOI:** `10.17487/RFC10040`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10040/
- **Author:** D. Farinacci (`lispers.net`)
- **Updates:** RFC 8060 (deprecates LCAF Type `5` Geo-Coordinates)
- **Key Normative References:** WGS84, RFC 6280 (BCP 160), RFC 6973, RFC 8060, RFC 8126, RFC 9179, RFC 9300, RFC 9301, RFC 9303, RFC 9735

## 1. Scope and Concepts

RFC 10040 defines a new LISP Canonical Address Format (LCAF) encoding for geographic location data in the Locator/ID Separation Protocol (LISP, RFC 9300 / RFC 9301), replacing and deprecating LCAF Type `5` from RFC 8060. It introduces two geographic primitives referenced to the World Geodetic System 1984 (WGS84) datum:

- **Geo-Point:** A specific geographic coordinate specified by latitude, longitude, and optional altitude (with optional location uncertainty).
- **Geo-Prefix:** A Geo-Point combined with a non-zero `Radius`, representing a 3D spherical volume (when altitude is valid) or a 2D circular area (when altitude is omitted).

### 1.1 Control-Plane Placement and Use Cases

- **In RLOC-Records:** Carried standalone or combined with IP RLOC addresses inside an LCAF AFI-List so ingress Tunnel Routers (ITRs) can correlate routing locators with physical proximity.
- **In EID-Records:** Supports longest-match or overlapping geographic lookup in the Mapping System (RFC 9301), returning matching Geo-Prefixes. When scoped to virtual private networks, the Geo-Location LCAF is nested inside an Instance-ID LCAF (`AFI`).
- **Representative Scenarios:**
  1. **Asset and Package Tracking:** Mapping an IPv6 tracking EID to a live Geo-Point and resolving enclosing Geo-Prefixes (e.g., `"san francisco"`).
  2. **Concentric Wireless Coverage:** Modeling overlapping Wi-Fi and 3GPP RAN rings as nested Geo-Prefixes.
  3. **Vehicular Networks:** Associating Roadside Units (RSUs) and predictive RLOCs along a vehicle's trajectory.

## 2. Geo-Location LCAF Wire Format (IANA LCAF Type 17)

RFC 10040 registers **LCAF Type `17` (`Geo-Location`)** in the IANA LISP Canonical Address Format (LCAF) Types registry and formally deprecates **LCAF Type `5` (`Geo-Coordinates`)**.

- **AFI (16 bits):** `16387` (LCAF).
- **Rsvd1 (8 bits):** `0`.
- **Flags (8 bits):** Bitmask controlling field interpretation and units:

| Flag Bit | Name        | Meaning                                                                   |
| -------- | ----------- | ------------------------------------------------------------------------- |
| `U`      | Uncertainty | `1` = `Location Uncertainty` field is valid; `0` = ignore.                |
| `N`      | North/South | `1` = North latitude; `0` = South latitude.                               |
| `E`      | East/West   | `1` = East longitude; `0` = West longitude.                               |
| `A`      | Altitude    | `1` = `Altitude` field is valid; `0` = 2D point/circle (ignore Altitude). |
| `M`      | Meters      | `1` = `Altitude` is in meters; `0` = `Altitude` is in centimeters.        |
| `R`      | Radius      | `1` = `Radius` field is valid (`Geo-Prefix`); `0` = `Geo-Point`.          |
| `K`      | Kilometers  | `1` = `Radius` is in kilometers; `0` = `Radius` is in meters.             |
| `Rsvd`   | Reserved    | MUST be `0` on transmission and ignored on receipt.                       |

- **Type (8 bits):** `17` (`Geo-Location`).
- **Rsvd2 (8 bits):** `0`.
- **Length (16 bits):** Byte length of all fields following the `Length` field.
- **Location Uncertainty (16 bits, unsigned):** Uncertainty radius in centimeters (valid when `U == 1`).
- **Lat Degrees (8 bits, unsigned):** Integer latitude degrees in range `0..90`.
- **Latitude Milliseconds (24 bits, unsigned):** Fractional latitude in milliseconds of arc in range `0..3,599,999`.
- **Long Degrees (8 bits, unsigned):** Integer longitude degrees in range `0..180`.
- **Longitude Milliseconds (24 bits, unsigned):** Fractional longitude in milliseconds of arc in range `0..3,599,999`.
- **Altitude (32 bits, signed):** Elevation relative to mean sea level, in meters (`M == 1`) or centimeters (`M == 0`), valid when `A == 1`.
- **Radius (16 bits, unsigned):** Geo-Prefix radius in kilometers (`K == 1`) or meters (`K == 0`), valid when `R == 1`.
- **AFI (16 bits) + Address (variable):** Embedded LISP address (e.g., IPv4, IPv6, or AFI 0 for pure geographic record).

## 3. Backward Compatibility

- LISP nodes that do not support LCAF Type `17` ignore unknown Geo-Location RLOC-Records during RLOC selection without disrupting standard IP RLOC forwarding.
- Implementations migrating from RFC 8060 LCAF Type `5` SHOULD transition to Type `17` for all new deployments; Type `5` is deprecated.

## 4. Security and Privacy Considerations

Geographic coordinates are sensitive location data subject to tracking and surveillance risks (RFC 6280 / BCP 160 and RFC 6973):

- **Access Control:** xTRs and Map-Servers/Map-Resolvers (MSPs) MUST enforce authorization policies before returning Geo-Location records in Map-Replies.
- **Integrity and Confidentiality:** Map-Replies carrying Geo-Location data SHOULD be signed and encrypted using LISP-SEC (RFC 9303) and cryptographic authentication such as ECDSA-AUTH.
- **Data Minimization:** Deployments SHOULD publish coarse Geo-Prefixes rather than exact Geo-Points whenever fine-grained coordinates are unnecessary, and SHOULD assign short Map-Cache TTLs to limit stale location retention.

## 5. Conformance Checklist

- [ ] Encode/decode LCAF Type `17` (`AFI = 16387`) with all 7 defined flag bits (`U, N, E, A, M, R, K`) and zeroed reserved bits.
- [ ] Validate coordinate bounds: `Lat Degrees <= 90`, `Long Degrees <= 180`, and arc milliseconds in `0..3,599,999`.
- [ ] Interpret `Altitude` as signed 32-bit (m vs. cm via `M`) and `Radius` as unsigned 16-bit (km vs. m via `K`).
- [ ] Support nesting inside Instance-ID LCAF for VPN-scoped Geo-Prefix lookups and inside AFI-List for RLOC association.
- [ ] Enforce access control, RFC 9303 LISP-SEC protection, coarse Geo-Prefix minimization, and short TTLs for privacy.
