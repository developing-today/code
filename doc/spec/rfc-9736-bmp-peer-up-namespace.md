# RFC 9736: The BGP Monitoring Protocol (BMP) Peer Up Message Namespace

- **Status:** Proposed Standard (IETF Standards Track)
- **Published:** March 2025
- **Working Group / Area:** GROW (Operations and Management Area)
- **Authors:** J. Scudder, P. Lucente
- **Canonical Source:** https://www.rfc-editor.org/info/rfc9736/
- **DOI:** https://doi.org/10.17487/RFC9736
- **Updates:** RFC 7854, RFC 8671, RFC 9069

## 1. Purpose and Scope

In RFC 7854 (BGP Monitoring Protocol), the Peer Up Notification message lacked its own TLV namespace and shared the Initiation message's Information TLV registry. That overlap hampered independent BMP protocol extensions. RFC 9736 separates the Initiation and Peer Up TLV namespaces, creates the dedicated "BMP Peer Up Message TLVs" IANA registry, renames the original registry to "BMP Initiation Information TLVs", and migrates Peer Up codepoints from RFC 8671 and RFC 9069 into the new registry. Existing compliant implementations of RFCs 7854, 8671, and 9069 remain compliant.

## 2. String TLV Definition

A String TLV carries a free-form sequence of UTF-8 bytes whose byte length is given by the TLV's `Information Length` field. Null termination is not required; the Length field defines termination.

## 3. Protocol Updates to RFC 7854

### 3.1 Initiation Information TLV (Updates RFC 7854 Section 4.4)

The RFC 7854 Section 4.4 Information TLV is renamed **Initiation Information TLV** and is used exclusively in BMP Initiation messages:

- **Type 0 (`String`):** Administratively assigned UTF-8 string (Section 2). If multiple String TLVs are present, their ordering MUST be preserved when reported.
- **Type 1 (`sysDescr`):** ASCII string whose value MUST equal the MIB-II (RFC 1213) `sysDescr` object.
- **Type 2 (`sysName`):** ASCII string whose value MUST equal the MIB-II (RFC 1213) `sysName` object.

### 3.2 Peer Up Notification and Peer Up Information TLV (Updates RFC 7854 Section 4.10)

The Peer Up Notification `Information` field is OPTIONAL (presence inferred from the common header `Message Length`) and uses the **Peer Up Information TLV** format:

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|       Information Type        |       Information Length      |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                    Information (variable)                     |
~                                                               ~
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

- **Information Type (2 bytes):** Codepoint from the "BMP Peer Up Message TLVs" registry:
  - **Type 0 (`String`):** Administratively assigned UTF-8 string. May be repeated; ordering MUST be preserved when reported.
  - **Type 3 (`VRF/Table Name`):** UTF-8 string whose value MUST equal the conveyed VRF or table name (e.g., RD instance name). Byte length MUST be in the range 1 to 255 bytes.
  - **Type 4 (`Admin Label`):** Free-form UTF-8 string whose byte length is given by `Information Length`; no null termination required.
- **Information Length (2 bytes):** Byte length of the following `Information` field.
- **Information (variable):** Peer metadata per `Information Type`.

## 4. IANA Considerations

### 4.1 New Registry: BMP Peer Up Message TLVs

Created within the "BGP Monitoring Protocol (BMP) Parameters" registry group:

| Range          | Registration Procedure  |
| :------------- | :---------------------- |
| `0`, `3-32767` | Standards Action        |
| `32768-65530`  | First Come First Served |
| `65531-65534`  | Experimental            |
| `1-2`, `65535` | Reserved                |

Initial assignments: `0` String, `1` Reserved, `2` Reserved, `3` VRF/Table Name, `4` Admin Label, `65535` Reserved (all referencing RFC 9736).

### 4.2 Renamed Registry: BMP Initiation Information TLVs

Renamed from "BMP Initiation and Peer Up Information TLVs": `0` String, `1` sysDescr, `2` sysName, `3` Reserved, `4` Reserved, `65535` Reserved (all referencing RFC 9736).

## 5. Security Considerations and Conformance Checklist

- Security considerations of RFC 7854 continue to apply unchanged.
- BMP parsers dispatch Initiation TLVs (`0`, `1`, `2`) and Peer Up TLVs (`0`, `3`, `4`) through separate tables rather than a single shared table.
- Peer Up Type 3 (`VRF/Table Name`) enforces a strict 1..=255-byte length bound and valid UTF-8.
- Multiple Type 0 (`String`) TLVs in either message preserve wire order on reporting.
