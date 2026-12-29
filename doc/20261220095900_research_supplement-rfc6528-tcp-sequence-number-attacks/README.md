# Research Supplement: RFC 6528 -- Defending against Sequence Number Attacks

- **Batch / Track / Cells**: `21513-b437` / Track B / `B580-B582`
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - F. Gont and S. Bellovin, "Defending against Sequence Number Attacks", RFC 6528, IETF Standards Track, February 2012 (`https://www.rfc-editor.org/info/rfc6528/`, DOI `https://doi.org/10.17487/RFC6528`)
  - Status context: Obsoletes RFC 1948, updated RFC 793, and later consolidated into RFC 9293 (Transmission Control Protocol).

## 1. Threat Model: Off-Path Sequence Number Prediction

RFC 793 originally specified a global 32-bit Initial Sequence Number (ISN) counter incremented every 4 microseconds. Because that clock-driven progression is predictable across connections, an off-path attacker can:

1. Open a legitimate connection to a target host to observe its current ISN (`ISNb`).
2. Impersonate a trusted peer IP address and send a spoofed `SYN` packet.
3. Guess the target's `SYN-ACK` sequence number within a small window and forge the completing `ACK` (plus injected payload) without ever seeing the target's reply packets.

Beyond address-based trust exploitation (historically `rsh` / `rlogin`), predictable ISNs also enable off-path connection resets and data injection attacks.

## 2. Cryptographic Per-Connection ISN Generation

RFC 6528 formalizes and updates RFC 1948 on the Standards Track by separating each 4-tuple connection's sequence number space using a keyed cryptographic function:

```text
ISN = M + F(localip, localport, remoteip, remoteport, secretkey)
```

- **`M`**: A monotonically increasing 4-microsecond timer (preserving RFC 793 quiet-time wrap semantics so old duplicate segments from previous incarnations of the same 4-tuple are rejected).
- **`F(...)`**: A cryptographic hash or pseudorandom function (such as MD5 historically, or stronger modern PRFs/SipHash) evaluated over the full connection 4-tuple and a host-local `secretkey`.
- **Per-Tuple Isolation**: Two different 4-tuples experience an unpredictable offset between their ISN streams, so probing one connection reveals no useful information about another connection's ISN.

## 3. Key Management and Security Considerations

- **Secret Key Entropy**: RFC 6528 recommends a secret key length of at least 128 bits, initialized from a true random source (per RFC 4086) or per-host secret entropy at boot.
- **Key Rotation Caveats**: Rotating `secretkey` periodically (after time expiration or heavy usage) limits key exposure, but naive rotation can cause an ISN jump backward for a rapidly reused 4-tuple, risking `TIME-WAIT` incarnation collisions. Implementations that rotate keys must preserve monotonic offsets or ensure sufficient quiet time.
- **Scope Limits**: Cryptographic ISN generation prevents blind off-path ISN guessing during the handshake, but does not protect against on-path eavesdroppers who can observe live sequence numbers on the wire; authenticated transport (TLS, IPsec, TCP-AO) is required against on-path attackers.

## 4. Verification & Handoff Notes

- Docs-only additive supplement; `compiled_by_producer: false`.
- Integrator verification: check ASCII cleanliness, confirm primary source URLs resolve, and run repository markdown/doc checks if configured.
