// Rewrite only a verified same-origin browser request for the local integration
// proxy. The upstream ID host has a different loopback port and enforces its own
// Host/Origin equality. Native peers send no Origin and retain that behavior.
export function upstreamWebSocketHeaders(requestHeaders, upstreamHost, expectedBrowserHost = null) {
  const headers = { ...requestHeaders, host: upstreamHost };
  if (expectedBrowserHost === null) return headers;
  if (requestHeaders.host !== expectedBrowserHost ||
      requestHeaders.origin !== `http://${expectedBrowserHost}`) return null;
  headers.origin = `http://${upstreamHost}`;
  return headers;
}
