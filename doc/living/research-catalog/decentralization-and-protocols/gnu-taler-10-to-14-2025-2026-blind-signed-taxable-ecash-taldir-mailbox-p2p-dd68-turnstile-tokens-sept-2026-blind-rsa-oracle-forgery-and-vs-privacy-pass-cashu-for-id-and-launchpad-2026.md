# GNU Taler (`1.0` → `1.4`, 2025–2026): Blind-Signed Taxable Ecash, `TalDir`/Mailbox P2P, DD 68 Turnstile Tokens & Sept 2026 Blind-RSA Oracle Forgery Limits vs. Privacy Pass (`RFC 9578`) and Cashu/Fedimint

- **Catalog lane**: Decentralization & Protocols (Lane 2)
- **Batch**: `research-library-lane2-b202-v1`
- **Status**: `r2` deep-dive reference (verified against `taler.net` `1.0`–`1.4` announcements, `docs.taler.net` DD 68, and September 2026 Blind-RSA signing-oracle research as of December 2026)
- **Scope**: **GNU Taler (`1.0` → `1.4`, May 2025 – Feb 2026)** — payer-anonymous / payee-transparent Chaumian ecash, `TalDir` & Mailbox P2P wallet services, DD 68 Contracts v1 turnstile tokens, RadicallyOpenSecurity audit, and the **September 2026 Blind-RSA signing-oracle forgery impact** (`100×`–`500×` speedup over factoring) — contrasted against [GNUnet `0.25`–`0.26.2` & GNS](./gnunet-025-to-0262-and-gnu-name-system-rfc-9498-2025-2026-blinded-key-petnames-cake-kemtls-pils-mobility-privacy-and-vs-iroh-pkarr-arti-yggdrasil-for-id-and-fleet-2026.md), [Privacy Pass (`RFC 9576`–`9578`)](./privacy-pass-rfc9576-to-rfc9578-anonymous-tokens-for-edge-and-moq-2026.md), and [Post-Quantum Privacy Pass (`UOV` / `VOLEitH`)](./chunked-ohttp-draft08-cloudflare-managed-ohttp-gateway-ga-and-post-quantum-privacy-pass-uov-voleith-dec-2026-refresh-for-id-fleet-and-workers-2026.md) for **`id`**, **`Launchpad`**, and **`fleet`**.

---

## 1. Executive Summary & Architectural Verdict

**GNU Taler** (sibling project to GNUnet) is a free-software, non-blockchain electronic payment protocol built on **Chaumian blind signatures**: customers withdraw unlinkable bearer coins into non-custodial wallets for **payer anonymity**, while merchants deposit spent coins at regulated exchanges for **payee transparency and tax auditability** ([GNU Taler News](https://www.taler.net/en/news/index.html); [arXiv `2209.12076v4`, Feb 2026](https://arxiv.org/html/2209.12076v4)). Between May 2025 and February 2026, GNU Taler shipped **`1.0` → `1.4`**, adding **Taler Directory (`TalDir`) & Mailbox** services for peer-to-peer wallet payments, **DD 68 Contracts v1** turnstile/paywall tokens, and ERP/merchant integrations (Odoo `1.1.0`, Tryton `7.0.2`, `TalerBarr`) ([GNU Taler `1.0`–`1.4` News](https://www.taler.net/zh_Hans/news/index.html); [DD 68 Token Roadmap](https://docs.taler.net/design-documents/068-tokens-roadmap.html)).

Critically, **September 2026 cryptanalysis** demonstrated that raw/unpadded RSA signing oracles—explicitly including **GNU Taler's RSA-FDH** and **IETF RFC 9474 / RFC 9578 Privacy Pass Blind RSA (2048-bit)**—allow forgery roughly **`100×` to `500×` faster than factoring** (`2`–`9` GPU-years vs. `900`–`1,050` GPU-years for RSA-1024), putting raw Blind-RSA issuers at the front of the crypto-agility migration queue ([PostQuantum, Sep 23, 2026](https://postquantum.com/security-pqc/rsa-signing-oracle-forgery/)).

For **`id`**, **`Launchpad`**, and **`fleet`**:

1. **Use Privacy Pass (`RFC 9576`–`9578` → PQ `UOV`/`VOLEitH`) for anonymous edge rate-limiting on Cloudflare Workers**, not full fiat payment exchanges.
2. **Treat GNU Taler `1.4` + DD 68 Turnstile Tokens as the reference architecture for privacy-preserving micropayments** (e.g., metered relay bandwidth or paid `Launchpad` API quotas without credit-card tracking), rather than custodial accounts or surveillance-heavy card rails.
3. **Mandate short denomination key lifetimes & non-RSA / PQ crypto-agility**: Any blind-token issuer we deploy (whether Privacy Pass or Taler-style) must avoid long-lived raw `CKM_RSA_X_509` HSM keys and plan migration off raw Blind RSA.

---

## 2. GNU Taler `1.0` → `1.4` Architecture & 2025–2026 Milestones

| Milestone                         | Date               | Verified Capabilities & Ecosystem Progress                                                                                                                                                                                                                    |
| :-------------------------------- | :----------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **iOS Wallet Security Audit**     | Apr 24, 2025       | Independent crystal-box audit by **RadicallyOpenSecurity** (NGI-funded; excluded `wallet-core`); all significant findings addressed except optional FaceID/TouchID gating ([GNU Taler News](https://www.taler.net/zh_Hans/news/index.html))                   |
| **`TalDir` & Mailbox Services**   | Apr 28, 2025       | Released **Taler Directory (`TalDir`)** and **Mailbox** components to enable smooth P2P wallet-to-wallet payment UX                                                                                                                                           |
| **GNU Taler `1.0` → `1.3`**       | May – Dec 23, 2025 | `1.0` GA (May 10, 2025), Datenspuren 2025 live payments, `1.1`–`1.2` (Nov 2025), and `1.3` (Dec 23, 2025) adding read-only **Contracts v1** rendering for turnstile paywall tokens ([DD 68](https://docs.taler.net/design-documents/068-tokens-roadmap.html)) |
| **GNU Taler `1.4` & ERP Modules** | Feb – Nov 2026     | **`1.4`** released Feb 4, 2026; Odoo payment module `1.1.0` (Sep 2026), Tryton `account_payment_taler 7.0.2` (Nov 2026), and GNUnet `fcfs.gnunet.org` registrar integration ([GNU Taler News](https://www.taler.net/en/news/index.html))                      |

### Cryptographic Risk: Sept 2026 Raw Blind-RSA Oracle Forgery

- **Mechanism**: Unlike padded RSA (`PKCS#1 v1.5` / `PSS`), blind-signature issuers (**RFC 9474 / RFC 9578 Blind RSA** and **GNU Taler RSA-FDH**) must expose a raw unpadded private-key operation (`CKM_RSA_X_509` or equivalent) to sign blinded integers.
- **Impact**: Researchers showed an attacker with access to a raw RSA signing oracle can forge a 1024-bit signature in `2`–`9` GPU-years (`100×`–`500×` cheaper than factoring), directly lowering the effective security margin of 2048-bit blind-RSA token issuers ([PostQuantum, Sep 23, 2026](https://postquantum.com/security-pqc/rsa-signing-oracle-forgery/)).
- **Operational Defense**: Disable raw RSA modes on HSMs where unused, rotate denomination/issuer keys aggressively with tight expiration epochs, and prioritize non-RSA blind schemes (Clause-Schnorr or Post-Quantum `UOV`/`VOLEitH` tokens).

---

## 3. Comparison Matrix: GNU Taler `1.4` vs. Privacy Pass (`RFC 9578`) vs. Cashu / Fedimint

| Dimension                      | GNU Taler `1.4`                                                   | Privacy Pass (`RFC 9576`–`9578` + PQ)                                                                                                          | Cashu / Fedimint                                              |
| :----------------------------- | :---------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------ |
| **Primary Purpose**            | **Taxable fiat ecash** & turnstile micropayments                  | **Anonymous rate-limiting / anti-abuse** bearer tokens                                                                                         | **Bitcoin/Lightning** Chaumian ecash mints & federations      |
| **Privacy Model**              | Payer-anonymous, **payee-transparent** (auditable)                | Unlinkable client tokens (no monetary settlement)                                                                                              | Payer-anonymous bearer tokens (custodial mint/federation)     |
| **Custody / Trust Boundary**   | Regulated fiat **Exchange** (auditable reserves)                  | Edge **Issuer** (e.g., Cloudflare Workers)                                                                                                     | Single **Mint** (Cashu) or **BFT Federation** (Fedimint)      |
| **Blind-RSA Oracle Exposure**  | **Yes** if using RSA-FDH (mitigate via rotation / Clause-Schnorr) | **Yes** for RFC 9578 Blind RSA-2048 (migrate to PQ `UOV`/`VOLEitH`)                                                                            | Uses elliptic-curve BDHKE (not raw RSA)                       |
| **Fit for `id` / `Launchpad`** | Reference model for **metered micropayments / turnstile access**  | **Default** for edge anti-abuse on Cloudflare Workers ([sibling](./privacy-pass-rfc9576-to-rfc9578-anonymous-tokens-for-edge-and-moq-2026.md)) | Out of scope unless Bitcoin/Lightning settlement is requested |

---

## 4. Sources & References

1. [GNU Taler — News (`1.4` Released Feb 4, 2026)](https://www.taler.net/en/news/index.html) — Verified `1.4` release date and `TalerBarr` integration.
2. [GNU Taler — Release Archive (`1.0`–`1.4`, `TalDir`/Mailbox, iOS Audit)](https://www.taler.net/zh_Hans/news/index.html) — Verified `1.0` (May 10, 2025), `1.1`–`1.3` (Nov–Dec 2025), `1.4` (Feb 4, 2026), `TalDir` & Mailbox (Apr 28, 2025), and RadicallyOpenSecurity iOS wallet audit (Apr 24, 2025).
3. [GNU Taler Documentation — DD 68: Token Feature Roadmap](https://docs.taler.net/design-documents/068-tokens-roadmap.html) — Verified Contracts v1 merchant backend support (`1.3`) and turnstile paywall token workflow.
4. [PostQuantum — RSA Signing Oracle Used to Forge a 1024-Bit Signature (Sep 23, 2026)](https://postquantum.com/security-pqc/rsa-signing-oracle-forgery/) — Verified `100×`–`500×` GPU-year forgery speedup (`2`–`9` vs. `900`–`1,050` GPU-years) impacting raw Blind-RSA issuers including GNU Taler RSA-FDH and RFC 9474 / RFC 9578 Privacy Pass.
5. [arXiv `2209.12076v4` — Digital Currency Hardware Wallets and the Essence of Money (Feb 28, 2026)](https://arxiv.org/html/2209.12076v4) — Verified GNU Taler and Privacy Pass bearer-instrument / non-custodial wallet taxonomy.

### Related Sibling Catalog References

- [GNUnet `0.25.0`–`0.26.2` & The GNU Name System (`GNS`, RFC 9498)](./gnunet-025-to-0262-and-gnu-name-system-rfc-9498-2025-2026-blinded-key-petnames-cake-kemtls-pils-mobility-privacy-and-vs-iroh-pkarr-arti-yggdrasil-for-id-and-fleet-2026.md)
- [Privacy Pass (`RFC 9576`–`9578`): Anonymous Tokens for Edge & MoQ](./privacy-pass-rfc9576-to-rfc9578-anonymous-tokens-for-edge-and-moq-2026.md)
- [Chunked OHTTP, Cloudflare Managed OHTTP Gateway GA & Post-Quantum Privacy Pass (`UOV` / `VOLEitH`)](./chunked-ohttp-draft08-cloudflare-managed-ohttp-gateway-ga-and-post-quantum-privacy-pass-uov-voleith-dec-2026-refresh-for-id-fleet-and-workers-2026.md)

## Living Roc Host ABI Cross-Reference

Privacy-preserving payment, mailbox, and turnstile token integrations evaluated for `id` and `launchpad` workloads under `pkgs/id/` run over host platforms implementing the living Roc host ABI contracts audited at `57e1673e17b8`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
