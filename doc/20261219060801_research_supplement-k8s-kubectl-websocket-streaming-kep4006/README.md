# Research Supplement: Kubernetes WebSocket Streaming in `kubectl` (KEP-4006) (F505-F507)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b382` / `F505-F507` (Track F)
- **Primary Sources**:
  - Kubernetes Blog, _Kubernetes 1.31: Streaming Transitions from SPDY to WebSockets_ (August 20, 2024): https://kubernetes.io/blog/2024/08/20/websockets-transition/
  - Kubernetes Blog, _Kubernetes v1.38 Sneak Peek_ (November 23, 2026): https://kubernetes.io/blog/2026/11/23/kubernetes-v1-38-sneak-peek/
  - Kubernetes Blog, _Kubernetes v1.38: The Lotus of the Heart_ (December 16, 2026): https://kubernetes.io/blog/2026/12/16/kubernetes-v1-38-release/

## 1. Motivation: Replacing Unstandardized SPDY/3.1 with RFC 6455 WebSockets

Interactive `kubectl` commands (`exec`, `attach`, `cp`, and `port-forward`) upgrade an HTTP connection into a bidirectional stream carrying `STDIN`, `STDOUT`, `STDERR`, terminal resize events, and process exit codes. Historically, Kubernetes used SPDY/3.1 for these upgrades -- an unstandardized protocol deprecated years ago and widely unsupported by modern reverse proxies, gateways, and load balancers.

KEP-4006 (led by SIG API Machinery) transitions Kubernetes streaming APIs to standardized RFC 6455 WebSockets:

- **`exec`, `attach`, `cp`**: `kubectl` preferred WebSockets over SPDY by default starting in v1.30.
- **`port-forward`**: `kubectl` preferred WebSockets over SPDY by default starting in v1.31 (alongside server-side beta feature gates `TranslateStreamCloseWebsocketRequests` and `PortForwardWebsockets`).

## 2. Graduation to Stable in Kubernetes v1.38

In Kubernetes v1.38, WebSocket streaming graduated to **Stable**:

- **Locked Feature Gates**: The corresponding API server and kubelet WebSocket streaming feature gates are locked on and can no longer be disabled.
- **Removal of Opt-Out Environment Variables**: `KUBECTL_REMOTE_COMMAND_WEBSOCKETS` and `KUBECTL_PORT_FORWARD_WEBSOCKETS` were removed in v1.38; `kubectl` always attempts WebSockets first and falls back to SPDY only when connecting to older clusters that require it.

## 3. Architecture and Verification Notes

- Remove `KUBECTL_REMOTE_COMMAND_WEBSOCKETS` and `KUBECTL_PORT_FORWARD_WEBSOCKETS` from CI pipelines and operator scripts targeting Kubernetes v1.38+ since they have no effect.
- Verify that ingress controllers, API gateways, and corporate proxies in front of `kube-apiserver` allow HTTP `Upgrade: websocket` / `Connection: Upgrade` handshakes on `/exec`, `/attach`, and `/portforward` subresources.
  - Kubernetes Blog, _Kubernetes 1.31: Streaming Transitions from SPDY to WebSockets_ (August 20, 2024): https://kubernetes.io/blog/2024/08/20/websockets-transition/
  - Kubernetes Blog, _Kubernetes v1.38 Sneak Peek_ (November 23, 2026): https://kubernetes.io/blog/2026/11/23/kubernetes-v1-38-sneak-peek/
  - Kubernetes Blog, _Kubernetes v1.38: The Lotus of the Heart_ (December 16, 2026): https://kubernetes.io/blog/2026/12/16/kubernetes-v1-38-release/
