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

/** A native button owned by one scene; its label and keyboard activation stay native. */
export interface PhaserSemanticControl<Intent> {
  button: HTMLButtonElement;
  toIntent(): Intent | null;
}

export interface PhaserSceneAdapterOptions<Frame, Intent> {
  scene: PhaserSceneLike;
  session: IdWorldSessionBinding<Frame, Intent>;
  pointerToIntent(pointer: PhaserPointerLike): Intent;
  semanticControls?: readonly PhaserSemanticControl<Intent>[];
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
  const controls = [...(options.semanticControls ?? [])];
  if (new Set(controls.map(({ button }) => button)).size !== controls.length) {
    throw new Error("A semantic button may be bound only once per scene");
  }

  type Activation = {
    handlePointer: (...args: unknown[]) => void;
    unsubscribe: (() => void) | null;
    buttons: Array<{ button: HTMLButtonElement; handleClick: (event: MouseEvent) => void }>;
  };
  let current: Activation | null = null;
  let destroyed = false;

  const handleShutdown = (): void => {
    const activation = current;
    if (!activation) return;
    // Invalidate this activation before releasing callbacks: a queued callback
    // may arrive after the next start, and must not act on behalf of that scene.
    current = null;
    try {
      for (const { button, handleClick } of activation.buttons) {
        button.removeEventListener("click", handleClick);
      }
    } finally {
      try {
        scene.input.off("pointerdown", activation.handlePointer);
      } finally {
        activation.unsubscribe?.();
      }
    }
  };
  const handleStart = (): void => {
    if (current || destroyed) return;
    const activation: Activation = {
      unsubscribe: null,
      buttons: [],
      handlePointer: (...args: unknown[]) => {
        if (current !== activation) return;
        const pointer = args[0] as PhaserPointerLike | undefined;
        if (
          !pointer ||
          !Number.isFinite(pointer.x) ||
          !Number.isFinite(pointer.y) ||
          !Number.isFinite(pointer.button)
        ) {
          return;
        }
        const intent = pointerToIntent(pointer);
        if (current === activation) session.sendIntent(intent);
      },
    };
    activation.buttons = controls.map(({ button, toIntent }) => ({
      button,
      handleClick: (event) => {
        if (current !== activation || button.disabled || event.defaultPrevented) return;
        const intent = toIntent();
        if (intent !== null && current === activation) {
          event.preventDefault();
          session.sendIntent(intent);
        }
      },
    }));
    current = activation;
    try {
      scene.input.on("pointerdown", activation.handlePointer);
      for (const { button, handleClick } of activation.buttons) {
        button.addEventListener("click", handleClick);
      }
      const release = session.subscribe((frame) => {
        if (current === activation) onFrame?.(frame);
      });
      // A session is allowed to send its current frame synchronously. Handling
      // that frame can shut down or destroy the scene before subscribe returns.
      if (current === activation) activation.unsubscribe = release;
      else release();
    } catch (error) {
      if (current === activation) handleShutdown();
      throw error;
    }
  };
  const handleDestroy = (): void => {
    if (destroyed) return;
    destroyed = true;
    try {
      handleShutdown();
    } finally {
      try {
        scene.events.off("start", handleStart);
      } finally {
        try {
          scene.events.off("shutdown", handleShutdown);
        } finally {
          scene.events.off("destroy", handleDestroy);
        }
      }
    }
  };

  scene.events.on("start", handleStart);
  scene.events.on("shutdown", handleShutdown);
  scene.events.on("destroy", handleDestroy);
  try {
    handleStart();
  } catch (error) {
    handleDestroy();
    throw error;
  }

  return {
    destroy: handleDestroy,
  };
}
