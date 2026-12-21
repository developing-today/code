# Isaac 0.5

- **Org:** NVIDIA (as far as can be determined)
- **Group:** frontier-models
- **What it is:** No NVIDIA product or model named "Isaac 0.5" could be found. The name almost certainly refers to **NVIDIA Isaac GR00T N1.5** — the ".5" release of NVIDIA's Isaac GR00T humanoid robot foundation model — possibly garbled from "GR00T N1.5". A secondary candidate is confusion with Physical Intelligence's π0.5 (see pi-zero-point-five.md), which is not an NVIDIA/Isaac model at all.
- **Offerings:** For the GR00T N1.5 reading: GR00T-N1.5-3B, a ~3B vision-language-action model (frozen Eagle 2.5 VLM + flow-matching/DiT action transformer), announced at Computex on May 19, 2025, with open weights on Hugging Face (`nvidia/GR00T-N1.5-3B`), fine-tuning code in the NVIDIA/Isaac-GR00T GitHub repo, and LeRobot integration. The GR00T line has since moved on (N1.6, N1.7).
- **Free / trial / eval:** GR00T N1.5 weights are free to download for **non-commercial** use only (NVIDIA OneWay Noncommercial License; the code is Apache-2.0). Newer checkpoints from N1.7 onward use the commercially usable NVIDIA Open Model License instead.
- **Value today:** Mixed — as literally named, "Isaac 0.5" does not exist, so there is nothing to use under that name. GR00T N1.5 itself is a solid, widely fine-tuned research checkpoint, but it has been superseded by N1.7 and its non-commercial weights license blocks product use; anyone starting today should start at N1.7.
- **Watch / caveats:** The identification is an inference, not a certainty — a source using the exact name "Isaac 0.5" would settle it. Do not ship N1.5 weights commercially.
- **Sources:** https://huggingface.co/nvidia/GR00T-N1.5-3B ; https://aiwiki.ai/wiki/groot_n1_5 ; https://investor.nvidia.com/news/press-release-details/2025/NVIDIA-Powers-Humanoid-Robot-Industry-With-Cloud-to-Robot-Computing-Platforms-for-Physical-AI/default.aspx
