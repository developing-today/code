/** The Phaser scene lifecycle and input surfaces used by the ID adapter. */
export interface PhaserSceneEventSource {
  on(event: string, listener: (...args: unknown[]) => void): unknown;
  off(event: string, listener: (...args: unknown[]) => void): unknown;
}

/** The scene surface needed by the browser-world binding. */
export interface PhaserSceneLike {
  events: PhaserSceneEventSource;
  input: PhaserSceneEventSource;
}

/** A pointer event reduced to the coordinates and button the app needs. */
export interface PhaserPointerLike {
  x: number;
  y: number;
  button: number;
}

/** The small session port a scene binding needs from an ID world client. */
export interface IdWorldSessionBinding<Frame, Intent> {
  subscribe(listener: (frame: Frame) => void): () => void;
  sendIntent(intent: Intent): void;
}

export interface PhaserSceneAdapterOptions<Frame, Intent> {
  scene: PhaserSceneLike;
  session: IdWorldSessionBinding<Frame, Intent>;
  pointerToIntent(pointer: PhaserPointerLike): Intent;
  onFrame?(frame: Frame): void;
}

/**
 * Bind scene-owned input and world-session subscriptions to Phaser's
 * start/shutdown/destroy lifecycle.
 */
export function bindPhaserSceneToWorld<Frame, Intent>(
  options: PhaserSceneAdapterOptions<Frame, Intent>,
): { destroy(): void } {
  const { scene, session, pointerToIntent, onFrame } = options;
  let active = false;
  let destroyed = false;
  let unsubscribe: (() => void) | null = null;

  const handlePointer = (...args: unknown[]): void => {
    if (!active || destroyed) return;
    const pointer = args[0] as PhaserPointerLike | undefined;
    if (pointer) session.sendIntent(pointerToIntent(pointer));
  };
  const handleFrame = (frame: Frame): void => {
    if (active && !destroyed) onFrame?.(frame);
  };
  const handleStart = (): void => {
    if (active || destroyed) return;
    active = true;
    scene.input.on("pointerdown", handlePointer);
    try {
      unsubscribe = session.subscribe(handleFrame);
    } catch (error) {
      active = false;
      scene.input.off("pointerdown", handlePointer);
      throw error;
    }
  };
  const handleShutdown = (): void => {
    if (!active) return;
    active = false;
    scene.input.off("pointerdown", handlePointer);
    const release = unsubscribe;
    unsubscribe = null;
    release?.();
  };
  const handleDestroy = (): void => {
    if (destroyed) return;
    handleShutdown();
    destroyed = true;
    scene.events.off("start", handleStart);
    scene.events.off("shutdown", handleShutdown);
    scene.events.off("destroy", handleDestroy);
  };

  scene.events.on("start", handleStart);
  scene.events.on("shutdown", handleShutdown);
  scene.events.on("destroy", handleDestroy);
  handleStart();

  return {
    destroy: handleDestroy,
  };
}
