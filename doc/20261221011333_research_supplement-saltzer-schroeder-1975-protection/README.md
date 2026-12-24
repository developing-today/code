# Research Supplement: Saltzer & Schroeder (1975) -- The Protection of Information in Computer Systems (A622-A624)

- **Batch / Track**: `21513-b468` / Track A (`A622-A624`)
- **Primary Sources**:
  - J. H. Saltzer and M. D. Schroeder, _The Protection of Information in Computer Systems_, Proceedings of the IEEE, Vol. 63, No. 9, September 1975 (`https://www.cs.virginia.edu/~evans/cs551/saltzer/`)
  - NIST / Contemporary Design Reviews referencing Saltzer & Schroeder (`https://safeguard.sh/resources/blog/saltzer-schroeder-principles-in-modern-code`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Foundational Vocabulary and Protection Model

Saltzer and Schroeder (1975) systematized hardware and software protection mechanisms around core primitives that remain standard across operating systems, capability systems, and access-control specifications:

- **Principal**: The entity to which authorizations are granted and the unit of accountability.
- **Capability**: An unforgeable ticket whose presentation constitutes proof of authorization to access the named object.
- **Descriptor**: A protected value identifying or locating a protected object.
- **Complete Isolation vs. Confinement**: Separating principals with zero information flow versus allowing a borrowed program to read data without leaking it.
- **Protected Subsystem**: A domain encapsulating internal data structures accessible only through controlled entry points.

## 2. The Eight Security Design Principles

| #   | Principle                       | Core Requirement                                                           | Common Modern Failure Mode                                    |
| --- | ------------------------------- | -------------------------------------------------------------------------- | ------------------------------------------------------------- |
| 1   | **Economy of mechanism**        | Keep the protection design as small and simple as possible                 | Multiple diverging auth paths; unused complex extensions      |
| 2   | **Fail-safe defaults**          | Base access decisions on explicit permission, not exclusion (default deny) | Permissive defaults, open buckets, denylist-only firewalls    |
| 3   | **Complete mediation**          | Check every access to every object against current authority               | Stale cached allow decisions that outlive revocation          |
| 4   | **Open design**                 | Security must not depend on secrecy of the design or algorithm             | Proprietary obfuscation instead of peer-reviewed cryptography |
| 5   | **Separation of privilege**     | Require two or more independent conditions/keys for critical actions       | Single-factor or single-approver production mutations         |
| 6   | **Least privilege**             | Operate every program and user with the minimal privileges needed          | Broad wildcard tokens and long-lived admin credentials        |
| 7   | **Least common mechanism**      | Minimize mechanisms shared among mutually distrustful users                | Shared service accounts, shared caches, covert channels       |
| 8   | **Psychological acceptability** | Make the security interface align with users' mental models                | Cumbersome security workflows that users bypass               |

## 3. Specification and Design Implications for `developing-today/code`

1. **Default-Deny Authorization Specs**: Every operation-path inventory and capability gate should specify default-deny behavior (fail-safe defaults) and verify authorization on every invocation (complete mediation).
2. **Minimal Trusted Computing Base**: Keep gating logic small and centralized (economy of mechanism) to make static audits and bypass tests tractable.
3. **Principled Tension Resolution**: Where strict least privilege or separation of privilege degrades psychological acceptability, document the ergonomics and automation (e.g., short-lived scoped tokens) that keep the secure path the default path.
