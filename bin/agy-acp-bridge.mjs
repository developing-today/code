// agy-acp-bridge.mjs — OpenAI-compatible HTTP bridge to native `agy acp`.
//
// Drew's ruling (2026-11-29): Antigravity is reached ONLY through Google's
// own `agy` CLI over ACP (Agent Client Protocol). OpenCode has no native
// ACP provider, so this bridge exposes an OpenAI-compatible
// /v1/chat/completions endpoint and drives `agy acp` over stdio ACP.
//
// The ACP agent (agy) runs its own tools on this host; the bridge returns
// its text. One ACP session is kept per OpenCode conversation, keyed by a
// hash of the system prompt + first user message (OpenCode resends full
// history each call, so the key is stable across a session's turns).
//
// Zero dependencies. Node >= 18.
import http from "node:http";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readdirSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { localBridgeRequest, isJsonPost } from "./agy-acp-local-boundary.mjs";

const PORT = Number(process.env.AGY_BRIDGE_PORT || 18752);
const HOST = "127.0.0.1";
const AGY = process.env.AGY_BIN || "/etc/profiles/per-user/user/bin/agy";
const BASE_CWD = process.env.AGY_BRIDGE_CWD || homedir();
const IDLE_MS = 30 * 60 * 1000;
const PROMPT_CAP_MS = 30 * 60 * 1000;

function log(...a) {
  console.log(new Date().toISOString(), "[agy-acp-bridge]", ...a);
}

function additionalDirs() {
  const git = join(homedir(), "git");
  try {
    return readdirSync(git)
      .filter((n) => n.startsWith("wt-agy-"))
      .map((n) => join(git, n))
      .filter((p) => existsSync(p));
  } catch {
    return [];
  }
}

// ---------- ACP client over stdio ----------
class AcpSession {
  constructor(key) {
    this.key = key;
    this.proc = null;
    this.buf = "";
    this.nextId = 1;
    this.pending = new Map(); // id -> {resolve, reject}
    this.sessionId = null;
    this.currentModel = null;
    this.chunkHandler = null; // fn(text) during a prompt
    this.busy = false;
    this.queue = [];
    this.lastUsed = Date.now();
    this.dead = false;
  }

  async start() {
    const agyBin = existsSync(AGY) ? AGY : "agy";
    this.proc = spawn(agyBin, ["acp"], { stdio: ["pipe", "pipe", "pipe"] });
    this.proc.stdout.on("data", (d) => this.onData(d));
    this.proc.stderr.on("data", (d) =>
      process.stderr.write(`[agy ${this.key.slice(0, 6)}] ${d}`),
    );
    this.proc.on("exit", (code) => {
      this.dead = true;
      for (const { reject } of this.pending.values())
        reject(new Error(`agy exited (${code})`));
      this.pending.clear();
      log("session proc exit", this.key.slice(0, 8), code);
    });
    const init = await this.request("initialize", {
      protocolVersion: 1,
      clientCapabilities: {
        fs: { readTextFile: false, writeTextFile: false },
        terminal: false,
      },
      clientInfo: { name: "agy-acp-bridge", version: "1.0" },
    });
    if (!init || init.error) throw new Error("ACP initialize failed");
    const created = await this.request("session/new", {
      cwd: BASE_CWD,
      additionalDirectories: additionalDirs(),
      mcpServers: [],
    });
    if (!created || created.error || !created.sessionId)
      throw new Error(
        "ACP session/new failed: " + JSON.stringify(created).slice(0, 300),
      );
    this.sessionId = created.sessionId;
    const cur = (created.models || {}).currentModelId;
    if (cur) this.currentModel = cur;
    await this.request("session/set_mode", {
      sessionId: this.sessionId,
      modeId: "auto",
    }).catch(() => {});
    log("session started", this.key.slice(0, 8), this.sessionId);
  }

  onData(d) {
    this.buf += d.toString("utf8");
    let idx;
    while ((idx = this.buf.indexOf("\n")) >= 0) {
      const line = this.buf.slice(0, idx).trim();
      this.buf = this.buf.slice(idx + 1);
      if (!line) continue;
      let msg;
      try {
        msg = JSON.parse(line);
      } catch {
        continue;
      }
      this.onMessage(msg);
    }
  }

  onMessage(msg) {
    if (msg.id !== undefined && (msg.result !== undefined || msg.error)) {
      const p = this.pending.get(msg.id);
      if (p) {
        this.pending.delete(msg.id);
        if (msg.error) p.reject(new Error(JSON.stringify(msg.error).slice(0, 300)));
        else p.resolve(msg.result);
      }
      return;
    }
    if (msg.method && msg.id !== undefined) {
      // Server -> client request. Answer permission requests by allowing;
      // anything else gets a method-not-found style error.
      if (msg.method === "session/request_permission") {
        const opts = (msg.params && msg.params.options) || [];
        const pick =
          opts.find((o) => o.kind === "allow_always") ||
          opts.find((o) => o.kind === "allow_once") ||
          opts[0];
        this.send({
          jsonrpc: "2.0",
          id: msg.id,
          result: {
            outcome: { outcome: "selected", optionId: pick ? pick.optionId : "allow" },
          },
        });
      } else {
        this.send({
          jsonrpc: "2.0",
          id: msg.id,
          error: { code: -32601, message: "not supported by bridge" },
        });
      }
      return;
    }
    if (msg.method === "session/update" && this.chunkHandler) {
      const u = (msg.params && msg.params.update) || {};
      if (
        u.sessionUpdate === "agent_message_chunk" &&
        u.content &&
        u.content.type === "text"
      ) {
        this.chunkHandler(u.content.text);
      }
    }
  }

  send(obj) {
    this.proc.stdin.write(JSON.stringify(obj) + "\n");
  }

  request(method, params) {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.send({ jsonrpc: "2.0", id, method, params });
    });
  }

  async setModel(modelId) {
    if (this.currentModel === modelId) return;
    await this.request("session/set_model", {
      sessionId: this.sessionId,
      modelId,
    });
    this.currentModel = modelId;
  }

  prompt(text, onChunk) {
    return new Promise((resolve, reject) => {
      this.queue.push({ text, onChunk, resolve, reject });
      this.pump();
    });
  }

  async pump() {
    if (this.busy) return;
    const job = this.queue.shift();
    if (!job) return;
    this.busy = true;
    this.lastUsed = Date.now();
    this.chunkHandler = job.onChunk || null;
    const cap = setTimeout(() => {
      this.chunkHandler = null;
      this.busy = false;
      job.reject(new Error("prompt exceeded bridge cap"));
      this.pump();
    }, PROMPT_CAP_MS);
    try {
      const res = await this.request("session/prompt", {
        sessionId: this.sessionId,
        prompt: [{ type: "text", text: job.text }],
      });
      clearTimeout(cap);
      this.chunkHandler = null;
      this.busy = false;
      this.lastUsed = Date.now();
      job.resolve(res || {});
      this.pump();
    } catch (e) {
      clearTimeout(cap);
      this.chunkHandler = null;
      this.busy = false;
      job.reject(e);
      this.pump();
    }
  }
}

// ---------- session pool ----------
const sessions = new Map();
async function getSession(key) {
  let s = sessions.get(key);
  if (s && !s.dead) return s;
  s = new AcpSession(key);
  await s.start();
  sessions.set(key, s);
  return s;
}
setInterval(() => {
  const now = Date.now();
  for (const [k, s] of sessions) {
    if (!s.busy && now - s.lastUsed > IDLE_MS) {
      try {
        s.proc.kill();
      } catch {}
      sessions.delete(k);
    }
  }
}, 60_000).unref();

// ---------- request shaping ----------
function msgText(m) {
  if (typeof m.content === "string") return m.content;
  if (Array.isArray(m.content))
    return m.content
      .map((p) => (p.type === "text" ? p.text || "" : `[${p.type}]`))
      .join("");
  return "";
}

function resolveModel(body) {
  const raw = String(body.model || "gemini-4-hydrogen-medium");
  const suffix = raw.match(/-(low|medium|high|xhigh)$/);
  if (raw.startsWith("gemini-4-hydrogen") && suffix)
    return "gemini-4-hydrogen-" + suffix[1];
  const eff = body.reasoning_effort || body.reasoningEffort;
  if (raw.startsWith("gemini-4-hydrogen") && eff)
    return "gemini-4-hydrogen-" + eff;
  if (raw.startsWith("gemini-4-hydrogen")) return "gemini-4-hydrogen-medium";
  return raw; // other ACP model ids pass through (e.g. claude-sonnet-4-6)
}

function sessionKey(messages) {
  const sys = messages.filter((m) => m.role === "system").map(msgText).join("\n");
  const firstUser = messages.find((m) => m.role === "user");
  return createHash("sha256")
    .update(sys + "\n===\n" + (firstUser ? msgText(firstUser) : ""))
    .digest("hex");
}

function promptFor(messages, fresh) {
  const last = messages[messages.length - 1];
  if (!fresh) return msgText(last);
  const parts = [];
  const sys = messages.filter((m) => m.role === "system").map(msgText).join("\n");
  if (sys) parts.push("SYSTEM:\n" + sys);
  const convo = messages.filter((m) => m.role !== "system");
  convo.forEach((m, i) => {
    const label =
      i === convo.length - 1 && m.role === "user"
        ? "CURRENT REQUEST"
        : m.role.toUpperCase();
    parts.push(label + ":\n" + msgText(m));
  });
  return parts.join("\n\n");
}

// ---------- HTTP ----------
const server = http.createServer(async (req, res) => {
  // Loopback-only owner-local translator. Never register this as a remote relay.
  if (!localBridgeRequest(req, PORT)) {
    res.writeHead(403, { "content-type": "application/json" });
    res.end(JSON.stringify({ error: { message: "local bridge only" } }));
    return;
  }
  const url = new URL(req.url, "http://localhost");
  if (url.pathname === "/health") {
    res.writeHead(200, { "content-type": "application/json" });
    res.end(JSON.stringify({ ok: true, sessions: sessions.size }));
    return;
  }
  if (url.pathname === "/v1/models") {
    res.writeHead(200, { "content-type": "application/json" });
    res.end(
      JSON.stringify({
        object: "list",
        data: [
          "gemini-4-hydrogen",
          "gemini-4-hydrogen-low",
          "gemini-4-hydrogen-medium",
          "gemini-4-hydrogen-high",
          "gemini-4-hydrogen-xhigh",
        ].map((id) => ({ id, object: "model", owned_by: "antigravity-acp" })),
      }),
    );
    return;
  }
  if (url.pathname !== "/v1/chat/completions" || req.method !== "POST") {
    res.writeHead(404, { "content-type": "application/json" });
    res.end(JSON.stringify({ error: { message: "not found" } }));
    return;
  }
  if (!isJsonPost(req)) {
    res.writeHead(415, { "content-type": "application/json" });
    res.end(JSON.stringify({ error: { message: "application/json required" } }));
    return;
  }
  let raw = "";
  req.on("data", (d) => (raw += d));
  req.on("end", async () => {
    let body;
    try {
      body = JSON.parse(raw);
    } catch {
      res.writeHead(400, { "content-type": "application/json" });
      res.end(JSON.stringify({ error: { message: "bad json" } }));
      return;
    }
    const messages = body.messages || [];
    const key = sessionKey(messages);
    const modelId = resolveModel(body);
    const stream = !!body.stream;
    const id = "chatcmpl-" + createHash("sha256").update(key + Date.now()).digest("hex").slice(0, 16);
    const created = Math.floor(Date.now() / 1000);
    try {
      const existed = sessions.has(key) && !sessions.get(key).dead;
      const sess = await getSession(key);
      await sess.setModel(modelId);
      const text = promptFor(messages, !existed);
      if (stream) {
        res.writeHead(200, {
          "content-type": "text/event-stream",
          "cache-control": "no-cache",
          connection: "keep-alive",
        });
        const delta = (t) => {
          res.write(
            "data: " +
              JSON.stringify({
                id,
                object: "chat.completion.chunk",
                created,
                model: body.model || modelId,
                choices: [
                  { index: 0, delta: { content: t }, finish_reason: null },
                ],
              }) +
              "\n\n",
          );
        };
        const result = await sess.prompt(text, delta);
        res.write(
          "data: " +
            JSON.stringify({
              id,
              object: "chat.completion.chunk",
              created,
              model: body.model || modelId,
              choices: [{ index: 0, delta: {}, finish_reason: "stop" }],
              usage: result.usage || undefined,
            }) +
            "\n\n",
        );
        res.write("data: [DONE]\n\n");
        res.end();
      } else {
        let full = "";
        const result = await sess.prompt(text, (t) => (full += t));
        res.writeHead(200, { "content-type": "application/json" });
        res.end(
          JSON.stringify({
            id,
            object: "chat.completion",
            created,
            model: body.model || modelId,
            choices: [
              {
                index: 0,
                message: { role: "assistant", content: full },
                finish_reason: "stop",
              },
            ],
            usage: result.usage
              ? {
                  prompt_tokens: result.usage.inputTokens || 0,
                  completion_tokens: result.usage.outputTokens || 0,
                  total_tokens: result.usage.totalTokens || 0,
                }
              : undefined,
          }),
        );
      }
    } catch (e) {
      log("completion error", e.message);
      if (!res.headersSent) {
        res.writeHead(502, { "content-type": "application/json" });
        res.end(
          JSON.stringify({
            error: { message: String(e.message || e), type: "acp_bridge_error" },
          }),
        );
      } else {
        try {
          res.end();
        } catch {}
      }
    }
  });
});
server.listen(PORT, HOST, () => log(`listening on http://${HOST}:${PORT}`));
