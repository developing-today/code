/**
 * GPU tuning policy (Drew 2027-01-02 04:24): off when no longer
 * free, off aggressively when other pool can handle or activity is
 * low, never indefinite, more hours slightly over higher quality.
 * Review daily at first, then weekly; tuning bounded, cap never
 * removed. Fix-forward: sibling merge landed the tests/import
 * without this module; implemented to that oracle.
 */
export interface GpuTuningConfig {
  max_runtime_seconds: number;
  min_billed_seconds: number;
  idle_off_seconds: number;
  min_queue_to_start: number;
  min_uncached_ratio: number;
  daily_review_until: string;
  last_review_on?: string;
}
export const DEFAULT_GPU_TUNING: GpuTuningConfig = {
  max_runtime_seconds: 1800,
  min_billed_seconds: 60,
  idle_off_seconds: 120,
  min_queue_to_start: 10,
  min_uncached_ratio: 0.2,
  daily_review_until: "2027-01-16",
};
export const GPU_BILLING = {
  free_tier_gpu: false,
  note: "No free GPU tier on GCP; Cloud Run L4 per instance-second against credits, capped.",
  usd_per_hour_smallest_l4: 1.05,
};
export interface GpuState {
  running: boolean;
  runtime_seconds: number;
  idle_seconds: number;
  queued_uncached: number;
  recent_total: number;
  recent_cache_hits: number;
  free_available: boolean;
  other_pool_can_handle: boolean;
}
export interface GpuDecision { action: "on" | "off" | "hold"; reason: string }

export function decideGpu(s: GpuState, cfg: GpuTuningConfig = DEFAULT_GPU_TUNING): GpuDecision {
  if (s.running) {
    if (s.runtime_seconds >= Math.min(cfg.max_runtime_seconds, 1800))
      return { action: "off", reason: "hard runtime cap reached; never indefinite" };
    if (!s.free_available && s.runtime_seconds >= cfg.min_billed_seconds)
      return { action: "off", reason: "no longer free" };
    if (s.idle_seconds >= cfg.idle_off_seconds && s.runtime_seconds >= cfg.min_billed_seconds)
      return { action: "off", reason: "idle tail past billed minimum; low activity" };
    if (s.other_pool_can_handle && s.queued_uncached === 0 && s.runtime_seconds >= cfg.min_billed_seconds)
      return { action: "off", reason: "other pool can handle" };
    return { action: "hold", reason: "running within caps" };
  }
  if (!s.free_available) return { action: "off", reason: "no longer free" };
  if (s.other_pool_can_handle && s.queued_uncached < cfg.min_queue_to_start)
    return { action: "hold", reason: "other pool can handle" };
  const uncachedRatio = s.recent_total > 0 ? 1 - s.recent_cache_hits / s.recent_total : 1;
  if (s.queued_uncached < cfg.min_queue_to_start)
    return { action: "hold", reason: "queue below start threshold" };
  if (uncachedRatio < cfg.min_uncached_ratio)
    return { action: "hold", reason: "cache covers most work; uncached ratio too low" };
  return { action: "on", reason: "queued uncached overflow" };
}

export function reviewCadence(cfg: GpuTuningConfig, now = new Date()): "daily" | "weekly" {
  return now.toISOString().slice(0, 10) <= cfg.daily_review_until ? "daily" : "weekly";
}
export function reviewDue(cfg: GpuTuningConfig, now = new Date()): boolean {
  if (!cfg.last_review_on) return true;
  const days = (now.getTime() - Date.parse(cfg.last_review_on)) / 86400_000;
  return reviewCadence(cfg, now) === "daily" ? days >= 1 : days >= 7;
}
export interface GpuObservations {
  idle_billed_ratio: number;
  queue_wait_p95_seconds: number;
  utilization: number;
}
export function tuneGpu(cfg: GpuTuningConfig, o: GpuObservations): GpuTuningConfig {
  const next = { ...cfg };
  if (o.idle_billed_ratio > 0.5 || o.utilization < 0.3)
    next.min_queue_to_start = Math.min(200, Math.ceil(cfg.min_queue_to_start * 1.5) + 1);
  if (o.queue_wait_p95_seconds > 300 && o.utilization > 0.7)
    next.min_queue_to_start = Math.max(1, Math.floor(cfg.min_queue_to_start * 0.8));
  next.max_runtime_seconds = Math.min(next.max_runtime_seconds, 1800);
  return next;
}

/** Spend policy: free-credit bound, aggressive off, hours > quality. */
export interface GpuPolicyInput {
  freeRemainingUsd: number;
  hourlyUsd: number;
  nowMs: number;
  freeUntilMs?: number;
  otherPoolCanHandle: boolean;
  idleMinutes: number;
  idleOffMinutes: number;
  queued: number;
}
export function gpuPolicy(i: GpuPolicyInput): GpuDecision & { hoursRemaining: number } {
  const hoursRemaining = i.hourlyUsd > 0 ? i.freeRemainingUsd / i.hourlyUsd : 0;
  if (i.freeUntilMs !== undefined && i.nowMs >= i.freeUntilMs)
    return { action: "off", reason: "no-longer-free: free window expired", hoursRemaining };
  if (i.freeRemainingUsd <= 0)
    return { action: "off", reason: "no-longer-free: free credit exhausted", hoursRemaining };
  if (i.freeRemainingUsd < i.hourlyUsd)
    return { action: "off", reason: "next hour would exceed remaining free credit", hoursRemaining };
  if (i.queued === 0 && i.otherPoolCanHandle)
    return { action: "off", reason: "other pool can handle", hoursRemaining };
  if (i.queued === 0 && i.idleMinutes >= i.idleOffMinutes)
    return { action: "off", reason: "low activity: idle past threshold", hoursRemaining };
  if (i.queued > 0) return { action: "on", reason: "queued overflow within free credit", hoursRemaining };
  return { action: "hold", reason: "within free credit, nothing queued", hoursRemaining };
}
export interface GpuModelOption { id: string; hourly_usd: number; quality: number }
export function pickGpuModel(models: GpuModelOption[], _freeUsd: number, qualityFloor = 0): GpuModelOption {
  const eligible = models.filter((m) => m.quality >= qualityFloor);
  const pool = eligible.length ? eligible : models;
  // More hours slightly over higher quality: cheapest per quality
  // point, with hours (inverse hourly cost) weighted first.
  return [...pool].sort((a, b) =>
    (a.hourly_usd / Math.sqrt(a.quality)) - (b.hourly_usd / Math.sqrt(b.quality)))[0];
}
