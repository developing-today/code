# Retro Remake SuperStation One ($249) & MiSTer Pi ($150): Cyclone V FPGA Hardware Cost Curve & Dual Digital/Analog Arcade Preservation (2026)

- **Slug**: `superstation-one-and-mister-pi-2026-cyclone-v-fpga-hardware-cost-curve-and-dual-output-arcade-2026`
- **Category**: FPGA Retro Hardware, MiSTer Ecosystem & Arcade Display Preservation
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [SuperStation One & MiSTer Pi Cabinet Target for ROC Arcade Starter](./superstation-one-and-mister-pi-cabinet-target-for-roc-arcade-starter.md)
  - [JOTEGO jtcores, JTFRAME, SuperStation One & Analogue Pocket openFPGA Arcade (2026)](./jotego-jtcores-jtframe-superstation-one-and-analogue-pocket-openfpga-arcade-2026.md)
  - [MiSTer FPGA vs. Software Emulation: Arcade Latency & Cycle Accuracy (2026)](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

By **2026**, **Retro Remake** broke the historical price barrier of **MiSTer FPGA** hardware—moving cycle-accurate Cyclone V arcade preservation from DIY DE10-Nano stacks into two standardized price tiers ([SuperStation One Overview](https://retroremake.co/pages/superstation%E1%B5%92%E2%81%BF%E1%B5%89), [SuperStation One Batch 5](https://retroremake.co/products/superstation%E1%B5%92%E2%81%BF%E1%B5%89), [Retro Remake Store](https://retroremake.co/pages/store)). The **SuperStation One** (**\$249 USD**, Batch 5 shipping from pre-produced inventory, limit 1/order) packages a **Cyclone V FPGA**, **128 MB SDRAM**, **24-bit video DAC**, simultaneous digital/analog outputs (HDMI 1536p/1440p + VGA/DIN10/Composite/Component), dual combo PS1 SNAC ports, Wi-Fi/BT, Ethernet, and a 64 GB Micro SD into a plug-and-play open-source MiSTer console. Meanwhile, the modular **MiSTer Pi** starts at **\$150 USD** (preorder; \$125 earlier batch sold out) with low-cost add-ons (\$20 SDRAM, \$40 A/V Pro v9.2, \$20 USB Hub, \$10 NFC pack).

## 2. Hardware & Cost-Curve Comparison (2026)

| Dimension                     | SuperStation One (Batch 5)                                                                                                                                                                                           | MiSTer Pi (Modular Stack)                                                                                                                                                       |
| ----------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Base Price**                | **\$249.00 USD** (console + 64 GB Micro SD + cables; SuperDock bundle optional) ([Batch 5 Product Page](https://retroremake.co/products/superstation%E1%B5%92%E2%81%BF%E1%B5%89))                                    | **\$150.00 USD** base board (preorder; add \$20 128 MB SDRAM + \$40 A/V Pro v9.2 + \$20 USB Hub = ~\$230 full stack) ([Retro Remake Store](https://retroremake.co/pages/store)) |
| **Core Silicon & Memory**     | **Cyclone V FPGA** + **128 MB SDRAM** + **24-bit video DAC** ([SuperStation One](https://retroremake.co/pages/superstation%E1%B5%92%E2%81%BF%E1%B5%89))                                                              | Cyclone V MiSTer-compatible board + modular 128 MB SDRAM & RTC (\$5)                                                                                                            |
| **Video & Audio I/O**         | **Simultaneous digital & analog**: HDMI (1536p/1440p), VGA, DIN10, Composite/RCA, Component; 3.5mm + TOSLINK                                                                                                         | HDMI base; analog RGB/VGA/audio via A/V Pro v9.2 board (\$40)                                                                                                                   |
| **Peripherals & Expansion**   | Dual combo PS1 SNAC ports, 3x USB-A, Ethernet, Wi-Fi/BT, IO slot for **SuperDock** (optical disc drive + extra IO)                                                                                                   | USB Hub (\$20), SNAC adapters (\$5–\$10), NFC Reader Pack (\$10), Wi-Fi 5/BT 4.2 USB (\$5)                                                                                      |
| **Openness & Legal Boundary** | Open source from day 1; runs MiSTer FPGA cores without jailbreaks; ships with **zero built-in games or copyrighted ROMs** ([SuperStation One](https://retroremake.co/pages/superstation%E1%B5%92%E2%81%BF%E1%B5%89)) | Full MiSTer FPGA ecosystem compatibility                                                                                                                                        |

## 3. Trade-Offs & Failure Modes

- **Batch Supply Constraints**: Both SuperStation One (Batch 5, limit 1/order, variants frequently sold out) and MiSTer Pi (periodic sold-out waves and preorder queues) remain constrained by small-batch hardware manufacturing—making them great reference living-room/cabinet boxes, not universally available consumer targets.
- **Cyclone V Ceiling**: Standardizing on DE10-Nano-compatible Cyclone V preserves 100% compatibility with existing MiSTer & JOTEGO cores (1,250+ arcade titles + PS1/Saturn/N64), but caps logic-element headroom for late-90s/2000s 3D arcade boards (Dreamcast/NAOMI/Model 3 remain software-emulation territory).

## 4. Concrete Relevance to `developing-today/code` (ROC Arcade Catalog `#28437`)

- **Physical Cabinet Reference & NFC Cart Launches**: MiSTer Pi's **\$10 NFC Reader Pack** and SuperStation One's simultaneous HDMI 1440p + CRT analog output highlight two delightful physical-arcade ergonomics worth mirroring in ROC Arcade's living-room/cabinet shell (NFC tap-to-launch cartridges + integer-scaled 1440p/CRT shader presets).

## 5. Verification & Epistemic Notes

- **Verified Facts**: SuperStation One Batch 5 pricing (\$249 USD, limit 1/order, 64 GB Micro SD, SuperDock bundle), Cyclone V FPGA + 128 MB SDRAM + 24-bit video DAC, simultaneous digital/analog outputs (HDMI 1536p/1440p, VGA, DIN10, Composite/RCA, Component, 3.5mm, TOSLINK), dual combo PS1 SNAC ports, zero bundled copyrighted ROMs, and MiSTer Pi modular pricing (\$150 preorder / \$125 sold-out base, \$20 SDRAM, \$40 A/V Pro v9.2, \$20 USB Hub, \$10 NFC Reader Pack, \$5 RTC, \$5–\$10 SNAC bundles) are verified directly from `retroremake.co`.
