# MolmoAct2

- **Org:** Ai2 (Allen Institute for AI)
- **Group:** frontier-models
- **What it is:** An open vision-language-action (VLA) "Action Reasoning Model" for robots: it reasons about a scene in 3D, then emits robot actions via a flow-matching action expert built on the Molmo 2-ER embodied-reasoning VLM. Released May 5, 2026 as the successor to MolmoAct (Aug 2025).
- **Offerings:** Fully open release: model weights (Apache-2.0), fine-tuning/training code (added May 28, 2026), the open MolmoAct 2 action tokenizer, checkpoints for bimanual YAM, SO-100/101 and DROID Franka setups, and Hugging Face LeRobot integration. Also released the MolmoAct 2-Bimanual YAM dataset — 720+ hours / 34,500 demonstrations, the largest open bimanual manipulation dataset published.
- **Free / trial / eval:** Fully free — weights, code, training data and eval rollouts are public downloads (400K+ downloads in the first weeks). No hosted API; you run it on your own hardware.
- **Value today:** High — the most completely open robotics foundation release in this batch: weights, data, code and evals all public under Apache-2.0, with a reported 87.1% average success on real Franka tasks with no per-task fine-tuning and ~180 ms base action latency (37x faster than gen 1). Anyone with a supported arm can use it today.
- **Watch / caveats:** Plans batches of actions rather than continuously replanning, so responsiveness to surprises is limited; fine-grained manipulation and camera occlusion remain weak spots. Benchmarks are Ai2-reported.
- **Sources:** https://allenai.org/blog/molmoact2 ; https://siliconangle.com/2026/05/05/ai2-releases-molmoact-2-enhancing-robot-intelligence-real-world/ ; https://www.roboticscenter.ai/institutions/models/ai2
