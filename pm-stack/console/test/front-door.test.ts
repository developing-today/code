// M1 front-door paths.
//
// Oracle: the existing dashboard redirect in aggregator/src/server.ts —
// /projects lands on the Program pool section and preserves its supported
// pool filters.
import { expect, test } from "bun:test";
import { route, type Io } from "../edge/src/entry.ts";

function io(calls: { state: number } = { state: 0 }): Io {
  return {
    state: async () => {
      calls.state++;
      return new Response("state response");
    },
    asset: async () => new Response("asset"),
    host: async () => new Response("host response"),
    act: async () => new Response("action response"),
    publicHost: "pm.security.cab",
    version: "test-version",
    deployedAt: null,
    later: () => {},
    now: () => Date.parse("2026-12-05T00:00:00Z"),
  };
}

test("the front door redirects /projects to the Program pool and preserves supported filters", async () => {
  const response = await route(
    new Request(
      "https://pm.security.cab/projects?area=lab-cluster&status=in_progress&kind=project&view=grid&viewer=compact&vf.owner=drew&drop=ignored",
    ),
    io(),
  );

  expect(response.status).toBe(302);
  expect(response.headers.get("Location")).toBe(
    "/program?area=lab-cluster&status=in_progress&kind=project&view=grid&viewer=compact&vf.owner=drew#projects-pool",
  );
});

test("an unfiltered /projects request redirects directly to the pool section", async () => {
  const response = await route(new Request("https://pm.security.cab/projects"), io());

  expect(response.status).toBe(302);
  expect(response.headers.get("Location")).toBe("/program#projects-pool");
});

test("a write to /projects remains on the existing request path", async () => {
  const calls = { state: 0 };
  const response = await route(new Request("https://pm.security.cab/projects", { method: "POST" }), io(calls));

  expect(response.status).toBe(200);
  expect(calls.state).toBe(1);
});

test("workers.dev does not expose the /projects front-door redirect", async () => {
  const calls = { state: 0 };
  const response = await route(new Request("https://pm-console-edge.developing-today.workers.dev/projects"), io(calls));

  expect(response.status).toBe(200);
  expect(calls.state).toBe(1);
});

test("/pages renders the target route manifest at the front door", async () => {
  const calls = { state: 0 };
  const response = await route(new Request("https://pm.security.cab/pages"), io(calls));

  expect(response.status).toBe(200);
  expect(calls.state).toBe(0);
  expect(response.headers.get("Content-Type") ?? "").toContain("text/html");
  const page = await response.text();
  expect(page).toContain("Target route manifest");
  expect(page).toContain("/decisions/&lt;set&gt;");
  expect(page).toContain("/health");
  expect(page).toContain("/projects");
  expect(page).toContain("Tunnel-tier");
});

test("workers.dev does not expose the /pages target manifest", async () => {
  const calls = { state: 0 };
  const response = await route(new Request("https://pm-console-edge.developing-today.workers.dev/pages"), io(calls));

  expect(response.status).toBe(200);
  expect(calls.state).toBe(1);
});

test("an unknown browser page gets the front-door 404 with app chrome and serving tier", async () => {
  const calls = { state: 0 };
  const response = await route(
    new Request("https://pm.security.cab/no-such-surface", { headers: { accept: "text/html" } }),
    io(calls),
  );

  expect(response.status).toBe(404);
  expect(response.headers.get("Content-Type") ?? "").toContain("text/html");
  expect(calls.state).toBe(0);
  const page = await response.text();
  expect(page).toContain("404");
  expect(page).toContain("Serving tier:");
  expect(page).toContain("<strong>Hosted front door</strong>");
  expect(page).toContain('href="/pages"');
  expect(page).toContain('href="/health"');
});

test("known target pages and API requests keep their existing routing", async () => {
  const known = { state: 0 };
  expect(
    (
      await route(
        new Request("https://pm.security.cab/board", { headers: { accept: "text/html" } }),
        io(known),
      )
    ).status,
  ).toBe(200);
  expect(known.state).toBe(1);

  const api = { state: 0 };
  expect(
    (
      await route(
        new Request("https://pm.security.cab/api/not-a-page", { headers: { accept: "text/html" } }),
        io(api),
      )
    ).status,
  ).toBe(200);
  expect(api.state).toBe(1);
});

test("workers.dev does not serve the front-door 404", async () => {
  const calls = { state: 0 };
  const response = await route(
    new Request("https://pm-console-edge.developing-today.workers.dev/no-such-surface", {
      headers: { accept: "text/html" },
    }),
    io(calls),
  );

  expect(response.status).toBe(200);
  expect(calls.state).toBe(1);
});

test("a declared hosted read goes to its hosted service and recovers a visible fall", async () => {
  const calls = { state: 0, hosted: 0, host: 0, failed: 0, recovered: 0 };
  const dependencies = {
    ...io(calls),
    routes: async () => ({ board: { tier: "hosted" as const, degraded: true, fellAt: 123 } }),
    hosted: async () => {
      calls.hosted++;
      return new Response("hosted board");
    },
    host: async () => {
      calls.host++;
      return new Response("tunnel board");
    },
    recordReadFailure: async () => {
      calls.failed++;
    },
    recordHostedSuccess: async () => {
      calls.recovered++;
    },
  } as unknown as Io;
  const response = await route(
    new Request("https://pm.security.cab/board", { headers: { accept: "text/html" } }),
    dependencies,
  );

  expect(response.status).toBe(200);
  expect(await response.text()).toBe("hosted board");
  expect(calls).toMatchObject({ state: 0, hosted: 1, host: 0, failed: 0, recovered: 1 });
});

test("a failed hosted GET falls to the tunnel and records the fall", async () => {
  const calls = { state: 0, hosted: 0, host: 0, failed: 0 };
  const dependencies = {
    ...io(calls),
    routes: async () => ({ board: { tier: "hosted" as const, degraded: false, fellAt: null } }),
    hosted: async () => {
      calls.hosted++;
      return new Response("hosted unavailable", { status: 503 });
    },
    host: async () => {
      calls.host++;
      return new Response("real tunnel board");
    },
    recordReadFailure: async (surface: string, method: string, at: number) => {
      expect([surface, method, at]).toEqual(["board", "GET", 1_765_000_000_000]);
      calls.failed++;
    },
  } as unknown as Io;
  const response = await route(
    new Request("https://pm.security.cab/board", { headers: { accept: "text/html" } }),
    { ...dependencies, now: () => 1_765_000_000_000 } as unknown as Io,
  );

  expect(response.status).toBe(200);
  expect(await response.text()).toBe("real tunnel board");
  expect(calls).toMatchObject({ state: 0, hosted: 1, host: 1, failed: 1 });
});

test("a failed hosted write is an error and never falls to the tunnel", async () => {
  const calls = { state: 0, hosted: 0, host: 0, failed: 0 };
  const dependencies = {
    ...io(calls),
    routes: async () => ({ board: { tier: "hosted" as const, degraded: false, fellAt: null } }),
    hosted: async () => {
      calls.hosted++;
      return null;
    },
    host: async () => {
      calls.host++;
      return new Response("must not be written to tunnel");
    },
    recordReadFailure: async () => {
      calls.failed++;
    },
  } as unknown as Io;
  const response = await route(
    new Request("https://pm.security.cab/board", { method: "POST", body: "answer" }),
    dependencies,
  );

  expect(response.status).toBe(503);
  expect(calls).toMatchObject({ state: 0, hosted: 1, host: 0, failed: 0 });
});

test("a surface with no route state keeps its existing path", async () => {
  const calls = { state: 0, hosted: 0 };
  const dependencies = {
    ...io(calls),
    routes: async () => ({}),
    hosted: async () => {
      calls.hosted++;
      return new Response("must not invent a hosted route");
    },
  } as unknown as Io;
  const response = await route(
    new Request("https://pm.security.cab/board", { headers: { accept: "text/html" } }),
    dependencies,
  );

  expect(response.status).toBe(200);
  expect(await response.text()).toBe("state response");
  expect(calls).toEqual({ state: 1, hosted: 0 });
});
