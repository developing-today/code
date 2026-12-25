# RFC 9727 -- `api-catalog` Well-Known URI and Link Relation

- **Track / Cells**: Track C (`C445`, `C446`, `C447`)
- **Batch**: `21513-b336` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.rfc-editor.org/info/rfc9727/
- **Published**: June 2025 (Standards Track)

## 1. Purpose and Discovery Entry Point

RFC 9727 standardizes automated discovery of a publisher's APIs through two coordinated mechanisms:

- **Well-known URI (`/.well-known/api-catalog`)**: Conforms to RFC 8615 and is intended for HTTPS servers publishing APIs. While the publisher chooses the concrete storage location of the API catalog document, `/.well-known/api-catalog` provides a stable reference to it.
- **`api-catalog` link relation (RFC 8288)**: Identifies the target resource as an API catalog document describing the publisher's API endpoints, and supports nesting links to additional catalogs across organizational or domain boundaries.

## 2. Operational and Deployment Considerations (Section 5)

1. **Multi-domain publishers**: Catalog documents can aggregate or nest links to APIs hosted across multiple domains under a single discovery entry point.
2. **Internal and private APIs**: Enterprises can deploy `api-catalog` internally behind access controls to unify service-catalog discovery and API management frameworks.
3. **Scalability and monitoring**: Publishers should treat the catalog endpoint as a high-fan-out metadata resource with appropriate caching, lifecycle maintenance, and availability monitoring.
