# RFC 9370: Multiple Key Exchanges in IKEv2 for Post-Quantum Hybrid Security

- **Batch**: `21513-b241` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B319`-`B321`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Purpose and Threat Model

RFC 9370 ("Multiple Key Exchanges in the Internet Key Exchange Protocol Version 2 (IKEv2)", May 2023) extends IKEv2 so two peers can execute up to eight sequential key exchanges -- one initial exchange plus up to seven additional key exchanges -- when establishing an IKE Security Association (SA) or Child SA.

Its primary driver is post-quantum hybrid migration: combining a classical Diffie-Hellman exchange (such as X25519 or ECDH) with one or more post-quantum Key Encapsulation Mechanisms (such as ML-KEM-512/768/1024) so the resulting session keys remain protected against passive harvest-now-decrypt-later adversaries as long as at least one negotiated key exchange method remains unbroken. RFC 9370 explicitly notes that active quantum attacks on authentication are out of scope and handled separately.

## 2. Transform Type Renaming and Additional Key Exchange Transforms

- **Transform Type 4**: Renamed in IANA registries from "Diffie-Hellman Group (D-H)" to "Key Exchange Method (KE)".
- **Seven Additional Transform Types**: RFC 9370 defines seven new Transform Types (`ADDKE1` through `ADDKE7`) that share the same Transform ID namespace as Transform Type 4.
- **Minimal Wire Overhead**: Peers only transmit key shares for the transforms actually selected during negotiation, avoiding sending unused large post-quantum public keys in `IKE_SA_INIT`.

## 3. Protocol Flow and Fragmentation Handling

Large post-quantum KEM payloads frequently exceed path MTU and would suffer IP-layer fragmentation drops if carried in `IKE_SA_INIT`, which cannot use IKEv2-level fragmentation. RFC 9370 solves this by pairing with `IKE_INTERMEDIATE` (RFC 9242):

1. **`IKE_SA_INIT` (Negotiation)**: The initiator proposes Transform Type 4 plus one or more `ADDKE*` transforms in the SA payload and advertises `N(INTERMEDIATE_EXCHANGE_SUPPORTED)`. The responder selects one transform per type and replies with its chosen proposal and `N(INTERMEDIATE_EXCHANGE_SUPPORTED)`.
2. **`IKE_INTERMEDIATE` (Additional Key Exchanges)**: For each agreed additional key exchange (in transform order), peers run a separate `IKE_INTERMEDIATE` exchange carrying the `KE` payloads. Because `IKE_INTERMEDIATE` messages are encrypted and protected under the current IKE SA keys, they support standard IKEv2 fragmentation (RFC 7383).
3. **Iterative Key Material Mixing**: After each `IKE_INTERMEDIATE` round, the peers mix the newly derived shared key material into `SKEYSEED` and recompute all `SK_*` keys (`SK_d`, `SK_ai`, `SK_ar`, `SK_ei`, `SK_er`, `SK_pi`, `SK_pr`). The final IKE SA keys depend on every completed exchange.
4. **`IKE_AUTH`**: Runs after all additional key exchanges complete, authenticating the full transcript including the `IKE_INTERMEDIATE` exchanges.
5. **`CREATE_CHILD_SA` and `IKE_FOLLOWUP_KE`**: Child SA creation and IKE SA rekeying also support multiple key exchanges by performing follow-up exchanges after the initial `CREATE_CHILD_SA` round.

## 4. Operational and Interoperability Notes

- **Fragmentation and Middleboxes**: Gateways enabling classical ECDH + ML-KEM via RFC 9370 must enable IKEv2 fragmentation and verify firewall/NAT traversal for multi-fragment `IKE_INTERMEDIATE` exchanges.
- **Deployment Ecosystem**: Implementations such as strongSwan 6.0+ (with proposals like `x25519-ke1_mlkem768`) and commercial IPsec gateways already implement RFC 9370 alongside RFC 9242.
- **Downgrade Resilience**: Because `IKE_SA_INIT` proposals and `IKE_INTERMEDIATE` transcripts are bound into `IKE_AUTH`, an active downgrade attacker cannot silently strip negotiated `ADDKE*` rounds without causing authentication failure.

## 5. Sources

- RFC 9370: Multiple Key Exchanges in the Internet Key Exchange Protocol Version 2 (IKEv2): https://www.rfc-editor.org/info/rfc9370/
- IETF Datatracker History for RFC 9370: https://datatracker.ietf.org/doc/rfc9370/history/
