# RFC 9987: Secure Shell (SSH) Agent Protocol

- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** SSHM / SEC
- **Published:** May 2026
- **Author:** D. Miller (OpenSSH)
- **DOI:** 10.17487/RFC9987
- **Canonical Source:** https://www.rfc-editor.org/info/rfc9987/

## 1. Overview and Scope

RFC 9987 standardizes the packetized, client-driven request-response protocol used by SSH clients and tools to communicate with a local or forwarded SSH key agent holding private keys. Replies are sent strictly in order; an agent never sends unsolicited messages.

All primitive wire types (`byte`, `uint32`, `string`, `mpint`) follow RFC 4251 Section 5. Every message is framed as:

```
uint32           length
byte             type
byte[length - 1] contents
```

## 2. Message Type Numbers (Sections 5 & 8.1)

### 2.1 Client Requests (`SSH_AGENTC_*`)

| Code | Name                                       | Purpose                                                                       |
| ---- | ------------------------------------------ | ----------------------------------------------------------------------------- |
| `11` | `SSH_AGENTC_REQUEST_IDENTITIES`            | List available public keys and UTF-8 comments                                 |
| `13` | `SSH_AGENTC_SIGN_REQUEST`                  | Request private-key signature (`key blob`, `data`, `uint32 flags`)            |
| `17` | `SSH_AGENTC_ADD_IDENTITY`                  | Load key (`key type`, `key data`, `comment`)                                  |
| `18` | `SSH_AGENTC_REMOVE_IDENTITY`               | Remove specific key by public `key blob`                                      |
| `19` | `SSH_AGENTC_REMOVE_ALL_IDENTITIES`         | Remove all loaded keys (SHOULD honour regardless of local policy)             |
| `20` | `SSH_AGENTC_ADD_SMARTCARD_KEY`             | Load token-hosted keys (`token id`, `PIN`)                                    |
| `21` | `SSH_AGENTC_REMOVE_SMARTCARD_KEY`          | Remove token-hosted keys from agent (`token id`, `PIN`; does not erase token) |
| `22` | `SSH_AGENTC_LOCK`                          | Temporarily lock agent with `passphrase`                                      |
| `23` | `SSH_AGENTC_UNLOCK`                        | Unlock agent with matching `passphrase`                                       |
| `25` | `SSH_AGENTC_ADD_ID_CONSTRAINED`            | Load key with trailing `constraint[]`                                         |
| `26` | `SSH_AGENTC_ADD_SMARTCARD_KEY_CONSTRAINED` | Load token keys with trailing `constraint[]`                                  |
| `27` | `SSH_AGENTC_EXTENSION`                     | Send named extension request (`extension type`, `contents`)                   |

### 2.2 Agent Replies (`SSH_AGENT_*`)

| Code | Name                           | Purpose                                                                       |
| ---- | ------------------------------ | ----------------------------------------------------------------------------- |
| `5`  | `SSH_AGENT_FAILURE`            | Generic failure (also MUST be returned for unknown/unsupported types)         |
| `6`  | `SSH_AGENT_SUCCESS`            | Generic success                                                               |
| `12` | `SSH_AGENT_IDENTITIES_ANSWER`  | `uint32 nkeys` followed by `(string key_blob, string comment)` entries        |
| `14` | `SSH_AGENT_SIGN_RESPONSE`      | `string signature` in algorithm-specific SSH wire format                      |
| `28` | `SSH_AGENT_EXTENSION_FAILURE`  | Extension-specific failure (distinguishes failure from unsupported extension) |
| `29` | `SSH_AGENT_EXTENSION_RESPONSE` | `string extension_type` + extension-specific payload                          |

Reserved numbers: `0` (reserved), `1-4`, `7-10`, `15-16`, `24` (legacy SSHv1, MUST NOT be reused otherwise), `240-255` (Private Use).

## 3. Supported Key Formats, Constraints & Signature Flags (Sections 5.2, 5.6, 8.2-8.3)

### 3.1 Key Data Encodings

- **DSA (`ssh-dss`):** `mpint p, q, g, y, x` (RFC 4253 / FIPS 186-4).
- **ECDSA (`ecdsa-sha2-*`):** `string ecdsa_curve_name`, `string Q`, `mpint d` (RFC 5656 / FIPS 186-5).
- **EdDSA (`ssh-ed25519`, `ssh-ed448`):** `string ENC(A)`, `string k || ENC(A)` (RFC 8709 / RFC 8032).
- **RSA (`ssh-rsa`):** `mpint n, e, d, iqmp, p, q` (RFC 4253 / FIPS 186-5).
- **Other Keys:** Vendor-specific key types MUST use RFC 4251 Section 6 domain-qualified naming until allocated by IANA.

### 3.2 Key Constraints (Fail-Closed Parsing)

If an agent encounters any unrecognized or unsupported constraint, it **MUST** abort parsing, refuse the add request, and reply with `SSH_AGENT_FAILURE`.

- `1` (`SSH_AGENT_CONSTRAIN_LIFETIME`): `uint32 seconds` -- auto-delete key after duration.
- `2` (`SSH_AGENT_CONSTRAIN_CONFIRM`): require explicit user confirmation per signature operation.
- `255` (`SSH_AGENT_CONSTRAIN_EXTENSION`): `string extension_name` (UTF-8; vendor extensions domain-suffixed) + `byte[] details`.
- `0`: Reserved.

Re-adding an already-loaded key SHOULD replace its previous constraints with those in the new request.

### 3.3 Signature Flags (`SSH_AGENTC_SIGN_REQUEST`)

- `0x00000001`: Reserved (historical).
- `0x00000002` (`SSH_AGENT_RSA_SHA2_256`): Request `rsa-sha2-256` signature (RFC 8332, valid for `ssh-rsa` only).
- `0x00000004` (`SSH_AGENT_RSA_SHA2_512`): Request `rsa-sha2-512` signature (RFC 8332, valid for `ssh-rsa` only).

### 3.4 Extensions & `query` (Section 5.8)

- `SSH_AGENTC_EXTENSION` with `"query"` returns `SSH_AGENT_EXTENSION_RESPONSE` containing `"query"` and `string[] supported_extension_types`.
- Unsupported extensions MUST return `SSH_AGENT_FAILURE`; supported extensions that fail SHOULD return `SSH_AGENT_EXTENSION_FAILURE`.

## 4. Local Transport & SSH Agent Forwarding (Sections 6-7)

- **Local Endpoints:** Unix domain socket (Unix-like) or Windows Named Pipe, commonly located via `SSH_AUTH_SOCK`.
- **Advertising Support (RFC 8308):** Server advertises `string "agent-forward"`, `string "0"` in `SSH_MSG_EXT_INFO`.
- **Channel Request (Section 7.2):** `SSH_MSG_CHANNEL_REQUEST` with `"agent-req"` (only if explicitly advertised) or legacy `"auth-agent-req@openssh.com"`.
- **Channel Open (Section 7.3):** Server opens dedicated channel via `SSH_MSG_CHANNEL_OPEN` with `"agent-connect"` (only if advertised) or `"auth-agent@openssh.com"`.
- Clients SHOULD support multiple concurrent forwarded connections and **MUST** refuse unauthorized agent connection requests when forwarding was not requested or desired.

## 5. IANA Considerations (Section 9)

Establishes five Expert Review registries under `Secure Shell (SSH) Protocol Parameters`:

1. `SSH Agent Protocol Message Type Numbers`
2. `SSH Agent Key Constraint Numbers`
3. `SSH Agent Key Constraint Extension Names`
4. `SSH Agent Signature Flags` (powers of two up to `0x80000000`)
5. `SSH Agent Extension Request Names` (initial entry: `query`)

Adds `agent-forward` (Extension Names), `agent-req` (Channel Request Names), and `agent-connect` (Channel Types).

## 6. Security Considerations (Section 10)

- The agent protocol itself has no authentication or transport encryption; socket permissions / `SO_PEERCRED` (Unix) or security descriptors (Windows Named Pipes) are mandatory access controls.
- Agents should disable debugging and core dumps to protect key memory, and SHOULD use side-channel-resistant cryptographic implementations.
- SSH clients SHOULD NOT enable agent forwarding by default; agents SHOULD restrict key visibility on forwarded connections.
- Token/PKCS#11 shared libraries SHOULD be restricted to trusted paths and isolated in a separate IPC process.
- `SSH_AGENTC_UNLOCK` SHOULD implement brute-force countermeasures (backoff delays, lockout, or key wipe after threshold failures).

## 7. Implementation Checklist

- [ ] Frame messages as `uint32 length || byte type || byte[length - 1] contents` and enforce strict request-response ordering.
- [ ] Fail closed (`SSH_AGENT_FAILURE`) on unknown message types, unsupported signature flags, and unrecognized constraints.
- [ ] Support `SSH_AGENT_RSA_SHA2_256` (`0x02`) and `SSH_AGENT_RSA_SHA2_512` (`0x04`) for `ssh-rsa` keys.
- [ ] Implement `query` extension and distinguish `SSH_AGENT_EXTENSION_FAILURE` (`28`) from unsupported `SSH_AGENT_FAILURE` (`5`).
- [ ] Gate `"agent-req"` / `"agent-connect"` behind RFC 8308 `"agent-forward"` advertisement, falling back to OpenSSH names only when needed, and reject unsolicited forwarding channel opens.
- [ ] Harden socket/pipe ACLs, memory dump protections, and unlock brute-force throttling.
