# Google Colab

- **Org:** Google
- **Group:** cloud-and-data
- **What it is:** Hosted Jupyter notebooks in the browser with free GPU/TPU runtimes, also reachable from VS Code via Google's extension.
- **Offerings:** Free tier; Colab Pro and Pro+ sell compute units for faster GPUs (L4, A100, H100 on Pro+), longer runtimes and background execution up to 24 hours on Pro+.
- **Free / trial / eval:** Free access to an Nvidia T4 GPU (and a v5e-1 TPU option) "subject to quota restrictions and availability"; a free runtime runs at most 12 hours and stops when idle. Google explicitly does not publish the free usage limits — its FAQ says they vary over time.
- **Value today:** Mixed — the zero-friction way to get a GPU in a browser tab, and fine for interactive exploration. But the unpublished, fluctuating quota makes it unreliable for planned or repeated work; Kaggle's published 30 GPU-hours/week and Lightning AI's persistent studios both beat it when a job has to finish on schedule.
- **Watch / caveats:** The runtime and its files are deleted when a session ends; GPU access can simply be unavailable at peak times; the terms ban crypto mining and hosting production services on the free tier.
- **Sources:** https://fastero.com/blog/google-colab-limits ; https://fastero.com/blog/google-colab-gpu ; https://www.spheron.network/blog/google-colab-alternatives-8-gpu-clouds-compared-2026/
