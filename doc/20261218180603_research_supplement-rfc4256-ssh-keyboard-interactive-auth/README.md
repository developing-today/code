# Research Supplement: RFC 4256 -- SSH `keyboard-interactive` Authentication

- **Batch**: `21513-b358` (`code-producer-seat`)
- **Track / Cells**: Track B (`B475`-`B477`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: F. Cusack and M. Forssen, _Generic Message Exchange Authentication for the Secure Shell Protocol (SSH)_, RFC 4256 -- https://www.rfc-editor.org/rfc/rfc4256

## 1. Protocol Flow and Message Types (B475)

RFC 4256 defines the `"keyboard-interactive"` user authentication method on top of RFC 4252 (`ssh-userauth`) so SSH servers can drive arbitrary challenge-response or multi-factor backends (PAM, TOTP/HOTP, hardware tokens, RADIUS, SecurID) without requiring mechanism-specific client code:

1. **Initial Client Request (`SSH_MSG_USERAUTH_REQUEST`, type `50`)**:
   - Method name: `"keyboard-interactive"`
   - `language tag` (`string`, deprecated/usually empty)
   - `submethods` (`string`, comma-separated list of client-preferred submethods; server MAY ignore)
2. **Server Challenge (`SSH_MSG_USERAUTH_INFO_REQUEST`, type `60`)**:
   - `name` (`string`, UTF-8 title), `instruction` (`string`, UTF-8 guidance), `language tag` (`string`)
   - `num-prompts` (`uint32`) followed by `num-prompts` pairs of `(prompt: string, echo: boolean)`
3. **Client Response (`SSH_MSG_USERAUTH_INFO_RESPONSE`, type `61`)**:
   - `num-responses` (`uint32`) -- MUST equal `num-prompts` from the immediately preceding `INFO_REQUEST`
   - `response[1..num-responses]` (`string`, UTF-8 encoded answers)
4. **Multi-Round Loop & Termination**: The server MAY send zero, one, or multiple sequential `INFO_REQUEST` messages (including `num-prompts = 0` purely to display an instruction/banner) before concluding with `SSH_MSG_USERAUTH_SUCCESS` (`52`) or `SSH_MSG_USERAUTH_FAILURE` (`51`).

## 2. Echo Semantics, Control Characters, and Client UI Rules (B476)

- **`echo` Flag Enforcement**: When `echo == FALSE`, the client MUST mask or suppress terminal echo of the user's input (e.g., passwords, PINs, OTP secrets) and should avoid persisting the response in plaintext command history.
- **Zero-Prompt Info Requests**: When `num-prompts == 0`, the client displays `name` / `instruction` (if non-empty) and MUST still reply with `SSH_MSG_USERAUTH_INFO_RESPONSE` containing `num-responses = 0` so the server can advance the state machine.
- **Terminal Injection Defense**: Because `name`, `instruction`, and `prompt` strings come from an untrusted or remote server, RFC 4256 Section 5 warns clients to filter or sanitize ISO 6429 / ANSI terminal escape sequences and control characters before rendering them to a TTY.

## 3. Spec-Gen Invariants and Test Targets (B477)

- **Strict Prompt/Response Cardinality**: If a client sends `num-responses != num-prompts`, the server MUST treat the authentication attempt as failed (`SSH_MSG_USERAUTH_FAILURE`) or disconnect with protocol error rather than reading out-of-bounds or misaligning answers.
- **SSH Auth State-Machine Test Targets**:
  1. Verify a multi-round PAM/MFA exchange (Round 1: Password `echo=false`; Round 2: OTP `echo=true`) completes with `SSH_MSG_USERAUTH_SUCCESS` only after both rounds succeed.
  2. Verify `INFO_REQUEST` with `num-prompts = 0` receives `INFO_RESPONSE` with `num-responses = 0` without hanging.
  3. Verify `INFO_RESPONSE` with mismatched `num-responses` (e.g., 1 response for 2 prompts) is rejected cleanly.
  4. Verify terminal escape sequences (e.g., `ESC [ ...`) in server-supplied `instruction` or `prompt` strings are stripped or escaped by the client renderer.
- **Primary Source**: F. Cusack and M. Forssen, _Generic Message Exchange Authentication for the Secure Shell Protocol (SSH)_, RFC 4256 -- https://www.rfc-editor.org/rfc/rfc4256
