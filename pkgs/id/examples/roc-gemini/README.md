# `roc-gemini` — Standalone TLS Gemini (`gemini://`) Roc platform

Serves pure Roc apps natively over TLS 1.2/1.3 (`id-platform-gemini`) as `20 text/gemini` Gemtext with `10`/`11` input prompts and TOFU certificate pinning, plus `/compat/gemini/*` semantic HTML gateway.

## Test the demo app

```bash
roc test pkgs/id/examples/roc-gemini/demo.roc
```
