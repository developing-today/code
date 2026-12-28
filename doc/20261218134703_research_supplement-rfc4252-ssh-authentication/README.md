# Research Supplement: RFC 4252 SSH Authentication Protocol

- **Batch**: `21513-b349` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B463`-`B465`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: T. Ylonen and C. Lonvick, _The Secure Shell (SSH) Authentication Protocol_, RFC 4252, January 2006 -- https://www.rfc-editor.org/rfc/rfc4252

## 1. Service Activation and Core Message State Machine (B463)

RFC 4252 defines the `ssh-userauth` service running over the encrypted, integrity-protected SSH transport layer (RFC 4253).

- **Service Startup**: The client sends `SSH_MSG_SERVICE_REQUEST("ssh-userauth")` and awaits `SSH_MSG_SERVICE_ACCEPT`.
- **Core Request (`SSH_MSG_USERAUTH_REQUEST`, Message 50)**:
  - Fields: `string user name` (UTF-8), `string service name` (typically `"ssh-connection"`), `string method name`, followed by method-specific fields.
- **Server Responses**:
  - `SSH_MSG_USERAUTH_FAILURE` (51): Carries `name-list authentications that can continue` and `boolean partial success`.
  - `SSH_MSG_USERAUTH_SUCCESS` (52): Sent **exactly once** when authentication is fully complete; immediately starts the requested service (`ssh-connection`).
  - `SSH_MSG_USERAUTH_BANNER` (53): Optional UTF-8 pre-login notice displayable to the user before authentication finishes.
- **Immutable Identity Binding**: If a client changes `user name` or `service name` across subsequent `SSH_MSG_USERAUTH_REQUEST` messages after a failed attempt, the server MUST either disconnect or discard prior partial-success state.

## 2. Authentication Methods and `session_id` Signature Binding (B464)

RFC 4252 defines four standard methods:

1. **`"none"` (Section 5.2)**: Used to query the server's `authentications that can continue` list (or log in when no auth is required). Servers generally reject `"none"` with `SSH_MSG_USERAUTH_FAILURE`.
2. **`"publickey"` (Section 7)**: Supports a two-phase probe-then-sign flow:
   - **Probe (`boolean FALSE`)**: Sends algorithm name and public key blob without a signature. If the key is acceptable, the server replies with `SSH_MSG_USERAUTH_PK_OK` (60), avoiding unnecessary hardware-token or passphrase prompts.
   - **Signed Proof (`boolean TRUE`)**: Includes a signature computed over:
     `string session_id || byte SSH_MSG_USERAUTH_REQUEST (50) || string user_name || string service_name || string "publickey" || boolean TRUE || string algorithm_name || string public_key_blob`.
   - Binding `session_id` (from RFC 4253 initial KEX hash `H`) cryptographically prevents man-in-the-middle replay of authentication signatures across SSH sessions.
3. **`"password"` (Section 8)**: Carries `boolean FALSE` + `string plaintext password` (protected by the transport cipher), or `boolean TRUE` + old/new passwords when responding to `SSH_MSG_USERAUTH_PASSWD_CHANGEREQ` (60).
4. **`"hostbased"` (Section 9)**: Authenticates via the client host's private key signed over `session_id`, user name, service name, `"hostbased"`, key algorithm, host key blob, client host name, and client user name.

## 3. Multi-Factor Chaining (`partial success`) and Spec-Gen Invariants (B465)

- **Multi-Factor Authentication via `partial success`**: When a server requires multiple methods (e.g., `publickey` AND `keyboard-interactive`), a valid first method returns `SSH_MSG_USERAUTH_FAILURE` with `partial success = TRUE` and an updated `authentications that can continue` list naming the remaining required methods.
- **Method-Specific Message Number Reuse (60-79)**: Message numbers `60..79` are context-dependent per active authentication method (e.g., `60` is `SSH_MSG_USERAUTH_PK_OK` for `publickey` and `SSH_MSG_USERAUTH_PASSWD_CHANGEREQ` for `password`); parsers must dispatch on the currently pending request method.
- **Parser & State-Machine Test Targets**:
  1. Verify `publickey` signature verification fails if `session_id` differs from the active transport's initial KEX hash `H`.
  2. Verify `SSH_MSG_USERAUTH_SUCCESS` terminates the `ssh-userauth` phase and subsequent `SSH_MSG_USERAUTH_REQUEST` messages are ignored or rejected.
  3. Verify `partial success = TRUE` transitions the allowed-methods state rather than granting access, and changing `user name` resets partial state.
  4. Verify message code `60` dispatches unambiguously based on the active method (`publickey` vs. `password`).
- **Primary Source**: T. Ylonen and C. Lonvick, _The Secure Shell (SSH) Authentication Protocol_, RFC 4252, January 2006 -- https://www.rfc-editor.org/rfc/rfc4252
