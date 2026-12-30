# Research Supplement: IETF RFC 9518 - Centralization, Decentralization, and Internet Standards

- **Primary Source**: M. Nottingham, "Centralization, Decentralization, and Internet Standards", IETF RFC 9518, Independent Stream Informational, DOI 10.17487/RFC9518, December 2023 (<https://www.rfc-editor.org/info/rfc9518/>).
- **Tracking**: Refs #21513, Refs #18437, Refs #20785 (Batch `21513-b650`, Track F `F859-F861`).

## Summary

RFC 9518 examines how centralization arises in Internet protocols and deployments, evaluates the limits of what technical standards bodies can achieve on their own, and proposes concrete practices standards authors can use to avoid inadvertently entrenching centralized control.

## Key Concepts and Framework

1. **Definition of Centralization**: RFC 9518 defines centralization as a state in which a single entity or a small group of entities can exclusively observe, capture, control, or extract rent from the operation or use of an Internet function.
2. **Nuanced Evaluation**: Not all centralization is automatically harmful; RFC 9518 recommends critically interrogating centralization claims (adapting Bacchi's problem-representation questions) to identify what specific centralization is problematic, what assumptions underlie the framing, and what effects or silences result.
3. **Controlling Delegation of Power**: While users often benefit from delegating functions to third parties, defining those delegation interfaces as open standards keeps change control in the technical community rather than proprietary hands, supporting interoperability and enabling (though not guaranteeing) decentralization.
4. **Structural Limits of Standards**: Economic forces (economies of scale, network effects, operational complexity) can drive deployment consolidation even atop decentralized protocols; standards work should therefore target avoidable protocol-level lock-in, proprietary extensions, and unnecessary single points of trust.

## Architectural Relevance

For local-first, federated, and peer-to-peer architecture in `developing-today/code`, RFC 9518 offers a sharp design checklist: keep delegation boundaries (relays, discovery directories, hosted workers) behind open, minimal, replaceable interfaces so hosted convenience never becomes irreversible protocol capture.
