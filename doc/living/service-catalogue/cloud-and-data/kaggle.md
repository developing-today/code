# Kaggle

- **Org:** Kaggle (a Google subsidiary)
- **Group:** cloud-and-data
- **What it is:** A hosted notebook platform that gives every account free GPU and TPU compute in the browser, alongside its datasets, models and competitions community.
- **Offerings:** Notebooks (the compute product), Datasets, Models hub, Competitions. There is no paid notebook tier — heavier work is expected to move to Google Cloud.
- **Free / trial / eval:** About 30 GPU-hours per week (GPU T4 x2, two 16 GB cards; the P100 was retired 15 September 2026) plus about 20 TPU-hours per week (TPU v5e-8). Sessions run up to 12 hours (9 on TPU), background execution is supported, and the weekly quota resets Saturday 00:00 UTC. A phone-verified account is required for GPU and internet access.
- **Value today:** High — this is the most generous recurring free GPU offer anywhere: a published weekly quota, dual-GPU sessions and background runs make it genuinely usable for scheduled evals, embedding bake-offs and small training jobs, not just interactive tinkering. Colab's free tier publishes no quota at all; Kaggle beats it for planned work.
- **Watch / caveats:** Notebook disks are ephemeral (about 20 GB auto-saved), the T4 has no bf16 support, and quota time burns while a GPU session is open, not only while cells run.
- **Sources:** https://fastero.com/blog/kaggle-gpu ; https://dev.to/viswaretas_kotra/how-can-you-get-free-cloud-gpus-for-ai-training-522f ; https://d2l.ai/chapter_appendix-tools-for-deep-learning/hosted-notebooks.html
