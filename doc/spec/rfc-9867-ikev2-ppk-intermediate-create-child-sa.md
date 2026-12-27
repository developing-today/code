# RFC 9867: Mixing Preshared Keys in IKE_INTERMEDIATE and CREATE_CHILD_SA

- **Status:** Proposed Standard (November 2025)
- **Author:** V. Smyslov (ELVIS-PLUS)
- **Working Group / Area:** IETF IPSECME WG, Security Area
- **DOI:** `10.17487/RFC9867`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9867/
- **Program Tracking:** Refs #21513, Refs #18437, Refs #20785 (Track G, G943-G945)

## 1. Purpose and Scope

RFC 9867 extends IKEv2 (RFC 7296) to mix Post-quantum Preshared Keys (PPKs)
into two exchanges that RFC 8784 did not cover:

1. **`IKE_INTERMEDIATE` (RFC 9242):** Protects the _initial_ IKEv2 SA before
   `IKE_AUTH`, safeguarding peer identities in `IKE_AUTH` and protecting
   G-IKEv2 `GSA_AUTH` and `GSA_REGISTRATION` exchanges (RFC 9838) against
   harvest-now, decrypt-later quantum adversaries.
2. **`CREATE_CHILD_SA`:** Allows mixing fresh PPKs (such as keys supplied by
   Quantum Key Distribution, QKD) when rekeying the IKE SA or creating/rekeying
   Child SAs without tearing down and recreating the active IKE SA.

## 2. IANA Notify Message Status Types (Section 5)

RFC 9867 allocates two new IKEv2 Notify Message Status Types:

| Value   | Name               | Payload Format                                 | Exchange                              |
| ------- | ------------------ | ---------------------------------------------- | ------------------------------------- |
| `16445` | `USE_PPK_INT`      | Empty Notification Data                        | `IKE_SA_INIT`                         |
| `16446` | `PPK_IDENTITY_KEY` | Variable `PPK_ID` + 8-octet `PPK Confirmation` | `IKE_INTERMEDIATE`, `CREATE_CHILD_SA` |

## 3. Negotiation in IKE_SA_INIT (Section 3.1)

- An initiator supporting RFC 9867 includes `USE_PPK_INT` (`16445`, empty data)
  alongside `INTERMEDIATE_EXCHANGE_SUPPORTED` (RFC 9242) in `IKE_SA_INIT`.
- The initiator MAY also include RFC 8784 `USE_PPK` for fallback compatibility.
- The responder MUST return **at most one** of `USE_PPK_INT` or `USE_PPK` in
  its `IKE_SA_INIT` response -- never both.
- If PPK usage in `IKE_INTERMEDIATE` is mandatory by local policy and the peer
  omits `USE_PPK_INT`, the responder returns `NO_PROPOSAL_CHOSEN` (and the
  initiator aborts if mandatory).

## 4. Mixing PPK in IKE_INTERMEDIATE (Section 3.1)

### 4.1 Exchange Placement and Confirmation

- The initiator sends one or more `PPK_IDENTITY_KEY` (`16446`) notifications in
  the **last `IKE_INTERMEDIATE` exchange** before `IKE_AUTH`.
- Each `PPK_IDENTITY_KEY` contains a `PPK_ID` and an 8-octet `PPK Confirmation`:

  `PPK Confirmation = first 8 octets of prf(PPK, Ni | Nr | SPIi | SPIr)`

  where `Ni`, `Nr`, `SPIi`, and `SPIr` are from `IKE_SA_INIT`.

- The responder locates a matching `(PPK_ID, PPK)` whose computed confirmation
  matches the 8-octet tag and replies with an RFC 8784 `PPK_IDENTITY` notify
  containing the selected `PPK_ID`.
- If no PPK matches and PPK is mandatory, the responder fails the exchange with
  `AUTHENTICATION_FAILED`.

### 4.2 Key Derivation (Section 3.1.1)

PPK key mixing in `IKE_INTERMEDIATE` is applied **last**, after any other
`IKE_INTERMEDIATE` key updates (such as additional key exchanges per RFC 9370):

```
SKEYSEED' = prf+(PPK, SK_d)
{SK_d | SK_ai | SK_ar | SK_ei | SK_er | SK_pi | SK_pr}
    = prf+(SKEYSEED', Ni | Nr | SPIi | SPIr)
```

The newly derived keys immediately replace the IKE SA keys used for `IKE_AUTH`
and subsequent exchanges.

## 5. Mixing PPK in CREATE_CHILD_SA (Section 3.2)

### 5.1 Exchange and Confirmation

- During an active IKE SA, either peer initiating `CREATE_CHILD_SA` (to rekey
  the IKE SA or create/rekey a Child SA) MAY include one or more
  `PPK_IDENTITY_KEY` (`16446`) notifications.
- The 8-octet confirmation tag is computed using the `CREATE_CHILD_SA`
  initiator nonce `Ni` and the **current IKE SA** SPIs:

  `PPK Confirmation = first 8 octets of prf(PPK, Ni | SPIi | SPIr)`

- The responder selects a matching PPK and returns RFC 8784 `PPK_IDENTITY`.
- If no PPK matches and PPK is mandatory for the exchange, the responder
  returns `NO_PROPOSAL_CHOSEN`.

### 5.2 Key Derivation (Section 3.2.1)

When a PPK is mixed in `CREATE_CHILD_SA`:

```
SK_d' = prf+(PPK, SK_d)
```

`SK_d'` is substituted in place of `SK_d` in the standard RFC 7296 Section 2.17
(Child SA key material) and Section 2.18 (IKE SA rekeying) derivations, as well
as RFC 9370 Section 2.2.4 (additional key exchanges during `CREATE_CHILD_SA`).

## 6. Security Considerations and Deployment Notes

1. **Identity protection:** Mixing PPK in `IKE_INTERMEDIATE` ensures `IDi` and
   `IDr` in `IKE_AUTH` are encrypted under post-quantum-hardened keys.
2. **Freshness / QKD integration:** `CREATE_CHILD_SA` PPK mixing enables
   periodic injection of fresh externally distributed keys (Appendix A) without
   disrupting active IKE SA state.
3. **Confirmation tag scope:** The 8-octet `PPK Confirmation` binds the PPK to
   the exchange nonces and IKE SPIs, allowing unambiguous key selection when
   multiple PPKs share an identifier or rotate concurrently.

## 7. Implementation Checklist

- [ ] Allocate and handle Notify Status Types `16445` (`USE_PPK_INT`) and
      `16446` (`PPK_IDENTITY_KEY`).
- [ ] Enforce mutual exclusion of `USE_PPK_INT` and `USE_PPK` in `IKE_SA_INIT`
      responses.
- [ ] Compute `PPK Confirmation` as `first 8 octets of prf(PPK, Ni | Nr | SPIi | SPIr)`
      in the final `IKE_INTERMEDIATE` and `first 8 octets of prf(PPK, Ni | SPIi | SPIr)`
      in `CREATE_CHILD_SA`.
- [ ] Apply `SKEYSEED' = prf+(PPK, SK_d)` last in `IKE_INTERMEDIATE` (after
      RFC 9370 key updates) and `SK_d' = prf+(PPK, SK_d)` in `CREATE_CHILD_SA`.
- [ ] Return `AUTHENTICATION_FAILED` (in `IKE_INTERMEDIATE`) or
      `NO_PROPOSAL_CHOSEN` (in `IKE_SA_INIT` / `CREATE_CHILD_SA`) on mandatory PPK
      mismatch.
