# RFC 9583: Application Scenarios for the Quantum Internet

## Primary Source

- **Document**: IRTF RFC 9583 (Informational, June 2024, Quantum Internet Research Group - QIRG)
- **Authors**: C. Wang, A. Rahman, R. Li, M. Aelmans, K. Chakraborty
- **Canonical Reference**: https://www.rfc-editor.org/info/rfc9583/

## Scope and Purpose

RFC 9583 provides a common reference vocabulary and taxonomy of near-term and long-term application scenarios for the Quantum Internet. Produced by the IRTF Quantum Internet Research Group (QIRG), it clarifies how quantum networking complements rather than replaces the classical Internet, and outlines the physical and protocol primitives each application class requires.

## Foundational Terminology and Primitives

- **Qubit Physical Realizations**: Quantum bits encoded in physical degrees of freedom such as photon polarization, time-bin, or frequency (for flying qubits over optical fiber/free space) or electron/nuclear spin and trapped ions (for stationary quantum memories).
- **Bell Pairs (Entanglement)**: Maximally entangled two-qubit states such as `(|00> + |11>) / sqrt(2)`, distributed across remote network nodes as the core consumable resource of a quantum network.
- **Quantum Teleportation**: Transfer of an unknown quantum state from a sender to a receiver by consuming a shared Bell pair and transmitting two classical bits of measurement outcome over a classical channel.

## Core Application Scenarios

### 1. Quantum Cryptography

- **Prepare-and-Measure QKD (e.g., BB84)**: Uses non-orthogonal measurement bases such as `{|0>, |1>}` and `{|+>, |->}` to establish information-theoretically secure symmetric keys, detecting eavesdropping via quantum state disturbance.
- **Entanglement-Based QKD**: Distributes Bell pairs to endpoints so key agreement security relies on quantum correlations without requiring trusted intermediate repeater nodes.

### 2. Distributed Quantum Sensing and Metrology

- **Clock Synchronization**: Uses shared entanglement across geographically separated atomic clocks to achieve high-precision synchronization beyond classical signal-exchange limits.
- **Long-Baseline Interferometry**: Links spatially separated optical telescopes using entangled photons to improve angular resolution.

### 3. Delegated Quantum Computation

- **Client-Server Blind Computation**: Enables a resource-constrained client to delegate quantum circuits to a remote quantum server via qubit preparation and sequential measurement exchanges, preserving confidentiality of the input, algorithm, and output.
- **Distributed Quantum Computing**: Interconnects multiple smaller quantum processors via entanglement links to execute larger composite quantum workloads.

## Architectural Implications

- **Hybrid Classical-Quantum Control Plane**: Every quantum application requires a tightly coupled classical network for heralding, basis reconciliation, teleportation corrections, and error correction.
- **Phased Deployment**: Prepare-and-measure QKD operates on early point-to-point links, whereas delegated computation and entanglement-based sensing require quantum repeaters and high-fidelity quantum memories.
