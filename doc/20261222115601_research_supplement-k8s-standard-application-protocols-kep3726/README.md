# Research Supplement: Kubernetes KEP-3726 -- Standard Application Protocols

- **Track / Cells**: Track F (`F712-F714`)
- **Batch**: `21513-b537` (`offset-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: Kubernetes SIG Network, "KEP-3726: Standard Application Protocols" (`https://github.com/kubernetes/enhancements/blob/master/keps/sig-network/3726-standard-application-protocols/README.md`) and Kubernetes Service documentation (`https://kubernetes.io/docs/concepts/services-networking/service/#application-protocol`)

## 1. Executive Summary

Kubernetes `ServicePort` and `EndpointPort` have exposed an `appProtocol` field since Kubernetes v1.20 to hint the Layer 7 protocol served on a port. Prior to KEP-3726, `appProtocol` only recommended IANA standard service names or vendor-specific domain-prefixed strings, leaving widely used non-IANA protocols like HTTP/2 cleartext and WebSockets ambiguous across controllers (for example, `HTTP2` meant TLS-encrypted HTTP/2 in GKE but cleartext `h2c` in Istio). KEP-3726 standardizes three `kubernetes.io/`-prefixed application protocol constants to restore cross-implementation interoperability across Ingress controllers, service meshes, and Gateway API implementations.

## 2. Standard `kubernetes.io/*` Protocol Values

KEP-3726 defines three canonical `appProtocol` strings in the Kubernetes API specification:

1. **`kubernetes.io/h2c`**: HTTP/2 over cleartext TCP (RFC 7540 / RFC 9113), eliminating the conflict between `http2` (often interpreted as TLS) and `h2c`.
2. **`kubernetes.io/ws`**: WebSocket over cleartext TCP (RFC 6455).
3. **`kubernetes.io/wss`**: WebSocket over TLS (RFC 6455).

### Admission Criteria for Future Standard Protocols

To prevent unbounded proliferation, KEP-3726 establishes four criteria for adding new `kubernetes.io/` protocol names:

- Must NOT already be an IANA standard service name (which should be used unprefixed).
- Must run on top of an L4 protocol supported by Kubernetes `Service` (TCP, UDP, SCTP).
- Must be supported by two or more independent implementations.
- Must be well-defined and broadly used in production ecosystems.

(Notably, `kubernetes.io/grpc` was initially considered during KEP-3726 drafting but omitted due to lack of consensus on cleartext vs. TLS semantics.)

## 3. Interoperability and Gateway API Alignment

- **Documentation-only API change**: KEP-3726 does not add server-side validation rejecting arbitrary `appProtocol` values; `appProtocol` continues to follow standard Kubernetes label/domain-prefix syntax.
- **Gateway API v1.2 / GEP-1911 integration**: Gateway API explicitly references KEP-3726 standard constants (`kubernetes.io/h2c`, `kubernetes.io/ws`, `kubernetes.io/wss`) for backend protocol selection, ensuring Envoy, Istio, Traefik, and cloud load balancers interpret a `Service`'s backend protocol identically.
- **Single-protocol limitation**: Because `appProtocol` is a single string per `ServicePort`, backends multiplexing multiple L7 protocols on the same port still require follow-up API work or protocol sniffing.

## 4. Relevance to Service Mesh and Fleet Ingress Manifests

- **Portable manifests**: Using `appProtocol: kubernetes.io/h2c` or `kubernetes.io/wss` avoids controller-specific annotations (`nginx.ingress.kubernetes.io/backend-protocol`, vendor mesh prefixes) when migrating workloads across clusters or gateways.
- **Explicit TLS vs. cleartext signaling**: Clearly separating `ws` vs. `wss` and `h2c` prevents accidental plaintext downgrades or TLS handshake failures on backend connections.

## 5. Verification Notes

- Docs-only research supplement (`compiled_by_producer: false`).
- Integrator verification: confirm KEP-3726 and Kubernetes Service documentation URLs resolve and protocol constants match the KEP.
