# Xiaomi Robotics 1

- **Org:** Xiaomi (Xiaomi Robotics)
- **Group:** frontier-models
- **What it is:** Xiaomi-Robotics-1 (XR-1) is a 5B-parameter vision-language-action foundation model for mobile manipulation, built on a Qwen3-VL backbone with a diffusion-transformer action head joined by a mixture-of-transformers connector. Technical report released July 16, 2026; full open-source drop followed in early August 2026.
- **Offerings:** Open-source release on GitHub (`XiaomiRobotics/Xiaomi-Robotics-1`) and Hugging Face under Apache 2.0: base checkpoint plus benchmark-tuned variants (RoboCasa, RoboCasa365, VLABench), post-training, inference and benchmark evaluation code. Pretrained on 100,000+ hours of embodiment-free UMI trajectories (1,700+ scenarios), post-trained on 10,000+ hours of cross-embodiment robot data. A predecessor, Xiaomi-Robotics-0 (4.7B), was released in February 2026.
- **Free / trial / eval:** Fully free — weights, training/deployment pipeline and benchmark code are public under Apache 2.0, including commercial use. The README's pinned stack is tuned for consumer GPUs.
- **Value today:** High — one of the strongest open robotics releases of 2026: permissive license, complete pipeline (not just weights), and a data scale (100K hours) nobody else open has matched. Directly usable by any robotics team today; Xiaomi itself is running it in factory and apartment trials.
- **Watch / caveats:** Xiaomi's own disclosure of benchmark comparisons against rivals is thin — outside teams are still validating it (e.g. UIC's RoboCasa365 evaluations). Real-world success claims (75% average on four new tasks with <10 hours of demos per task) are Xiaomi-reported.
- **Sources:** https://forgecorelabs.com/robotics/analysis/xiaomi-robotics-1-open-source-vla-foundation-model/ ; https://www.saify.me/blog/xiaomi-robotics-1-open-source-vla ; http://aiwiki.ai/wiki/xiaomi
