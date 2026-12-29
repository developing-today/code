var __defProp = Object.defineProperty;
var __name = (target, value) => __defProp(target, "name", { value, configurable: true });

// src/index.js
import { WorkerEntrypoint } from "cloudflare:workers";
var LedgerService = class extends WorkerEntrypoint {
  static {
    __name(this, "LedgerService");
  }
  async appendDelivery(entry) {
    const row = await this.env.DB.prepare(
      `INSERT INTO deliveries
         (sender, repo, event_type, delivery_id, received_at, payload_key,
          headers, status, attempts)
       VALUES (?, ?, ?, ?, ?, ?, ?, 'pending', 0)
       ON CONFLICT(delivery_id) DO NOTHING
       RETURNING id`
    ).bind(
      entry.sender,
      entry.repo ?? null,
      entry.eventType,
      entry.deliveryId,
      entry.receivedAt,
      entry.payloadKey,
      entry.headers
    ).first();
    return { id: row ? row.id : null };
  }
};
export {
  LedgerService
};
//# sourceMappingURL=index.js.map
