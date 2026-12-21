import { spawn } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

const chromePath = [process.env.CHROME_BIN, "/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser"]
  .find((p) => p && existsSync(p));

// Both fixtures use a private Chrome profile. Some CI hosts suppress the
// "DevTools listening" line, so also accept Chrome's own port file. Limit
// the startup wait separately from the assertions made against the page.
function launchChrome(userData) {
  const child = spawn(chromePath, [
    "--headless=new", "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage",
    "--no-first-run", "--no-default-browser-check", "--disable-background-networking",
    "--remote-debugging-port=0", "--user-data-dir=" + userData, "about:blank",
  ], { stdio: ["ignore", "pipe", "pipe"], detached: process.platform !== "win32" });
  const exited = new Promise(resolve => {
    child.once("exit", resolve);
    child.once("error", resolve);
  });
  const ready = new Promise((resolve, reject) => {
    let log = "";
    const finish = (url, error) => {
      clearTimeout(timer);
      clearInterval(poll);
      child.stdout.off("data", capture);
      child.stderr.off("data", capture);
      child.off("error", failed);
      child.off("exit", stopped);
      if (error) reject(new Error(error + "\n" + log));
      else resolve(url);
    };
    const failed = error => finish(null, "Chrome failed to start: " + error.message);
    const stopped = (code, signal) => finish(null, "Chrome exited during startup: " + (signal ?? code));
    const capture = chunk => {
      log = (log + chunk.toString()).slice(-2048);
      const match = log.match(/DevTools listening on (ws:\/\/[^\s]+)\s/);
      if (match) finish(match[1]);
    };
    const timer = setTimeout(() => finish(null, "Chrome DevTools startup timeout"), 30000);
    const poll = setInterval(() => {
      let text;
      try { text = readFileSync(join(userData, "DevToolsActivePort"), "utf8"); }
      catch { return; } // Chrome has not created the file yet.
      const match = text.trim().match(/^(\d+)\r?\n(\/devtools\/browser\/[a-f0-9-]+)$/i);
      if (match) finish("ws://127.0.0.1:" + match[1] + match[2]);
    }, 100);
    child.once("error", failed);
    child.once("exit", stopped);
    child.stderr.on("data", capture);
    child.stdout.on("data", capture);
  });
  return {
    ready,
    async close() {
      if (child.exitCode === null && child.signalCode === null) {
        if (process.platform !== "win32" && child.pid) {
          try { process.kill(-child.pid, "SIGKILL"); } catch { child.kill("SIGKILL"); }
        } else {
          child.kill("SIGKILL");
        }
      }
      await exited;
    },
  };
}

async function cdpConnect(wsUrl) {
  const ws = new WebSocket(wsUrl);
  await new Promise((resolve, reject) => {
    ws.addEventListener("open", resolve, { once: true });
    ws.addEventListener("error", reject, { once: true });
  });
  let seq = 0;
  const pending = new Map();
  const events = [];
  ws.addEventListener("message", (msg) => {
    const data = JSON.parse(msg.data);
    if (data.id && pending.has(data.id)) {
      const { resolve, reject } = pending.get(data.id);
      pending.delete(data.id);
      if (data.error) reject(new Error(data.error.message));
      else resolve(data.result);
    } else if (data.method) {
      events.push(data);
    }
  });
  const call = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const id = ++seq;
      pending.set(id, { resolve, reject });
      ws.send(JSON.stringify({ id, method, params }));
    });
  return { call, events, close: () => ws.close() };
}

export { chromePath, launchChrome, cdpConnect };
