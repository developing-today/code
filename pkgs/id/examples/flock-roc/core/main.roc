# ABI boundary: pure Roc package exporting `Flight` (no platform or Wasm FFI imports).
# Consumed by ../main.roc (../../roc-stdio/platform.roc, native x64musl stdio ABI)
# and ../web/main.roc (../../roc-web-wasm/ABI.md, 14 web_* exports, v1).
package [Flight] {}
