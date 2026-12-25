# Research Supplement: Birrell & Nelson (1984) -- Implementing Remote Procedure Calls

- **Batch**: `21513-b394` (Track A, cells `A523-A525`)
- **Primary Sources**:
  - A. D. Birrell and B. J. Nelson, "Implementing Remote Procedure Calls," _ACM Transactions on Computer Systems (TOCS)_, vol. 2, no. 1, pp. 39-59, February 1984 (<https://www.semanticscholar.org/paper/Implementing-remote-procedure-calls-Birrell-Nelson/21474d50689bb4b4af6399c4bae2cb612f382713>)
  - Course PDF mirror (University of Michigan EECS): <https://web.eecs.umich.edu/~mosharaf/Readings/RPC.pdf>

## 1. Five-Component Stub Architecture

Built for the Xerox PARC Cedar environment, Birrell and Nelson's RPC design structures every remote invocation across five components: the **user** (caller), **user-stub**, **RPCRuntime**, **server-stub**, and **server** (callee).

- **Interface Modules & Lupine**: Programmers declare procedure signatures in a typed interface module; the stub generator (**Lupine**) compiles client and server stubs that marshal/unmarshal arguments and verify that parameters do not rely on a shared address space.
- **Transparency Goal**: Absent machine or network failures, calling a remote procedure through stubs behaves like a local procedure call; binding user and server directly on one machine without stubs preserves identical semantics.

## 2. Dynamic Binding via Grapevine

- **Name & Location Resolution**: Importers look up service instances through the **Grapevine** distributed database, which returns candidate network addresses for exporters implementing the interface.
- **Proximity-Ordered Selection**: `RPCRuntime` probes candidate addresses in an order favoring the closest responsive exporter, enabling transparent binding to replicated services and dynamic multi-exporter bindings.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the paper URLs resolve.
  - A. D. Birrell and B. J. Nelson, "Implementing Remote Procedure Calls," *ACM Transactions on Computer Systems (TOCS)*, vol. 2, no. 1, pp. 39-59, February 1984 (<https://www.semanticscholar.org/paper/Implementing-remote-procedure-calls-Birrell-Nelson/21474d50689bb4b4af6399c4bae2cb612f382713>)
