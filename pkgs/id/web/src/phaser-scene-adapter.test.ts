import { describe, expect, it } from "vitest";
import {
  bindPhaserSceneToWorld,
  type IdWorldSessionBinding,
  type PhaserPointerLike,
  type PhaserSceneEventSource,
  type PhaserSceneLike,
} from "./phaser-scene-adapter";

type Listener = (...args: unknown[]) => void;

class FakeEventSource implements PhaserSceneEventSource {
  private readonly listeners = new Map<string, Set<Listener>>();

  on(event: string, listener: Listener): this {
    const listeners = this.listeners.get(event) ?? new Set<Listener>();
    listeners.add(listener);
    this.listeners.set(event, listeners);
    return this;
  }

  off(event: string, listener: Listener): this {
    this.listeners.get(event)?.delete(listener);
    return this;
  }

  emit(event: string, ...args: unknown[]): void {
    for (const listener of [...(this.listeners.get(event) ?? [])]) listener(...args);
  }

  queued(event: string, ...args: unknown[]): () => void {
    const listeners = [...(this.listeners.get(event) ?? [])];
    return () => {
      for (const listener of listeners) listener(...args);
    };
  }

  listenerCount(event: string): number {
    return this.listeners.get(event)?.size ?? 0;
  }
}

class FakeWorldHost implements IdWorldSessionBinding<string, { type: string; x: number; y: number }> {
  readonly registrations: string[] = [];
  readonly intents: Array<{ type: string; x: number; y: number }> = [];
  private readonly subscribers = new Set<(frame: string) => void>();

  subscribe(listener: (frame: string) => void): () => void {
    this.registrations.push("subscribe");
    this.subscribers.add(listener);
    return () => {
      this.registrations.push("unsubscribe");
      this.subscribers.delete(listener);
    };
  }

  sendIntent(intent: { type: string; x: number; y: number }): void {
    this.intents.push(intent);
  }

  get activeRegistrations(): number {
    return this.subscribers.size;
  }

  queued(frame: string): () => void {
    const subscribers = [...this.subscribers];
    return () => {
      for (const listener of subscribers) listener(frame);
    };
  }

  emit(frame: string): void {
    for (const listener of [...this.subscribers]) listener(frame);
  }
}

function fakeScene(): PhaserSceneLike & { events: FakeEventSource; input: FakeEventSource } {
  return { events: new FakeEventSource(), input: new FakeEventSource() };
}

describe("Phaser ID world scene adapter", () => {
  it("ignores pointerdown events with non-finite coordinates or button codes", () => {
    const scene = fakeScene();
    const host = new FakeWorldHost();
    const adapter = bindPhaserSceneToWorld({
      scene,
      session: host,
      pointerToIntent: (pointer: PhaserPointerLike) => ({
        type: "pointer_down",
        x: pointer.x,
        y: pointer.y,
      }),
    });

    scene.input.emit("pointerdown", { x: Number.NaN, y: 10, button: 0 });
    scene.input.emit("pointerdown", { x: 10, y: Number.POSITIVE_INFINITY, button: 0 });
    scene.input.emit("pointerdown", { x: 10, y: 10, button: Number.NaN });
    expect(host.intents).toEqual([]);

    scene.input.emit("pointerdown", { x: 12, y: 34, button: 0 });
    expect(host.intents).toEqual([{ type: "pointer_down", x: 12, y: 34 }]);
    adapter.destroy();
  });

  it("still detaches pointer listener and session subscription if button teardown throws", () => {
    const scene = fakeScene();
    const host = new FakeWorldHost();
    const button = document.createElement("button");
    button.removeEventListener = () => {
      throw new Error("button teardown failed");
    };
    const adapter = bindPhaserSceneToWorld({
      scene,
      session: host,
      pointerToIntent: (pointer: PhaserPointerLike) => ({
        type: "pointer_down",
        x: pointer.x,
        y: pointer.y,
      }),
      semanticControls: [{ button, toIntent: () => ({ type: "click", x: 0, y: 0 }) }],
    });

    expect(() => adapter.destroy()).toThrow("button teardown failed");
    expect(scene.input.listenerCount("pointerdown")).toBe(0);
    expect(host.activeRegistrations).toBe(0);
    expect(scene.events.listenerCount("start")).toBe(0);
    expect(scene.events.listenerCount("shutdown")).toBe(0);
    expect(scene.events.listenerCount("destroy")).toBe(0);
  });

  it("releases handlers on shutdown and leaves one handler and intent after restart", () => {
    const scene = fakeScene();
    const host = new FakeWorldHost();
    const adapter = bindPhaserSceneToWorld({
      scene,
      session: host,
      pointerToIntent: (pointer: PhaserPointerLike) => ({
        type: "pointer_down",
        x: pointer.x,
        y: pointer.y,
      }),
    });

    expect(scene.input.listenerCount("pointerdown")).toBe(1);
    expect(host.activeRegistrations).toBe(1);

    scene.events.emit("shutdown");
    expect(scene.input.listenerCount("pointerdown")).toBe(0);
    expect(host.activeRegistrations).toBe(0);

    scene.events.emit("start");
    expect(scene.input.listenerCount("pointerdown")).toBe(1);
    expect(host.activeRegistrations).toBe(1);
    scene.input.emit("pointerdown", { x: 14, y: 27, button: 0 });

    expect(host.intents).toEqual([{ type: "pointer_down", x: 14, y: 27 }]);
    expect(host.registrations).toEqual(["subscribe", "unsubscribe", "subscribe"]);

    scene.events.emit("destroy");
    expect(scene.input.listenerCount("pointerdown")).toBe(0);
    expect(host.activeRegistrations).toBe(0);
    adapter.destroy();
    expect(scene.events.listenerCount("start")).toBe(0);
    expect(scene.events.listenerCount("shutdown")).toBe(0);
    expect(scene.events.listenerCount("destroy")).toBe(0);
    scene.events.emit("start");
    expect(scene.input.listenerCount("pointerdown")).toBe(0);
    expect(host.activeRegistrations).toBe(0);
  });

  it("ignores old queued input and frames after restart without affecting a sibling scene", () => {
    const scene = fakeScene();
    const sibling = fakeScene();
    const host = new FakeWorldHost();
    const frames: string[] = [];
    const siblingFrames: string[] = [];
    const pointerToIntent = ({ x, y }: PhaserPointerLike) => ({ type: "pointer_down", x, y });
    const adapter = bindPhaserSceneToWorld({
      scene,
      session: host,
      pointerToIntent,
      onFrame: (frame) => frames.push(frame),
    });
    const other = bindPhaserSceneToWorld({
      scene: sibling,
      session: host,
      pointerToIntent,
      onFrame: (frame) => siblingFrames.push(frame),
    });

    const oldInput = scene.input.queued("pointerdown", { x: 1, y: 2, button: 0 });
    const oldFrame = host.queued("queued before restart");
    scene.events.emit("shutdown");
    expect(host.activeRegistrations).toBe(1);
    scene.events.emit("start");
    oldInput();
    oldFrame();
    host.emit("after restart");
    scene.input.emit("pointerdown", { x: 14, y: 27, button: 0 });

    expect(frames).toEqual(["after restart"]);
    expect(siblingFrames).toEqual(["queued before restart", "after restart"]);
    expect(host.intents).toEqual([{ type: "pointer_down", x: 14, y: 27 }]);
    adapter.destroy();
    expect(host.activeRegistrations).toBe(1);
    other.destroy();
    expect(host.activeRegistrations).toBe(0);
  });

  it("releases a subscription when the initial frame shuts down the scene synchronously", () => {
    const scene = fakeScene();
    const host = new FakeWorldHost();
    const adapter = bindPhaserSceneToWorld({
      scene,
      session: {
        sendIntent: (intent: { type: string; x: number; y: number }) => host.sendIntent(intent),
        subscribe: (listener: (frame: string) => void) => {
          const release = host.subscribe(listener);
          listener("initial");
          return release;
        },
      },
      pointerToIntent: () => ({ type: "unused", x: 0, y: 0 }),
      onFrame: () => scene.events.emit("shutdown"),
    });

    expect(host.activeRegistrations).toBe(0);
    expect(host.registrations).toEqual(["subscribe", "unsubscribe"]);
    expect(scene.input.listenerCount("pointerdown")).toBe(0);
    adapter.destroy();
  });

  it("removes scene listeners when initial subscription fails", () => {
    const scene = fakeScene();
    expect(() =>
      bindPhaserSceneToWorld({
        scene,
        session: {
          sendIntent: () => {},
          subscribe: () => {
            throw new Error("subscription unavailable");
          },
        },
        pointerToIntent: () => ({ type: "unused", x: 0, y: 0 }),
      }),
    ).toThrow("subscription unavailable");

    for (const event of ["start", "shutdown", "destroy"]) {
      expect(scene.events.listenerCount(event)).toBe(0);
    }
    expect(scene.input.listenerCount("pointerdown")).toBe(0);
  });

  it("sends one native button intent per activation and respects disabled and canceled clicks", () => {
    const scene = fakeScene();
    const host = new FakeWorldHost();
    const button = document.createElement("button");
    button.textContent = "Undo shape";
    const intent = { type: "undo", x: 0, y: 0 };
    const adapter = bindPhaserSceneToWorld({
      scene,
      session: host,
      pointerToIntent: () => ({ type: "unused", x: 0, y: 0 }),
      semanticControls: [{ button, toIntent: () => intent }],
    });
    button.click();
    expect(host.intents).toEqual([intent]);
    expect(button.textContent).toBe("Undo shape");

    button.disabled = true;
    button.dispatchEvent(new MouseEvent("click", { cancelable: true }));
    expect(host.intents).toEqual([intent]);
    button.disabled = false;
    const canceled = new MouseEvent("click", { cancelable: true });
    canceled.preventDefault();
    button.dispatchEvent(canceled);
    scene.events.emit("shutdown");
    button.click();
    expect(host.intents).toEqual([intent]);

    scene.events.emit("start");
    scene.events.emit("start");
    expect(button.dispatchEvent(new MouseEvent("click", { cancelable: true }))).toBe(false);
    expect(host.intents).toEqual([intent, intent]);
    adapter.destroy();
    button.click();
    expect(host.intents).toEqual([intent, intent]);
  });

  it("does not send when resolving a native button tears down the activation", () => {
    const scene = fakeScene();
    const host = new FakeWorldHost();
    const button = document.createElement("button");
    bindPhaserSceneToWorld({
      scene,
      session: host,
      pointerToIntent: () => ({ type: "unused", x: 0, y: 0 }),
      semanticControls: [
        {
          button,
          toIntent: () => {
            scene.events.emit("shutdown");
            return { type: "unused", x: 0, y: 0 };
          },
        },
      ],
    });
    expect(button.dispatchEvent(new MouseEvent("click", { cancelable: true }))).toBe(true);
    expect(host.intents).toEqual([]);
    expect(host.activeRegistrations).toBe(0);
  });

  it("rejects duplicate button bindings without installing listeners", () => {
    const scene = fakeScene();
    const host = new FakeWorldHost();
    const button = document.createElement("button");
    const control = { button, toIntent: () => null };
    expect(() =>
      bindPhaserSceneToWorld({
        scene,
        session: host,
        pointerToIntent: () => ({ type: "unused", x: 0, y: 0 }),
        semanticControls: [control, control],
      }),
    ).toThrow("only once");
    expect(host.activeRegistrations).toBe(0);
    expect(scene.events.listenerCount("start")).toBe(0);
  });

  it("forwards frames only while the scene is active", () => {
    const scene = fakeScene();
    const host = new FakeWorldHost();
    const frames: string[] = [];
    bindPhaserSceneToWorld({
      scene,
      session: host,
      pointerToIntent: () => ({ type: "unused", x: 0, y: 0 }),
      onFrame: (frame) => frames.push(frame),
    });

    host.emit("first");
    scene.events.emit("shutdown");
    host.emit("stale");

    expect(frames).toEqual(["first"]);
    expect(host.activeRegistrations).toBe(0);
  });
});
