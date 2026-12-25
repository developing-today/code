# Autopilot: Workload Autoscaling at Google (EuroSys 2020)

- **Track / Cells**: Track A (`A259`, `A260`, `A261`)
- **Batch**: `21513-b196` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Triple Closed-Loop Control Architecture

Autopilot (Rzadca et al., _EuroSys 2020_) is Google's primary internal autoscaler on Borg, structured as a **triple of closed-loop control systems**:

1. **Horizontal autoscaler**: Adjusts the number of per-job task replicas (`n_r[t] = r_S[t] / r*`) from recent aggregated utilization samples.
2. **Vertical CPU autoscaler**: Sizes per-task CPU limits.
3. **Vertical memory autoscaler**: Sizes per-task memory limits, where under-provisioning triggers disruptive Out-Of-Memory (OOM) kills rather than graceful throttling.

Resource usage across all tasks of a job is aggregated every **5 minutes** into compact usage histograms `s[t]`.

## 2. Moving-Window vs. ML Meta-Algorithm Recommenders

Autopilot uses two core vertical-scaling recommenders:

- **Exponentially-smoothed moving-window recommender**:
  - Weights historical 5-minute histograms by exponentially decaying weights `w[tau] = 2^(-tau / t_{1/2})` so limits rise quickly under load spikes but decay slowly during temporary dips.
  - Tuned for long-running jobs with a **12-hour half-life** for CPU and a **48-hour half-life** for memory.
  - Computes load-weighted percentiles (or mean `S_avg` for CPU-throttling-tolerant batch jobs), adds a **10--15% safety margin** (smaller for large limits), and takes the **1-hour trailing maximum** to suppress oscillation.
- **ML meta-algorithm recommender**:
  - Inspired by reinforcement learning / online experts, it runs a portfolio of parameterized `argmin` models `(d_m, M_m)` (decay rate and safety margin) in parallel over candidate histogram-bucket limits `L`.
  - Each model scores exponentially smoothed overrun and underrun costs against historical histograms, and Autopilot dynamically selects whichever model would have achieved the lowest historical cost for that specific job.

## 3. Primary Sources

- Rzadca et al., _Autopilot: Workload Autoscaling at Google_, EuroSys 2020: https://john.e-wilkes.com/papers/2020-EuroSys-Autopilot.pdf
  Autopilot (Rzadca et al., _EuroSys 2020_) is Google's primary internal autoscaler on Borg, structured as a **triple of closed-loop control systems**:
- Rzadca et al., _Autopilot: Workload Autoscaling at Google_, EuroSys 2020: https://john.e-wilkes.com/papers/2020-EuroSys-Autopilot.pdf
