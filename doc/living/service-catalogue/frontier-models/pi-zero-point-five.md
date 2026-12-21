# π0.5 (pi-zero-point-five)

- **Org:** Physical Intelligence
- **Group:** frontier-models
- **What it is:** A vision-language-action model focused on open-world generalization — doing tasks in homes and environments it never trained in. It co-trains on heterogeneous data (robot data, web data, verbal instructions) with a "knowledge insulation" recipe, on top of a PaliGemma-3B backbone.
- **Offerings:** Open release via the `openpi` repo (GitHub, plus LeRobot integration): base checkpoint `pi05_base` for fine-tuning, `pi05_libero` (state-of-the-art on the LIBERO benchmark) and `pi05_droid` checkpoints, in both JAX and PyTorch (PyTorch support added Sept 2025). Checkpoints are pretrained on 10k+ hours of robot data. No hosted API.
- **Free / trial / eval:** Fully free — checkpoints downloadable from the openpi asset store, Apache 2.0. (The PaliGemma tokenizer is gated on Hugging Face; you must accept Google's license there.)
- **Value today:** High — the reference open VLA for generalization research; in independent comparisons it is the baseline everyone measures against (e.g. 28.0% on RoboLab-120 per Runway's report, where newer world-action models now beat it, but its LIBERO/DROID fine-tunes remain widely used). Practical value is for teams fine-tuning on their own robot, not zero-shot deployment.
- **Watch / caveats:** Physical Intelligence itself warns the models were developed for its own robots and may not transfer cleanly to other platforms; only the flow-matching head is supported for π0.5 in openpi. No commercial support or hosted inference.
- **Sources:** https://huggingface.co/docs/lerobot/main/pi05.md ; https://huggingface.co/czxlovesu/openpi ; https://www.physicalintelligence.company/blog/pi05
