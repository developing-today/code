# HTTP Status & Header Reference

Look up HTTP status codes and common headers without a network connection. `status 404` reads "404 Not Found, client error, retrying unchanged is pointless", and `header Cache-Control: max-age=60` explains a 60-second freshness lifetime.

Commands work the same on every host:

- `status 503` shows a code's reason phrase, class, retry advice, meaning, whether caches may reuse it by default, and an example status line.
- `codes 4xx` (or `codes 4`) lists the registered codes in one class.
- `header Cache-Control: no-cache, max-age=0` explains a header and, for Cache-Control, Retry-After, Age and Content-Length, its value. Header names match without regard to case, and the colon is optional.
- `example`, `reset` and `help`.

Summaries follow RFC 9110 and the IANA status code registry; the codes caches may reuse by default are the ones RFC 9110 section 15.1 lists. The app makes no network requests.
