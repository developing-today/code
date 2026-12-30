import { afterEach, describe, expect, it, vi } from "vitest";
import { initHome, parseHomeFeed, recordRecentlyOpened, renderTagList } from "./home";

const validFeed = {
  scope: "public local",
  popularity_metric: "tag count",
  recent: [{ name: "notes.md", hash: "abc123", updated_at: 1_800_000_000, tag_count: 1, tags: ["topic:rust"] }],
  popular: [],
  recent_tags: [{ label: "topic:rust", subject: "notes.md", timestamp: 1_800_000_000_000_000, occurrences: 1 }],
  popular_tags: [{ label: "topic:rust", timestamp: 1_800_000_000_000_000, occurrences: 4 }],
};

function malformedFeeds(): unknown[] {
  const arrayFields = ["recent", "popular", "recent_tags", "popular_tags"] as const;
  const malformed: unknown[] = [null, [], "abc", {}];

  for (const field of arrayFields) {
    const { [field]: _omitted, ...withoutArray } = validFeed;
    malformed.push(withoutArray);
    for (const invalid of [null, {}, "items"]) {
      malformed.push({ ...validFeed, [field]: invalid });
    }

    const isDocumentList = field === "recent" || field === "popular";
    const validItem = isDocumentList ? validFeed.recent[0] : validFeed.popular_tags[0];
    const wrongTypedItem = isDocumentList
      ? { ...validFeed.recent[0], name: null }
      : { ...validFeed.popular_tags[0], label: null };
    malformed.push(
      { ...validFeed, [field]: [null] },
      { ...validFeed, [field]: [wrongTypedItem] },
      { ...validFeed, [field]: [validItem, null] },
    );
  }

  malformed.push(
    { ...validFeed, recent: [{ ...validFeed.recent[0], updated_at: "now" }] },
    { ...validFeed, recent: [{ ...validFeed.recent[0], tag_count: "1" }] },
    { ...validFeed, recent: [{ ...validFeed.recent[0], tags: [1] }] },
    { ...validFeed, recent_tags: [{ ...validFeed.recent_tags[0], subject: 1 }] },
    { ...validFeed, recent_tags: [{ ...validFeed.recent_tags[0], timestamp: "now" }] },
    { ...validFeed, popular_tags: [{ ...validFeed.popular_tags[0], occurrences: null }] },
    { ...validFeed, scope: null },
    { ...validFeed, popularity_metric: 1 },
  );

  return malformed;
}

afterEach(() => {
  document.body.innerHTML = "";
  initHome();
  vi.unstubAllGlobals();
  localStorage.removeItem("id_recently_opened_v1:anonymous");
});

describe("recently opened documents", () => {
  it("shows the ten newest existing files and skips deleted history entries", async () => {
    const history = Array.from({ length: 12 }, (_, index) => ({
      name: `doc-${12 - index}.md`,
      openedAt: 12 - index,
    }));
    localStorage.setItem("id_recently_opened_v1:anonymous", JSON.stringify(history));
    const deleted = new Set(["doc-12.md", "doc-9.md"]);

    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: string | URL | Request) => {
        const url = new URL(
          typeof input === "string" ? input : input instanceof URL ? input.href : input.url,
          "http://localhost",
        );
        if (url.pathname === "/api/home/feed") {
          return { ok: true, json: async () => validFeed } as Response;
        }
        if (url.pathname === "/api/files") {
          const name = url.searchParams.get("search") ?? "";
          const rows = deleted.has(name)
            ? "<p>No files match your search.</p>"
            : `<ul><li class="file-item" data-name="${name}"></li></ul>`;
          return { ok: true, text: async () => rows } as Response;
        }
        throw new Error(`unexpected request: ${url.pathname}`);
      }),
    );
    document.body.innerHTML = `
      <section data-home-app>
        <ol data-home-recent></ol><ol data-home-popular></ol>
        <ol data-home-recent-tags></ol><ol data-home-popular-tags></ol>
        <p data-home-updated></p>
      </section>`;

    initHome();
    await new Promise((resolve) => setTimeout(resolve, 20));

    const list = document.querySelector<HTMLOListElement>("[data-home-opened] ol");
    expect(list).not.toBeNull();
    expect(Array.from(list!.querySelectorAll("a"), (link) => link.textContent)).toEqual([
      "doc-11.md",
      "doc-10.md",
      "doc-8.md",
      "doc-7.md",
      "doc-6.md",
      "doc-5.md",
      "doc-4.md",
      "doc-3.md",
      "doc-2.md",
      "doc-1.md",
    ]);
  });
});

describe("recordRecentlyOpened (#26264)", () => {
  it("records opens newest-first, de-duplicated by name", () => {
    recordRecentlyOpened("a.md", 100);
    recordRecentlyOpened("b.md", 200);
    recordRecentlyOpened("a.md", 300);
    expect(JSON.parse(localStorage.getItem("id_recently_opened_v1:anonymous") ?? "[]")).toEqual([
      { name: "a.md", openedAt: 300 },
      { name: "b.md", openedAt: 200 },
    ]);
  });

  it("ignores empty names and non-finite timestamps", () => {
    recordRecentlyOpened("", 100);
    recordRecentlyOpened("a.md", Number.NaN);
    expect(localStorage.getItem("id_recently_opened_v1:anonymous")).toBeNull();
  });
});

describe("home tag feeds", () => {
  it("renders untrusted tag labels as text rather than HTML", () => {
    const list = document.createElement("ol");
    const label = '<img src=x onerror="alert(1)">';

    renderTagList(list, [{ label, subject: "notes.md", timestamp: 1_800_000_000_000_000, occurrences: 1 }]);

    expect(list.querySelector("img")).toBeNull();
    expect(list.querySelector("a")?.textContent).toBe(label);
    expect(list.textContent).toContain("notes.md");
  });

  it("shows occurrence counts for popular global tags", () => {
    const list = document.createElement("ol");
    renderTagList(list, [{ label: "topic:rust", timestamp: 1_800_000_000_000_000, occurrences: 4 }]);

    expect(list.textContent).toContain("topic:rust");
    expect(list.textContent).toContain("4 documents");
  });

  it("does not replace a tag list when an item has the wrong shape", () => {
    const list = document.createElement("ol");
    renderTagList(list, [{ label: "keep", timestamp: 1_800_000_000_000_000, occurrences: 2 }]);
    const previousMarkup = list.innerHTML;
    const malformedInputs: unknown[] = [null, {}, "abc", [null], [{ label: "new" }, null]];

    for (const input of malformedInputs) {
      renderTagList(list, input as Parameters<typeof renderTagList>[1]);
      expect(list.innerHTML).toBe(previousMarkup);
    }
  });
});

describe("home feed validation (#7811)", () => {
  it("accepts a well-formed feed with an omitted optional subject", () => {
    expect(parseHomeFeed(validFeed)).toEqual(validFeed);
  });

  it("rejects malformed feed bodies, arrays, and item fields", () => {
    for (const feed of malformedFeeds()) {
      expect(parseHomeFeed(feed)).toBeNull();
    }
  });

  it("keeps the last rendered lists and shows a clean message for every malformed response", async () => {
    const visibility = Object.getOwnPropertyDescriptor(document, "visibilityState");
    Object.defineProperty(document, "visibilityState", { configurable: true, value: "visible" });

    try {
      for (const malformedFeed of malformedFeeds()) {
        document.body.innerHTML = `
          <section data-home-app>
            <ol data-home-recent><li>last recent</li></ol>
            <ol data-home-popular><li>last popular</li></ol>
            <ol data-home-recent-tags><li>last recent tag</li></ol>
            <ol data-home-popular-tags><li>last popular tag</li></ol>
            <p data-home-updated>Previously updated.</p>
          </section>`;
        const lists = Array.from(document.querySelectorAll("[data-home-app] ol"));
        const previousMarkup = lists.map((list) => list.innerHTML);
        vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, json: async () => malformedFeed }));

        initHome();
        await new Promise((resolve) => setTimeout(resolve, 0));

        expect(lists.map((list) => list.innerHTML)).toEqual(previousMarkup);
        expect(document.querySelector("[data-home-updated]")?.textContent).toBe("Feed is temporarily unavailable.");
      }
    } finally {
      if (visibility) Object.defineProperty(document, "visibilityState", visibility);
      else Reflect.deleteProperty(document, "visibilityState");
    }
  });

  it("times out hung /api/home/feed and /api/files requests without retrying", async () => {
    vi.useFakeTimers();
    const visibility = Object.getOwnPropertyDescriptor(document, "visibilityState");
    Object.defineProperty(document, "visibilityState", { configurable: true, value: "visible" });
    localStorage.setItem("id_recently_opened_v1:anonymous", JSON.stringify([{ name: "hung.md", openedAt: 1 }]));
    const fetchMock = vi.fn(
      (_input: RequestInfo | URL, init?: RequestInit) =>
        new Promise<Response>((_resolve, reject) => {
          init?.signal?.addEventListener("abort", () => reject(new DOMException("aborted", "AbortError")));
        }),
    );
    vi.stubGlobal("fetch", fetchMock);
    try {
      document.body.innerHTML = `
        <section data-home-app>
          <ol data-home-recent></ol><ol data-home-popular></ol>
          <ol data-home-recent-tags></ol><ol data-home-popular-tags></ol>
          <p data-home-updated></p>
        </section>`;
      initHome();
      await vi.advanceTimersByTimeAsync(10_000);
      expect(fetchMock).toHaveBeenCalledTimes(2);
      const urls = fetchMock.mock.calls.map((call) => String(call[0]));
      expect(urls.some((url) => url.startsWith("/api/files?search="))).toBe(true);
      expect(urls).toContain("/api/home/feed");
      expect(document.querySelector("[data-home-updated]")?.textContent).toBe("Feed request timed out.");
      expect(document.querySelector("[data-home-opened]")).toBeNull();
    } finally {
      vi.useRealTimers();
      if (visibility) Object.defineProperty(document, "visibilityState", visibility);
      else Reflect.deleteProperty(document, "visibilityState");
    }
  });
});
