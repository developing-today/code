# Research Supplement: Dennis M. Ritchie & Ken Thompson (1974) -- The UNIX Time-Sharing System

- **Batch**: `21513-b430` (`code-producer-seat`)
- **Track / Cells**: Track A (`A571-A573`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Ritchie, D. M., & Thompson, K. (July 1974), _The UNIX Time-Sharing System_, Communications of the ACM, Vol. 17, No. 7, pp. 365-375 (DOI: `10.1145/361011.361061`; revised from 4th ACM SOSP, October 15-17, 1973): https://dsf.berkeley.edu/cs262/unix.pdf
  - Semantic Scholar Record: https://www.semanticscholar.org/paper/The-UNIX-time-sharing-system-Ritchie-Thompson/00335567e8a7c292f7b9e1a36b1a4f91fa62dceb

## 1. Architectural Context

Built at Bell Laboratories for Digital Equipment Corporation PDP-11/40 and PDP-11/45 computers, UNIX demonstrated that a small, coherent set of orthogonal kernel abstractions could deliver a general-purpose, multi-user, interactive time-sharing system without the heavy access-method machinery of contemporary mainframe operating systems.

## 2. Five Foundational Design Invariants

1. **Files as Uninterpreted Byte Streams**: The kernel imposes no record structure, block layout, or file-type access methods on ordinary files; structure belongs entirely in user-space programs.
2. **Directories as Files + Demountable Volumes (`mount`)**: Directories are ordinary files (writable only by the kernel) storing `(name, i-number)` pairs. Hard links allow multiple names to reference the same i-node, with reclamation governed by the i-node reference count. `mount` grafts removable volumes directly onto an existing directory node rather than introducing separate drive-letter namespaces.
3. **Devices as Special Files (`/dev`)**: Peripheral devices are represented as special files in `/dev`, sharing the same `open`/`read`/`write`/`close` system calls and owner/group/other protection bits as ordinary files.
4. **Pipes for Uniform Composition**: A pipe is an unnamed, finite-buffer byte stream exposing the standard file descriptor interface with blocking semantics at both ends (writer blocks when full, reader blocks when empty and sees EOF once all writers close), enabling shell pipelines (`|`) across arbitrary programs without special cooperation.
5. **Factored Process Creation (`fork` + `exec`)**: Splitting process duplication (`fork`) from program overlay (`exec`) gives the child process a clean window to adjust open file descriptors, working directory, or environment using standard system calls. Shell I/O redirection works entirely in user space by closing descriptor `1` (or `0`) and opening the target file -- which inherits the lowest free descriptor -- before calling `exec`.

## 3. Enduring Systems Lessons

- Keep kernel primitives minimal and composable so user-space tools (such as selectable per-user command shells) can implement redirection, pipelines, and asynchronous processes without dedicated kernel APIs.
- Unifying naming, I/O, and protection under one namespace reduces surface area and makes every utility interoperable by default.

## 4. Verification Checklist (Integrator)

- Confirm both primary-source URLs above resolve cleanly.
- Confirm ASCII cleanliness (`git diff --check`) and zero forbidden closing keywords.
