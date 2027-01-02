# Cinematronics Color (`CineColor`) 1981 Vector Arcade Hardware & Dec 2026 MiSTer FPGA Core

- **Series:** `research-library-lane1-b239-v1` (Lane 1 — Games & Engines)
- **Tracking:** `Refs #20785` (ROC Arcade Catalog `#28437`)
- **Date:** 2027-01-01
- **Scope:** Cinematronics Color (`CineColor`) 1981 vector arcade hardware architecture (12-bit CCPU, E8 PROM vector timer, WG6100 RGB vector monitor path, discrete LM566 sound boards), the December 14, 2026 MiSTer FPGA core release, and design lessons for ROC Arcade.

## Executive Summary

On December 14, 2026, a **Cinematronics Color (`CineColor`)** MiSTer FPGA core was released ([announcement on r/MiSTerFPGA](https://www.reddit.com/r/MiSTerFPGA/comments/1yl9sx4/new_core_boxing_bugs_and_war_of_the_worlds_color/), covered Dec 15, 2026 by [Ultimate MiSTer](https://ultimatemister.com/mister-fpga-vector-arcade-experimental-december-2026/)), faithfully recreating two 1981 color vector titles: **`Boxing Bugs`** and the unreleased color prototype of **`War of the Worlds`**.

For ROC Arcade, `CineColor` is a crisp case study in **vector-display rendering fidelity**, **discrete analog audio modeling**, and **specialized cabinet control mapping** (spinner/paddle/Start-Panic layouts mapped cleanly onto modern digital/analog controllers without losing arcade feel).

## Hardware Architecture & Core Coverage

| Subsystem                 | Original 1981 Hardware / Board Revision                                                                                                            | Dec 2026 MiSTer FPGA Core Support                                                   |
| ------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| CPU                       | 12-bit Cinematronics CCPU (`72-10626-02` and `72-11142-02`)                                                                                        | Recreated in FPGA logic; runs on DE10-Nano with at least **32 MB SDRAM**.           |
| Vector timing             | E8 PROM vector draw timer                                                                                                                          | Recreated to preserve authentic beam timing and velocity profiles.                  |
| Video / Color interface   | 12-bit RGB interface (`81-11517-01`) driving a Wells-Gardner **WG6100** color vector CRT                                                           | **WG6100-to-Rec.709** color conversion plus HD vector effects pipeline.             |
| _Boxing Bugs_ sound       | Discrete board (`81-11516-01`): 6x LM566 oscillators, programmable music divider, paired bells, noise generators, egg-cracking & high-score sweeps | Discrete sound model calibrated against recordings of original arcade PCB hardware. |
| _War of the Worlds_ sound | Discrete board (`72-10861-02`): LM566 oscillators, pulsating drone, sweeping laser, star warble, shield, gunfire, explosion effects                | Discrete sound model calibrated against recordings of original arcade PCB hardware. |

## Vector Display Pipeline & Output Modes

Vector arcade monitors physically steer an electron beam across phosphors rather than scanning a fixed raster grid, so naive line drawing on flat-panel HDMI displays loses beam dynamics:

- **Velocity-dependent beam brightness:** slower segments dwell longer on the phosphor and appear brighter than fast sweeps.
- **Adjustable dot size & brightness accumulation:** captures overlapping endpoint/vertex hotspots.
- **Independent bloom, halo, phosphor trails, and automatic white spill:** reproduces CRT phosphor saturation without washing out saturated primary vectors.
- **Color space & mask:** WG6100-to-Rec.709 mapping plus simulated CRT slot mask.
- **Output matrix:** `1080p60`, `720p60`, and `720p120` over HDMI; native `240p`, `480i`, and `480p` via analog output or Direct Video.
- **Cabinet ergonomics:** 8 orientations, 2 zoom levels, CRT position controls, and 5 built-in presets (including _A Bug's Eye_ and _A Martian's Eye_) plus 2 custom user preset slots cycled via keyboard shortcuts.

## Control Mapping & Operator Features

- **_Boxing Bugs_:** supports spinner, mouse, paddle, D-Pad, and **3 analog-stick modes** (_L/R Speed_, _Directional_, _Circular_) with configurable sensitivity and turning direction; preserves both original _Start_ and _Panic_ buttons and bookkeeping/service switches.
- **_War of the Worlds_:** left/right movement, fire, shield, and separate 1P/2P alternating _Start_ buttons; retains original DIP switch options including adjustable shield time and test pattern.

## Design Trade-Offs & ROC Arcade Lessons

1. **Vector presentation is a shader/renderer contract, not a raster fallback.** ROC Arcade titles inspired by vector classics should separate logical line segments (endpoints, color, dwell/intensity hint) from the presentation pass so desktop/HDMI targets can render velocity-weighted glow while constrained targets degrade cleanly.
2. **Analog-control abstraction belongs in the host shell.** Offering explicit _L/R Speed_, _Directional_, and _Circular_ stick remapping modes alongside spinner/mouse/paddle input is directly reusable for any ROC Arcade rotary or turret-aiming game.
3. **PCB-calibrated sound references beat ad-hoc approximations.** Discrete LM566-style analog circuits carry distinctive harmonic and envelope quirks; shipping lightweight preset/calibration profiles alongside recorded reference fixtures keeps regression checks honest.
4. **Hardware maintenance reality:** Original color vector monitors (WG6100) are increasingly rare and high-maintenance, making accurate HDMI/Direct-Video preservation cores critical for both historical documentation and playable reference builds.

## Related Research Notes

- [Atari vector arcade hardware: DVG/AVG, Asteroids, Tempest, Battlezone, Star Wars, AM2901 mathbox, and MiSTer FPGA](./atari-vector-arcade-hardware-dvg-avg-asteroids-tempest-battlezone-star-wars-am2901-mathbox-pokey-usb-dvg-mister-fpga-and-roc-arcade-lessons-2026.md)
- [GCE Vectrex (1982) vector console architecture: 6809, 6522 VIA, DAC integrator, and MiSTer FPGA / PiTrex](./gce-vectrex-1982-vector-console-architecture-6809-6522-via-dac-integrator-exec-bios-oct-2026-mister-fpga-pitrex-rp2350-and-roc-arcade-lessons-2026.md)
- [MiSTer FPGA vs software emulation: arcade latency and cycle accuracy](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)
- [RetroArch 1.22.2: vCRT slang shaders and HDR CRT emulation](./retroarch-1222-vcrt-slang-shaders-and-hdr-crt-emulation-2026.md)
- [Taito B System arcade hardware architecture: TC0180VCU, YM2610B, and MiSTer FPGA](./taito-b-system-arcade-hardware-architecture-tc0180vcu-ym2610b-6fm-accumulator-1frame-sprite-framebuffer-latency-mister-fpga-and-roc-arcade-lessons-2026.md)

## Follow-Up Queue (Lane 1)

- **Taito Z System (_Battle Shark_) MiSTer FPGA core** (Dec 25, 2026, [Generation Amiga](https://www.generationamiga.com/2026/12/25/taitos-classic-submarine-shooter-battle-shark-arrives-on-mister-fpga/)): 2D sprite-scaling pseudo-3D submarine shooter, Yamaha FM/sampled audio, physical periscope-to-gamepad/analog/keyboard mapping, 4 regional editions (international, US, JP, JP joystick), and 4 save-state slots.
