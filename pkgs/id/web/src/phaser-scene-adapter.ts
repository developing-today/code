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
  const handlePointer = (...args: unknown[]): void => {
    const pointer = args[0] as PhaserPointerLike | undefined;
    if (pointer) session.sendIntent(pointerToIntent(pointer));
  };
  const handleFrame = (frame: Frame): void => onFrame?.(frame);
  const handleStart = (): void => {
    scene.input.on("pointerdown", handlePointer);
    session.subscribe(handleFrame);
  };
  const handleShutdown = (): void => {};
  const handleDestroy = (): void => {};

  scene.events.on("start", handleStart);
  scene.events.on("shutdown", handleShutdown);
  scene.events.on("destroy", handleDestroy);
  handleStart();

  return {
    destroy: handleDestroy,
  };
}
