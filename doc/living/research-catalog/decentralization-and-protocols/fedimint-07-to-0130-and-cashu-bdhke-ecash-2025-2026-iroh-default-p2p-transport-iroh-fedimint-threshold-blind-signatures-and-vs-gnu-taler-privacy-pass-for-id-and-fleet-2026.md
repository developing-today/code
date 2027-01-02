# Fedimint (`0.7` → `0.13.0`, 2025–2026) & Cashu BDHKE Ecash: Iroh Default P2P Transport (`iroh-fedimint`), Threshold Blind Signatures & Trade-Offs vs. GNU Taler and Privacy Pass for `id` and `fleet`

- **Catalog lane**: Decentralization & Protocols (Lane 2)
- **Batch**: `research-library-lane2-b204-v1`
- **Status**: `r2` deep-dive reference (verified against `fedimint/fedimint` releases & `#9407`, `Lib.rs` `fedimint` `0.12.0`–`0.13.0`, `orangecheck/oc-guardian-kit`, `SLP651`, and Cashu BDHKE specs as of December 2026)
- **Scope**: **Fedimint (`0.7` → `0.12.0` → `0.13.0`, Rust 2024, MIT)** — federated Chaumian ecash with dealer-free DKG, pairing-based threshold blind signatures, Lightning v2 threshold point encryption, and **Iroh as default P2P federation transport (`0.12+`, `iroh-fedimint` `#9407`)** — contrasted against **Cashu (BDHKE NUTs)**, [GNU Taler `1.0`–`1.4`](./gnu-taler-10-to-14-2025-2026-blind-signed-taxable-ecash-taldir-mailbox-p2p-dd68-turnstile-tokens-sept-2026-blind-rsa-oracle-forgery-and-vs-privacy-pass-cashu-for-id-and-launchpad-2026.md), and [Chunked OHTTP & Post-Quantum Privacy Pass](./chunked-ohttp-draft08-cloudflare-managed-ohttp-gateway-ga-and-post-quantum-privacy-pass-uov-voleith-dec-2026-refresh-for-id-fleet-and-workers-2026.md) for **`id`**, **`fleet`**, and **`Launchpad`**.

---

## 1. Executive Summary & Architectural Verdict

Between **April 2025 (`0.7`)** and **October 30, 2026 (`0.13.0`, Rust 2024)**, **Fedimint** matured from an experimental federated Bitcoin ecash prototype into one of the largest real-world Rust production deployments of **Iroh** for P2P networking ([Fedimint Releases](https://github.com/fedimint/fedimint/releases); [`Lib.rs fedimint` `0.13.0`](https://lib.rs/crates/fedimint-cursed-redb)). Starting with **`fedimintd 0.12.0`** (Aug 27, 2026), **Iroh + v2 modules became the default federation transport**, replacing brittle manual TLS/WebSocket port-forwarding for home/community guardians ([`oc-guardian-kit`](https://github.com/orangecheck/oc-guardian-kit); [`SLP651`](https://www.stephanlivera.com/651)).

Crucially for **`id`** and **`fleet`**, Fedimint's engineering team hit—and solved—two exact architectural problems our stack faces:

1. **Why Iroh over Tailscale**: Fedimint explicitly chose **Iroh** over Tailscale because Iroh embeds directly as a customizable Rust library inside the application binary rather than requiring an external OS-level daemon ([`SLP651`](https://www.stephanlivera.com/651)).
2. **Isolating Upstream Iroh Churn (`iroh-fedimint` `#9407`)**: Because Iroh's pre-1.0 releases evolve rapidly, Fedimint decoupled its legacy Iroh dependency into a dedicated compatibility crate (`iroh-fedimint`) rather than letting Iroh upgrades ripple through every consensus/client crate ([Fedimint Releases `#9407`](https://github.com/fedimint/fedimint/releases)).

For **`id`**, **`fleet`**, and **`Launchpad`**:

- **Adopt Fedimint's `iroh` isolation-crate pattern** for `id`'s transport layer so Iroh upgrades stay behind a single internal crate boundary.
- **Choose protocol by trust model**: Use **Privacy Pass** for anonymous rate-limiting/anti-abuse tokens on Cloudflare Workers, **Cashu (BDHKE NUTs)** for lightweight single-mint or offline-mesh micropayment tokens, **Fedimint (`>= 0.12`)** when multi-guardian threshold custody is required, and **GNU Taler** only for regulated/taxable merchant-auditable fiat flows.

---

## 2. Cryptographic & Transport Architecture: Fedimint vs. Cashu

- **Fedimint (`0.12`–`0.13`, MIT, Rust 2024)**:
  - **Consensus & Custody**: A federation of $N$ guardians runs dealer-free **Distributed Key Generation (DKG)** so no single guardian holds the minting or custody key.
  - **Ecash & Lightning v2**: Uses **pairing-based threshold blind signatures** for Chaumian ecash notes and **threshold point encryption** for Lightning v2 preimages ([`Lib.rs fedimint`](https://lib.rs/crates/fedimint-cursed-redb)).
  - **Storage & Networking**: Modular Rust architecture (`redb`/RocksDB backends) running over **Iroh** by default in `0.12+`, enabling NAT-traversed guardian-to-guardian and client-to-guardian RPC without public IPv4/TLS cert ceremonies.
- **Cashu (BDHKE NUTs)**:
  - Uses **Blind Diffie-Hellman Key Exchange (BDHKE)** over secp256k1 via a lightweight HTTP/JSON NUT specification (`cashuA…` / `cashuB…` bearer tokens).
  - Simple enough to run in resource-constrained or offline/mesh wallets (e.g., [Salto Network](https://saltonetwork.com/)), at the cost of trusting a single mint operator per keyset.

---

## 3. Comparison Matrix: Chaumian Ecash & Blind-Token Protocols (2026)

| Protocol                      | Blind Crypto Primitive                             | Trust / Custody Model                | Transport Layer                | Primary Use Case & Fit for `id` / `Launchpad`                                                                                                                                                                                                   |
| :---------------------------- | :------------------------------------------------- | :----------------------------------- | :----------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Fedimint (`0.12`–`0.13`)**  | Pairing-based **threshold blind signatures** + DKG | **Federated** ($t$-of-$N$ guardians) | **Iroh P2P (default `0.12+`)** | Community-custodied ecash; **blueprint for Iroh library embedding** (`iroh-fedimint`)                                                                                                                                                           |
| **Cashu (NUTs)**              | **BDHKE** (secp256k1)                              | **Single mint** per keyset           | HTTP NUT API / offline tokens  | Lightweight micropayments, offline/mesh relays, low-overhead wallets                                                                                                                                                                            |
| **GNU Taler (`1.0`–`1.4`)**   | Blind RSA / CS (payer-private, merchant-taxable)   | Licensed fiat exchange               | HTTP + `taldir` mailbox        | Regulated/taxable fiat payments ([sibling](./gnu-taler-10-to-14-2025-2026-blind-signed-taxable-ecash-taldir-mailbox-p2p-dd68-turnstile-tokens-sept-2026-blind-rsa-oracle-forgery-and-vs-privacy-pass-cashu-for-id-and-launchpad-2026.md))       |
| **Privacy Pass (`RFC 9576`)** | Blind RSA / VOPRF / PQ UOV-VOLEitH                 | Non-monetary issuer/origin           | HTTP / OHTTP                   | **Default** for anonymous rate-limiting & anti-abuse on Cloudflare Workers ([sibling](./chunked-ohttp-draft08-cloudflare-managed-ohttp-gateway-ga-and-post-quantum-privacy-pass-uov-voleith-dec-2026-refresh-for-id-fleet-and-workers-2026.md)) |

---

## 4. Sources & References

1. [GitHub — `fedimint/fedimint` Releases (`iroh-fedimint` `#9407` & `0.12` support)](https://github.com/fedimint/fedimint/releases) — Verified `iroh-fedimint` crate extraction (`#9407`) and `0.12` operator support policy.
2. [Lib.rs — `fedimint` (`0.12.0` Aug 27, 2026 / `0.13.0` Oct 30, 2026)](https://lib.rs/crates/fedimint-cursed-redb) — Verified Rust 2024 edition, MIT license, pairing-based threshold blind signatures, dealer-free DKG, and Lightning v2 threshold point encryption.
3. [GitHub — `orangecheck/oc-guardian-kit`](https://github.com/orangecheck/oc-guardian-kit) — Verified `fedimintd 0.12+` defaulting to Iroh transport and v2 modules.
4. [Stephan Livera Podcast `SLP651` — Fedimint `0.7`: eCash, Iroh, LNURL (Apr 24, 2025)](https://www.stephanlivera.com/651) — Verified rationale for embedding Iroh as a customizable library over Tailscale's external daemon.
5. [Salto Network — Cashu NUT BDHKE Offline Messaging/Ecash](https://saltonetwork.com/) — Verified BDHKE Cashu NUT usage in offline/mesh contexts.

### Related Sibling Catalog References

- [GNU Taler `1.0`–`1.4` (2025–2026): Blind-Signed Taxable Ecash, `taldir` & Blind RSA Oracle Forgery vs. Privacy Pass & Cashu](./gnu-taler-10-to-14-2025-2026-blind-signed-taxable-ecash-taldir-mailbox-p2p-dd68-turnstile-tokens-sept-2026-blind-rsa-oracle-forgery-and-vs-privacy-pass-cashu-for-id-and-launchpad-2026.md)
- [Chunked OHTTP, Cloudflare Managed OHTTP Gateway GA & Post-Quantum Privacy Pass (Dec 2026 Refresh)](./chunked-ohttp-draft08-cloudflare-managed-ohttp-gateway-ga-and-post-quantum-privacy-pass-uov-voleith-dec-2026-refresh-for-id-fleet-and-workers-2026.md)
- [GNUnet `0.25`–`0.26.2` & GNU Name System (`RFC 9498`): Blinded-Key Petnames & KEMTLS vs. Iroh](./gnunet-025-to-0262-and-gnu-name-system-rfc-9498-2025-2026-blinded-key-petnames-cake-kemtls-pils-mobility-privacy-and-vs-iroh-pkarr-arti-yggdrasil-for-id-and-fleet-2026.md)
