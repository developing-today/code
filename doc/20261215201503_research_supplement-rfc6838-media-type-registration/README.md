# Research Supplement: RFC 6838 (BCP 13) Media Type Registration

- **Batch**: `21513-b221` (`code-producer-seat`)
- **Track / Tasks**: Track C (`C292`, `C293`, `C294`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - IETF RFC 6838 (BCP 13), _Media Type Specifications and Registration Procedures_, N. Freed, J. Klensin, and T. Hansen, Best Current Practice, January 2013 (obsoletes RFC 4288): https://www.rfc-editor.org/info/rfc6838/

## 1. Registration Trees and Review Policies (C292)

RFC 6838 defines the registration structure and review requirements for MIME/HTTP media types (`type/subtype`) across four trees:

| Registration Tree          | Subtype Facet Prefix | Intended Use & Approval Process                                                                                                                                           |
| :------------------------- | :------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Standards Tree**         | None (unfaceted)     | Formats of general interest to the Internet community; requires IETF Standards Action or IESG-approved specification and a **mandatory** security analysis (Section 4.6). |
| **Vendor Tree**            | `vnd.`               | Formats associated with publicly available products or producers (broadly construed); submitted to IANA for Expert Review.                                                |
| **Personal / Vanity Tree** | `prs.`               | Formats not distributed as commercial products or experimental public formats; submitted directly to IANA for Expert Review (RFC 5226).                                   |
| **Unregistered Tree**      | `x.`                 | Strictly private, local environments with active bilateral agreement between exchanging parties; **cannot** be registered with IANA.                                      |

## 2. Functionality Requirement and Top-Level Types (C293)

- **Actual media format rule (Section 4.1)**: Regardless of tree, a registered media type MUST function as an actual media format. Transfer encodings (such as `base64`), character sets, or mere collections of unrelated entities cannot be registered as media types.
- **Top-level types**: Discrete types (`text`, `image`, `audio`, `video`, `application`) and composite types (`multipart`, `message`) classify media at a coarse level. Section 4.2.7 mandates that defining any new top-level type name MUST be done via a **Standards Track RFC** -- no lower-tier registration mechanism is permitted.

## 3. Parameters, Case-Insensitivity, and Security Requirements (C294)

- **Parameter rules (Section 4.3)**:
  - Parameter names are **case-insensitive**.
  - Parameter ordering carries **no semantic meaning**.
  - Specifying the same parameter more than once on a media type is an **error**.
  - Because RFC 6838 defines no universal syntax for parameter values beyond general token/quoted-string framing, every registration MUST explicitly define the value syntax for its parameters.
- **Security analysis**: Mandatory for all Standards Tree registrations; encouraged (though optional) for Vendor and Personal trees.
- **Transport encoding considerations (Section 4.8)**: Specifications must document transport restrictions (such as 7-bit/8-bit text constraints under RFC 2046 or RTP framed-encoding rules under RFC 4855).

## 4. Implementation Checklist for Spec-Gen Tooling

- Parse media type names and parameter keys case-insensitively, ignore parameter order, and reject duplicate parameter keys in strict validators.
- Use `vnd.<producer>.<format>` for organization-specific API formats rather than unregistered `x.` types when public interoperability is expected.
- Keep transfer/content encodings (`gzip`, `br`, `base64`) in `Content-Encoding` rather than encoding them as media types.
