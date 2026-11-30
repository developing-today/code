# Route fallback layout (route-pool decision #14432, 2026-11-26)

The complete fallback layout for every route in `.opencode/opencode.jsonc`.
The class edges are wired as the FINAL targets of each class route and are
guarded by `bin/check-opencode-route-rules.mjs` (`CLASS_FALLBACKS` there must
match this table and the config; the guard fails on drift). The pool-door
rows below are not guard-covered; they were audited against the config by
hand on 2026-11-29 (#17043).

## Semantics (Drew 2026-11-13)

1. **Regular chain first.** A pool's own regular chain always runs first and
   completely — ordered targets, weighted draws, and door failover inside the
   *-plan pools included. Class fallback never interleaves with or
   short-circuits the regular chain.
2. **Fallback is a second pass.** Fallback is a per-pool property and engages
   only after that pool's full regular chain is exhausted (all legs failed or
   quota-walled; a 100%-walled leg is never attempted — it counts as
   exhausted immediately). The fallback class brings its own seats and
   purpose.
3. **Walked down the chain, no repeats.** Entering a fallback class runs THAT
   class's full regular chain first, then its own fallback if it too
   exhausts — subject to a per-call visited set: a class already tried in
   this call is skipped, never re-entered. The class set is finite and each
   escalation consumes one, so every walk terminates at **specialist**, the
   sink. The current fallback graph is acyclic: workhorse ends at specialist,
   while scout reaches workhorse through background.

## Class routes

| Route | Regular chain (in order) | Class fallback | Why |
| --- | --- | --- | --- |
| small | limited (the per-member pool) | → speed | Light tier escalates to the latency tier. |
| speed | deepseek-flash-plan #high → gemini-hydrogen-plan #high → haiku-plan #high | → workhorse-last-resort → specialist | Keep the last resort on two lower-cost provider doors; skip the workhorse/summit detour for latency-bound small work. |
| workhorse | beam-plan → workhorse-ordered → workhorse-weighted → workhorse-last-resort | → specialist | Remove the empty stage and the edge into scout; the direct edge created a workhorse/scout loop. |
| summit | opus-plan #medium → argon-plan #high → Hydrogen #high (direct _antigravity) → Wonder #medium (direct _muse) → sol-plan #high | → specialist | Confirmed: the deliberate tier falls back to the hard-work tier. |
| specialist | fable-plan #low → haiku-plan #high → argon-plan #high → spark-plan #medium → sol-plan #medium | — (SINK) | No class fallback out of specialist; if every leg is down the call errors. |
| scout | beam-plan → longcat-plan → iceman-plan → inkling-plan → openrouter-free-plan → commandcode-free-plan → kilo-free-plan → deepseek-flash-plan #low → haiku-plan #low | → background | Routine work that exhausts the free/cheap seats escalates to the patient tier, then to workhorse through background. |
| background | MiMo Flash / DeepSeek Flash #high, peak-window aware (see config) → free shelf: flash-free-plan → gemini-free-plan → exaone-free-plan → hy4-flash-plan → glm-5-3-flash-zen-plan → glm-flash-free-plan → flint-plan → big-pickle-plan → nemotron-vl-plan → nemotron-lightning-plan → nvidia-free-plan → openrouter-free-plan → commandcode-free-plan → kilo-free-plan | → workhorse | Patient queue work escalates to the standard tier. |

## Workhorse stages and trial routes (no own class edges — escalation is workhorse's)

`workhorse-primary` is retained as an unreferenced empty route so its prior
decision history stays available; the live workhorse chain no longer includes
it.

| Route | Targets | Fallback |
| --- | --- | --- |
| workhorse-ordered | deepseek-effort-rr | Inherits workhorse (stage 1 of its chain). |
| workhorse-weighted | luna-effort-rr w10, Spark contributor #medium (direct _muse) w10, Hydrogen #low (direct _antigravity) w10, haiku-plan #high w10 | Inherits workhorse (stage 2). |
| workhorse-last-resort | Haiku 5.5 #high (direct _claude) → Sonnet 5.5 #low (direct _antigravity) | Inherits workhorse (stage 3, last before specialist). |
| deepseek-effort-rr | deepseek-flash-plan #high w3 / #low w1 (weighted trial, PR #9381) | Inherits workhorse via workhorse-ordered. |
| luna-effort-rr | openai-plan Luna #medium / #high (round-robin trial, PR #9018) | Inherits its consumers (workhorse-weighted). |
| limited | Luna #medium → Terra #low → MiMo Flash peak-aware → DeepSeek Flash #low peak-aware → Haiku #low | Inherits small. |
| deepseek-flash | deepseek-flash-plan (pass-through wrapper) | Inherits its consumers. |

## *-plan pools (no class edges — fallback is internal door failover)

Class escalation is inherited from the consuming class route above; a plan
never escalates on its own. "Doors" are the providers the pool fails over
between, in the pool's selection order.

| Pool | Doors (selection) | Note |
| --- | --- | --- |
| deepseek-flash-plan | OpenCode Go (3 workspaces) → OpenDesign Flash Eco → CommandCode → DeepSeek direct (round-robin; direct leg weight 0.1, the temporary PAYG tail seated last 2026-11-23) | The fleet's main DeepSeek pool. ClinePass and Mistral legs are no longer seated. |
| deepseek-pro-plan | OpenCode Go → OpenDesign → CommandCode (round-robin) | Pro sibling of the flash pool. ClinePass no longer seated. |
| luna-plan | openai-plan → OpenDesign → OpenCode Go → openai-payg-free → openai-payg #low (round-robin; PAYG legs are the temporary tails seated last 2026-11-23) | Legs present different contexts (200k vs 1.05M native). |
| terra-plan | openai-plan only (round-robin over its 2 doors) | Single-plan pool; door failover is openai-plan's. |
| sol-plan | openai-plan → OpenDesign (round-robin) | CommandCode no longer seated. |
| fable-plan | _claude only | **Single door — no internal failover.** If _claude is down, consumers fall through to their next seat. |
| haiku-plan | _claude → claude-payg #low (ordered) | The claude-payg leg is the temporary PAYG tail seated last (2026-11-23); without it this would be single-door. |
| sonnet-plan | _claude → Antigravity (round-robin) | |
| opus-plan | _claude → Antigravity (ordered) | |
| spark-plan | OpenCode Go → CommandCode → _muse (ordered) | Meta Spark across three doors. ClinePass no longer seated. |
| argon-plan | Antigravity (direct _antigravity) only (round-robin over the single leg) | OpenCode Go no longer seated. |
| gemini-hydrogen-plan | Antigravity ACP #medium → Antigravity ACP #low → google-free → Antigravity direct (round-robin) | ACP is the primary door per Drew's Antigravity ruling (2026-11-29); not single-door. |
| beam-plan | OpenCode Go (beam-free) → OpenCode Zen (beam-free) (round-robin) | The free-tier pool behind scout. (CommandCode door removed 2026-11-13, #9397; cat-jam-free is the same model — deliberately not seated. Zen door at full weight 3 since 2026-11-14: Drew’s limited-context demotion was posed as a question; models.dev lists identical context on both doors, 1,048,576.) |
| longcat-plan | OpenCode Go (longcat-2.5-free) → OpenCode Zen (longcat-2.5-free) (round-robin) | Free LongCat 2.5 pool behind scout (2026-11-14, probe-verified 3/3 workspaces). No AA listing. |
| iceman-plan | OpenCode Go (iceman-contributor-free) → OpenCode Zen (iceman-free) (round-robin) | Free Iceman pool behind scout (2026-11-14, probe-verified 3/3 workspaces). Stealth model, identity unclaimed; no AA listing. |
| mimo-flash-plan | OpenCode Zen (mimo-v2.6-flash-free) only (round-robin over the single leg, weight 3) | **Free-only since 2026-11-15 (Drew, direct order; #10497).** The paid legs (OpenCode Go, OpenDesign, CommandCode) are NOT seated — they survive only as paste-ready comments in the config's targets/weights. When the free cap is spent, callers fall through to the consuming route's next seat instead of paying for MiMo. |
| glm-5-3-plan | _vibe (Mistral) only | **Single door — no internal failover.** |
| glm-5-3-flash-plan | _vibe (Mistral) only | **Single door — no internal failover.** |
| flash-free-plan | OpenCode Zen (deepseek-v4.1-flash-free) (round-robin) | Zen's free DeepSeek Flash (AA v5 II 33 max) behind background (2026-11-14). Own pool: deepseek-flash-plan's leaves carry variant remaps the free door is not verified against. |
| inkling-plan | OpenCode Zen (inkling-2-small-free) (round-robin) | Free Inkling 2 Small (AA v5 II 31) behind scout (2026-11-14). |
| glm-5-3-flash-zen-plan | OpenCode Zen (glm-5.3-flash-free) (round-robin) | Free GLM 5.3 Flash (AA v5 II 28, ~48 tok/s) behind background (2026-11-14). Named distinctly from the _vibe glm-5-3-flash-plan above. |
| flint-plan | OpenCode Zen (flint-40b-free) (round-robin) | Free Flint 40B coding model behind background (2026-11-14). No AA listing. |
| big-pickle-plan | OpenCode Zen (big-pickle) (round-robin) | Zen stealth free model behind background (2026-11-14). Rotating backend — no benchmark attaches. |
| nemotron-vl-plan | OpenCode Zen (nemotron-3.5-super-vl-free) (round-robin) | Free Nemotron VL (AA v5 II 13.6) behind background (2026-11-14). |
| nemotron-lightning-plan | OpenCode Zen (nemotron-3.5-lightning-free) (round-robin) | Free Nemotron Lightning (AA v5 II 5.5) — last free leg in background (2026-11-14). |
| gemini-free-plan | google-free: Hydrogen #xhigh → Gemini 3.8 Flash #high → 3.5 Flash #high → 3.5 Flash Lite #high → 3.1 Flash Lite #high (round-robin) | Free Gemini shelf behind background. |
| exaone-free-plan | exaone (k-exaone v2.5) (round-robin over the single leg) | Free EXAONE shelf behind background. |
| hy4-flash-plan | OpenCode Go (hy4-flash-free) → OpenCode Zen (hy4-flash-free) (round-robin) | Free HY4 Flash shelf behind background. |
| glm-flash-free-plan | zai: GLM 4.7 Flash → GLM 4.5 Flash (round-robin) | Free GLM shelf behind background. Named distinctly from the glm-5-3 rows above. |
| nvidia-free-plan | NVIDIA-hosted free shelf (round-robin over the seated free models: Nemotron 3 Ultra, MiniMax M3.1 Flash, Gemma 4 31B IT, Mistral Large 4, Muse Glimmer, Kimi K3.1 Pro, and the Nemotron/Laguna/Step free legs) | Behind background. |
| openrouter-free-plan | OpenRouter free shelf (round-robin over the seated :free models) | Behind scout and background. |
| commandcode-free-plan | CommandCode free: Laguna S 2.1 → Ling 3.0 Flash Santé → Ling 3.1 Flash → Beam → Glyph Cluster (round-robin) | Behind scout and background. |
| kilo-free-plan | Kilo (kilo-auto/free) (round-robin over the single leg) | Behind scout and background. |
| groq-free-plan | Groq: GPT-OSS 120B → GPT-OSS 20B → Qwen 3.8 27B (round-robin) | Free Groq shelf; not seated in a class chain. |
| gemini-embed-plan | google-free: Gemini Embedding 2 → Gemini Embedding 001 (round-robin) | **Embeddings — NOT a chat pool** (purpose: embed). |
| stt-plan | Groq: Whisper Large v3 → Whisper Large v3 Turbo (round-robin) | **Transcription — NOT a chat pool** (purpose: transcribe). |
| tts-plan | Groq: Orpheus v1 English → Orpheus Arabic Saudi (round-robin) | **Speech — NOT a chat pool** (purpose: speak). |
| prompt-guard-plan | Groq: Llama Prompt Guard 2 22M → 86M (round-robin) | **Guard models — NOT a chat pool** (purpose: guard). |
| systemone | openai-payg-free (Luna) → OpenCode Zen (jev-1.13-free) → google-free (gemini-decision-1) → openai-payg (Luna #low) (round-robin) | **Decision models — NOT a chat pool.** System-1 typed-question endpoint; never seated in a chat tier (2026-11-14). |

## Provider routes (door sets, expanded per model)

| Provider route | Doors |
| --- | --- |
| openai-plan | _openai.alt, _openai.main (server-side round-robin) |
| mistral-plan | _vibe, mistral |
| opencode-go-plans | opencode-go.drewrypope, opencode-go.popesdrew, opencode-go.developing-today-0 |
| zen-plans | opencode.drewrypope, opencode.popesdrew, opencode.developing-today-0 |

## Guard

`bin/check-opencode-route-rules.mjs` enforces: (a) each class route's targets
end with exactly its declared fallback chain (drift fails); (b) every class
can reach specialist through the fallback graph; (c) a simulated escalation
walk from every class terminates at specialist without revisiting a class;
(d) the composition graph (all route→route edges EXCEPT the declared
fallback pairs) is acyclic — a composition cycle is reported with its path.
