# Research Supplement: Kubernetes KEP-4802 -- Graceful Node Shutdown for Windows Nodes

- **Batch**: `21513-b544` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F721-F723`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Kubernetes KEP-4802 Design Doc, _Graceful Node Shutdown for Windows Node_ (SIG Windows / SIG Node): <https://github.com/kubernetes/enhancements/blob/master/keps/sig-windows/4802-windows-node-shutdown/README.md>
  - Kubernetes Enhancements Issue #4802: <https://github.com/kubernetes/enhancements/issues/4802>
  - Kubernetes v1.34 Release Blog (Beta enabled by default): <https://kubernetes.io/blog/2025/08/27/kubernetes-v1-34-release/>

## 1. Motivation and Parity with Linux (KEP-2000)

While Linux Kubernetes nodes gained Graceful Node Shutdown via KEP-2000 (using systemd inhibitor locks), Windows nodes historically lacked an equivalent mechanism. During planned maintenance, OS updates, or cloud-initiated VM shutdowns, Windows pods did not follow the standard termination lifecycle (missing `preStop` hooks and grace periods).

KEP-4802 brings cloud-provider-agnostic graceful node shutdown to Windows nodes so the kubelet detects host shutdown events and terminates pods cleanly within their configured grace periods before the OS completes power-off.

## 2. Mechanism: Windows Pre-Shutdown Notifications

KEP-4802 coordinates with the Windows Service Control Manager (SCM) via **Windows pre-shutdown notifications**:

- **Windows Service Requirement**: The feature specifically targets machines where `kubelet` runs natively as a **Windows service**.
- **Unsupported Loaders**: When `kubelet` is launched via external wrappers such as `nssm.exe`, the feature cannot be enabled; enabling it in that configuration causes `kubelet` to fail startup and emit diagnostic error messages.
- **Minimal Shutdown Delay**: Once pods terminate cleanly, `kubelet` releases the pre-shutdown hold so the host completes shutdown promptly rather than waiting out the entire maximum grace window unnecessarily.

## 3. Explicit Non-Goals and Boundaries

KEP-4802 documents four explicit boundaries:

1. No changes to existing pod lifecycle semantics or introduction of intra-pod dependency/ordering graphs.
2. No support for non-Windows-service `kubelet` launchers (such as `nssm.exe`).
3. No support for cancelling an in-progress Windows shutdown.
4. No guarantee for abrupt power loss (for example, hard power-off or sudden power-cable pull).

## 4. Release Graduation Timeline

- **v1.32 (Alpha)**: Initial implementation landed (`kubernetes/kubernetes#127404`).
- **v1.34 (Beta, enabled by default)**: Promoted to Beta (`kubernetes/kubernetes#133062`), making graceful pod termination during Windows maintenance and restarts available out of the box.
