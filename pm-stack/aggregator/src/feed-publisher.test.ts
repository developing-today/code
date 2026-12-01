import { describe, expect, test } from "bun:test";
import {
  buildFeedPublishPayload,
  createFeedPublisher,
  createFeedPublisherGetter,
  FEED_DOOR_TOKEN_NAME,
  type FeedPublishSource,
} from "./feed-publisher.ts";

// Oracle: #18229's publish contract — the projection is the
// feed's consumer sections exactly as built (never edited),
// generatedAt is the freshness clock every reader labels from
// (a feed without a parseable one is refused, the
// dns-publisher idiom), the token crosses the wire only as the
// Authorization header, and an unresolvable token by name is a
// configuration fact (null publisher), never an error.

const FEED: FeedPublishSource = {
  generatedAt: "2026-12-01T16:13:37.000Z",
  answers: [{ ledgerId: "demo-item", answeredAt: "2026-12-01T16:10:00.000Z", via: "push" }],
  decisionResolutions: [{ setId: "s1", ledgerId: "demo-item", qid: "q1", kind: "answered" }],
  meta: { sections: { quota: { status: "ok" } } },
};

describe("buildFeedPublishPayload", () => {
  test("projects exactly the consumer sections, unedited", () => {
    expect(buildFeedPublishPayload(FEED)).toEqual({
      generatedAt: FEED.generatedAt,
      answers: FEED.answers,
      decisionResolutions: FEED.decisionResolutions,
      sections: { quota: { status: "ok" } },
    });
  });

  test("absent sections default to empty, never invented content", () => {
    expect(buildFeedPublishPayload({ generatedAt: FEED.generatedAt })).toEqual({
      generatedAt: FEED.generatedAt,
      answers: [],
      decisionResolutions: [],
      sections: {},
    });
  });

  test("refuses a feed without a parseable generatedAt", () => {
    expect(() => buildFeedPublishPayload({ generatedAt: "not-a-timestamp" })).toThrow(
      "without a valid generatedAt",
    );
  });
});

describe("createFeedPublisher", () => {
  test("posts the projection to the door with the token as Bearer only", async () => {
    const seen: { url: string; init: RequestInit }[] = [];
    const publisher = createFeedPublisher({
      baseUrl: "https://door.example/",
      token: "door-token-value",
      fetchImpl: async (url, init) => {
        seen.push({ url, init });
        return new Response(
          JSON.stringify({
            route: "cloudflare-feed-door",
            publishedAt: "2026-12-01T16:14:00.000Z",
            generatedAt: FEED.generatedAt,
            answers: 1,
            decisionResolutions: 1,
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      },
    });
    const answer = await publisher.publish(FEED);
    expect(answer).toEqual({
      route: "cloudflare-feed-door",
      publishedAt: "2026-12-01T16:14:00.000Z",
      generatedAt: FEED.generatedAt,
      answers: 1,
      decisionResolutions: 1,
    });
    expect(seen).toHaveLength(1);
    expect(seen[0].url).toBe("https://door.example/v1/feed/publish");
    const headers = seen[0].init.headers as Record<string, string>;
    expect(headers.authorization).toBe("Bearer door-token-value");
    expect(JSON.parse(seen[0].init.body as string)).toEqual(buildFeedPublishPayload(FEED));
  });

  test("a non-ok door answer throws naming only the HTTP status", async () => {
    const publisher = createFeedPublisher({
      baseUrl: "https://door.example",
      token: "door-token-value",
      fetchImpl: async () => new Response("token door-token-value rejected", { status: 403 }),
    });
    await expect(publisher.publish(FEED)).rejects.toThrow("feed-door publish failed (HTTP 403)");
  });
});

describe("createFeedPublisherGetter", () => {
  test("resolves the token by the vault name and builds a publisher", async () => {
    const names: string[] = [];
    const get = createFeedPublisherGetter(async (name) => {
      names.push(name);
      return "door-token-value";
    }, {});
    expect(await get()).not.toBeNull();
    expect(names).toEqual([FEED_DOOR_TOKEN_NAME]);
  });

  test("an unresolvable token is null (configuration), and is retried next call", async () => {
    let calls = 0;
    const get = createFeedPublisherGetter(async () => {
      calls += 1;
      return null;
    }, {});
    expect(await get()).toBeNull();
    expect(await get()).toBeNull();
    expect(calls).toBe(2);
  });
});
