# Rho

- **Org:** Microsoft Research
- **Group:** frontier-models
- **What it is:** A family of open-weights 5B vision-language-action models for bimanual (two-arm) manipulation, built around one idea: separate learning the robot (embodiment midtraining) from learning the task, so new tasks need far fewer demonstrations. Technical report arXiv:2609.38164, September 29, 2026.
- **Offerings:** Rho-base (Phi-Phy 4.68B VLM backbone + 542M flow-matching action expert) plus embodiment-midtrained checkpoints for three dual-arm platforms — I2RT YAM Box, Universal Robots AI Trainer, Franka FR3 Duo — and LIBERO/RoboEval variants. Code on GitHub (microsoft/rhobotics), models and data in the Hugging Face `microsoft/rho` collection. License: MIT.
- **Free / trial / eval:** Fully free — open weights, code and data on GitHub/Hugging Face under MIT. No hosted API.
- **Value today:** Mixed — genuinely usable today if you run one of the three supported dual-arm platforms, and the data-efficiency results (plus an online-adaptation module that learns from corrective feedback) are exactly what deployment teams need. Value drops sharply for other embodiments, where you are back to midtraining Rho-base yourself; it is a research release, not a product.
- **Watch / caveats:** Only three embodiments have midtrained checkpoints; natural-language phrasing sensitivity was not systematically tested. Rho also underpins Microsoft's earlier Rho-alpha research model — don't confuse the two.
- **Sources:** https://arxiv.org/abs/2609.38164 ; https://microsoft.github.io/rhobotics/ ; https://forum.objects.foundation/topic/27/embodied-foundation-models?page=2
