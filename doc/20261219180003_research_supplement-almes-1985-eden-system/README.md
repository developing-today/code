# Research Supplement: Almes et al. (1985) -- The Eden System (A538-A540)

- **Batch**: `21513-b405` (`offset-producer-seat`)
- **Track**: Track A (`A538-A540`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Base SHA**: `8e9c9fcb75d1720e78df70117cc0a27db7df041d`
- **Primary Sources**:
  - G. T. Almes, A. P. Black, E. D. Lazowska, and J. D. Noe, _The Eden System: A Technical Review_, IEEE Transactions on Software Engineering (1985): https://www.researchgate.net/publication/3188595_The_Eden_System_A_Technical_Review
  - University of Washington Technical Report 85-09-01, _The Eden Programming Language_ (1985): http://web.cecs.pdx.edu/~black/publications/85-09-01.pdf
  - University of Washington, _The Eden Project: A Final Report_: https://web.cecs.pdx.edu/~black/publications/Eden%20Final%20Report.pdf

## 1. Historical Context and Architectural Goal

Developed at the **University of Washington**, the **Eden** project was a five-year experiment in designing, building, and operating an "integrated distributed" system across locally networked workstations. Eden deliberately merged three operating-system research threads:

1. **Object-oriented protection** (descending from Hydra),
2. **Integrated distributed operating systems** (comparable to LOCUS and Apollo DOMAIN), and
3. **Remote Procedure Call (RPC)** communication (comparable to Xerox Cedar RPC).

## 2. Core Abstractions: Active Objects, Capabilities, and Checkpointing

1. **Active Durable Objects ("Ejects")**: Eden objects (also called _Ejects_) are the sole durable entities in the system, subsuming programs, files, and abstract data types. Unlike passive Smalltalk objects where caller threads enter and leave, Eden objects are **autonomous**: each contains one or more internal processes that can run background activity in addition to servicing requests.
2. **Unforgeable Capabilities (Not Network Addresses)**: Every object has a unique identifier; a **capability** pairs that unique identifier with a set of access rights and is protected against forgery by the system. Possession of a capability with appropriate rights is the only authorization required to invoke a server object.
3. **Location-Independent Invocation & Mobility**: Objects are **mobile**, and locating an object from its capability is handled transparently by the system with binding performed per invocation rather than statically once.
4. **Checkpoint Instead of Built-in Kernel Transactions**: Permanence across crashes is provided by a **checkpoint** primitive that writes selected internal state to stable storage. Unlike Argus or Clouds, Eden intentionally omitted built-in kernel transaction primitives, leaving applications to compose application-specific transaction protocols from `checkpoint` and `invocation`.
5. **Eden Programming Language (EPL)**: Experience with raw untyped kernel invocations motivated **EPL** (built on Concurrent Euclid), which provided structured syntax for capabilities, checkpointable state declarations, and runtime parameter signature checking on invocations (`EPLWrongParameters` on mismatch).

## 3. Relevance to `developing-today/code`

- **Capability-Addressed Local-First Services**: Eden's separation of unforgeable capability identity from physical node location directly anticipates modern content- and key-addressed peer-to-peer service routing.
- **Minimal Durability Primitives vs. Monolithic Transactions**: Eden's choice to provide a composable `checkpoint` + `invocation` substrate rather than hard-wiring one global transaction model informs lightweight state-persistence designs in distributed actor and sync runtimes.
