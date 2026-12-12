# ID flock lab

The experiment in #22767 runs one steering policy on three hosts. Roc owns the policy. Each host owns transient entity storage and executes the same fixed-step arithmetic. The durable graph can retain a seed, policy and boundary checkpoint. Replaying a run needs no graph writes per bird.

Keep simulation timings separate from capture and display. Compare exact states before timing. A faster result on this task says nothing about structural changes, relation queries or full-world throughput.
