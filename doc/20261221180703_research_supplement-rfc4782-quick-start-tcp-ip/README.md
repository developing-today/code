# Research Supplement: RFC 4782 -- Quick-Start for TCP and IP

- **Batch**: `21513-b502` (`code-producer-seat`, Track B `B667-B669`)
- **Primary Source**: S. Floyd, M. Allman, A. Jain, P. Sarolahti, _Quick-Start for TCP and IP_, IETF RFC 4782, Experimental, January 2007 ([RFC Editor](https://www.rfc-editor.org/info/rfc4782/)).
- **Related Standards**: RFC 3390 / RFC 6928 (TCP Initial Window), RFC 3697 (IPv6 Flow Label Specification), RFC 2119 (Requirement Levels).

## 1. Problem Statement: Slow-Start Latency on High-BDP Paths

Standard TCP slow-start begins with a small initial congestion window (`IW`) and doubles `cwnd` once per round-trip time (RTT). On high-bandwidth, high-latency paths (such as satellite links or intercontinental enterprise backbones), short-to-medium flows finish before slow-start ever reaches link capacity, and even large transfers waste many RTTs ramping up -- or overshoot and cause burst packet drops.

RFC 4782 defines **Quick-Start**, an experimental router-assisted mechanism allowing end hosts to request explicit permission from routers along the path to start sending at a higher initial rate (or resume after an idle period).

## 2. Protocol Mechanics (Sections 2-4)

### 2.1 The 8-Byte IP Quick-Start Option

A sender attaches an 8-byte Quick-Start IP option (IPv4 option or IPv6 Hop-by-Hop option) to a packet (typically the TCP `SYN` or a mid-connection packet):

- **Function (4 bits)**: `0000` indicates a `Rate Request`.
- **Rate Request (4 bits)**: Encodes a discrete requested sending rate from `80 Kbps` up to `1.3 Gbps` (with `0` meaning no rate approved).
- **QS TTL (8 bits)**: Initialized by the sender to a random value; every Quick-Start-capable router along the path decrements `QS TTL` by 1 in lockstep with the IP TTL / Hop Limit.
- **QS Nonce (30 bits)**: Random nonce used to detect misbehaving receivers that attempt to inflate the approved rate.

### 2.2 Router Processing and Receiver Feedback

1. Each router along the path checks whether its outgoing link is underutilized. If it supports the requested rate, it leaves `Rate Request` unchanged; if capacity is lower, it decrements `Rate Request` to a sustainable level (and updates random bits of `QS Nonce` corresponding to each decrement); if congested, it zeros `Rate Request`.
2. The receiver copies the final `Rate Request`, `QS Nonce`, and `TTL Diff = (IP TTL - QS TTL) mod 256` into the **TCP Quick-Start Response Option** (e.g., on `SYN-ACK`).
3. The sender verifies that `TTL Diff` matches the exact number of IP hops traversed (confirming **every** router along the path understood and approved Quick-Start) and checks `QS Nonce` integrity.
4. If approved, the sender computes `cwnd` from the approved rate and measured RTT, and **paces** the initial window evenly over one RTT rather than blasting a back-to-back burst. If any router did not approve (or dropped the IP-option packet), the sender falls back cleanly to standard TCP slow-start.

## 3. Security and Deployment Realities

- **Receiver cheating protection**: Updating 2 random bits of `QS Nonce` per rate-request decrement gives a lying receiver only a `1/4` chance per single-step inflation (`1/16` for two steps, etc.) of guessing the original nonce.
- **Middleboxes and IP options (Section 4.7.2, 5-6)**: On the public Internet, routers and firewalls routinely drop or slow-path packets carrying IPv4 options or IPv6 Hop-by-Hop headers, and IPsec AH / MPLS tunnels complicate mutable header fields. Consequently, RFC 4782 was scoped primarily for **controlled intranet, campus, or satellite networks** rather than the open Internet.
- **Modern context**: While router-assisted Quick-Start did not see public-Internet adoption, its pacing insight and desire to avoid slow-start ramp penalties directly influenced modern paced congestion control (BBR, FQ pacing) and careful-resume drafts in QUIC (`draft-ietf-tsvwg-careful-resume`).

## 4. References

1. S. Floyd, M. Allman, A. Jain, P. Sarolahti, _RFC 4782: Quick-Start for TCP and IP_, January 2007: https://www.rfc-editor.org/info/rfc4782/
