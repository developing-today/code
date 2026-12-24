# Research Supplement: Kubernetes Static Pods and Mirror Pods

- **Track / Cells**: Track F (`F430`-`F432`)
- **Batch**: `21513-b325`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [Create static Pods - Kubernetes Documentation](https://kubernetes.io/docs/tasks/configure-pod-container/static-pod/)

## 1. Execution Model and Kubelet Configuration

Static Pods are managed directly by the **kubelet** daemon on a specific node without control-plane scheduling. The kubelet watches Pod manifests from either of two sources configured in `KubeletConfiguration`:

1. **Filesystem-hosted (`staticPodPath`)**: Sets a local directory (commonly `/etc/kubernetes/manifests`) that the kubelet periodically scans, creating or deleting static Pods as YAML/JSON files appear or disappear. (The older `--pod-manifest-path` CLI flag is deprecated.)
2. **Web-hosted (`staticPodURL`)**: Points the kubelet at a URL hosting a Pod manifest, which the kubelet refetches on a schedule and reconciles automatically.

## 2. Critical Directory Scanning Hazard (`staticPodPath`)

The Kubernetes documentation highlights two subtle kubelet scanning rules for `staticPodPath`:

- **Dotfiles Ignored**: The kubelet ignores files whose names start with a `.` (dot).
- **No File-Extension Filtering**: The kubelet processes **all** non-dot files in `staticPodPath` regardless of extension. Creating an in-place backup such as `cp kube-apiserver.yaml kube-apiserver.yaml.backup` causes the kubelet to parse **both** files and attempt to launch duplicate static Pods with the same name -- resulting in undefined behavior where the outdated backup spec can silently take effect. Backups must be stored **outside** the static Pod directory (e.g., `/etc/kubernetes/backup/`).

## 3. Mirror Pods and Lifecycle Semantics

- **API Visibility**: When connected to an API server, the kubelet automatically creates a read-only **mirror Pod** object (named `<pod-name>-<node-name>`) in the API server so the static Pod is visible to `kubectl get pods` and monitoring tools.
- **Label Propagation**: Labels defined on the static Pod manifest are propagated to its mirror Pod and can be matched by selectors.
- **Deletion Immunity via API**: Running `kubectl delete pod <mirror-pod>` deletes the mirror Pod object in the API server, **not** the underlying static Pod on the node; the static Pod continues running on the node (inspectable locally via `crictl ps`), and the kubelet recreates the mirror Pod. To stop a static Pod, you must remove its manifest file from `staticPodPath` (or update `staticPodURL`).

## 4. Operational Takeaways

1. **Never Store Backups in `staticPodPath`**: Keep backup manifests in a separate directory (such as `/etc/kubernetes/backup/`) to avoid duplicate-name undefined behavior.
2. **Atomic Manifest Updates**: Write updated manifests to a dotfile or external temp directory and rename atomically into `staticPodPath` so the kubelet never reads a half-written file.
3. **Node-Level Lifecycle Control**: Remember that `kubectl delete` only removes the mirror Pod representation; actual removal requires deleting the manifest on the host.
