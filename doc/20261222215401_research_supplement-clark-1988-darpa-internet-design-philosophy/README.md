# David D. Clark (1988): The Design Philosophy of the DARPA Internet Protocols

- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Batch / Cells**: `21513-b554` / Track A (`A736-A738`)
- **Primary Sources**:
  - [The Design Philosophy of the DARPA Internet Protocols -- ACM SIGCOMM CCR Archive](http://ccr.sigcomm.org/archive/1995/jan95/ccr-9501-clark.pdf)
  - [The Design Philosophy of the DARPA Internet Protocols (with 2013 commentary) -- MIT 6.033](https://web.mit.edu/6.033/www/papers/darpa.pdf)
  - [The Design Philosophy of the DARPA Internet Protocols -- Princeton COS 461](http://www.cs.princeton.edu/courses/archive/spr13/cos461/papers/clark88.pdf)

## 1. Fundamental Goal and Historical Evolution

Originally published at ACM SIGCOMM 1988, David D. Clark's paper documents the prioritized goals that shaped the DARPA Internet protocol suite (IP and TCP). The **top-level fundamental goal** was to develop an effective technique for **multiplexed utilization of existing interconnected networks** -- specifically interconnecting disparate packet-switched networks such as the ARPANET and the ARPA packet radio network rather than designing a single unified multimedia network.

Crucially, Clark notes that defining traits of the Internet architecture -- including the connectionless datagram model and the explicit split into separate IP and TCP layers -- were not emphasized in the earliest proposal, but emerged iteratively through implementation and testing.

## 2. Prioritized Second-Level Goals

Clark lists seven second-level goals in strict priority order, noting that a different ordering (for example, placing accountability or cost-effectiveness first) would have yielded a fundamentally different architecture:

1. **Survivability**: Internet communication must continue despite loss of networks or gateways.
2. **Service Diversity**: The Internet must support multiple types of communications service (not solely reliable byte streams).
3. **Network Heterogeneity**: The Internet architecture must accommodate a wide variety of underlying networks with minimal assumptions about what each network provides.
4. **Distributed Management**: The architecture must permit distributed management of its resources.
5. **Cost Effectiveness**: The architecture must be cost effective.
6. **Low Host-Attachment Effort**: Host attachment must require a low level of effort.
7. **Accountability**: Resources used in the Internet architecture must be accountable (ranked lowest in the original 1988 list).

## 3. Architectural Consequences

- **Stateless Gateways & End-Host Transport**: Pushing reliable delivery (sequencing, retransmission, acknowledgment) into host-resident transport protocols like TCP means reliability is engineered once per host, keeping gateway/router state minimal and simplifying interface software for new underlying networks.
- **Connectionless Datagrams as the Narrow Waist**: Gateways make minimal assumptions about underlying links and do not hold per-flow state, allowing communication to survive intermediate link or gateway failures as long as a path exists.
- **Slower Internet-Level Failure Detection**: Because the architecture avoids relying on link-specific error reporting, failure detection occurs via end-to-end Internet-level mechanisms, trading slower and less specific error localization for broad survivability and heterogeneity.
