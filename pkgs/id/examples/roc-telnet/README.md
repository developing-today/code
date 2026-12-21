# `roc-telnet` — Standalone RFC 854/857/858/1073/1091 Telnet Roc platform

Serves pure Roc apps natively over Telnet (`id-worlds::world_telnet`) with IAC `ECHO`/`SGA`/`NAWS`/`TTYPE` negotiation, ANSI or zero-ESC NVT line mode, and the `#13929 Q4` non-loopback plaintext security gate.

## Test the demo app

```bash
roc test pkgs/id/examples/roc-telnet/demo.roc
```
