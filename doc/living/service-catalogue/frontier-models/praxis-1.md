# Praxis-1

- **Org:** Runway (Runway AI, Inc.)
- **Group:** frontier-models
- **What it is:** Runway's first world action model for robotics: a 27B-parameter mixture-of-experts diffusion transformer, built on Runway's large-scale video pretraining, that predicts video and robot actions together. Introduced September 2026 to select partners; opened to everyone on November 11, 2026.
- **Offerings:** Open weights on Hugging Face (base mid-trained checkpoint plus DROID single-arm and YAM bimanual fine-tunes, with native LeRobot support), inference and fine-tuning code on GitHub (full fine-tuning and LoRA), inclusion in vLLM-Omni, and hosted inference via Reactor. Runs on H100/B200, RTX 5090 / RTX PRO 6000, and Jetson Thor on-robot.
- **Free / trial / eval:** Fully free — weights and all released code are Apache 2.0, explicitly including commercial use. (Underlying Wan2.2 and Qwen3.5 components carry their own licenses — check those separately.) Hosted Reactor inference pricing is separate and was not verified here.
- **Value today:** High — the most permissively licensed frontier-scale world action model available today: 46.2% on RoboLab-120 (555/1,200 episodes), ahead of FLUX 3 Action's 42.9% in Runway's reporting, with a complete release (weights, training code, policy server, MuJoCo sim). A robotics team can download, fine-tune and ship it commercially today.
- **Watch / caveats:** It is big — the base checkpoint is ~54.4 GB in bf16 — and Runway itself notes it occasionally confuses similar-looking objects and cannot yet reliably plan complex multi-step sequences alone. Benchmark framing is Runway's; four RoboLab entries (including frontier-model agents, not trained policies) scored higher.
- **Sources:** https://runway.com/news/company-news/praxis-1-is-now-available ; https://www.eweek.com/news/runway-praxis-1-robot-ai-commercial-use/ ; https://www.therobotreport.com/runways-praxis-1-world-action-model-for-robotics-is-now-available/
