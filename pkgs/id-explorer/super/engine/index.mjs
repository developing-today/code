// Public entrypoint for Super 2.5D Core Engine (M3a).
export * from "./coords.mjs";
export * from "./topology.mjs";
export * from "./physics.mjs";
export * from "./soccer-physics.mjs";
export * from "./camera.mjs";
export * from "./input.mjs";
export * from "./renderer.mjs";

import { dist2D } from "./coords.mjs";
import { createTopology, RECEPTION_SPAWN } from "./topology.mjs";
import { createAvatarState, stepAvatar, computeAlcoholEffects } from "./physics.mjs";
import { createBall, kickBall, stepSoccerWorld } from "./soccer-physics.mjs";
import { computeViewportScale, createCameraState, stepCamera, worldToScreen } from "./camera.mjs";
import { createInputController } from "./input.mjs";
import { createFrameScheduler, renderWorld } from "./renderer.mjs";

export function createSuperEngine(config = {}) {
  const topology = config.topology ?? createTopology(config.topologyState);
  let avatar = createAvatarState({
    id: config.avatarId ?? "local",
    x: RECEPTION_SPAWN.x,
    y: RECEPTION_SPAWN.y,
    z: RECEPTION_SPAWN.z,
    facing: RECEPTION_SPAWN.facing,
    ...config.avatar,
  });
  let balls = (
    config.balls ?? [
      createBall("ball-field-a", 40, 30, 0),
      createBall("ball-field-b", 55.5, 30, 0),
    ]
  ).map((b) => ({ ...b }));
  let entities = (config.entities ?? []).map((e) => ({ ...e }));

  let viewport = config.viewport ?? computeViewportScale(config.clientWidth ?? 1280, config.clientHeight ?? 720);
  let camera = createCameraState({
    viewW: viewport.viewW,
    viewH: viewport.viewH,
    room: avatar.room,
    ...config.camera,
  });
  // Initialize camera flush to starting focus
  camera = stepCamera(camera, avatar, viewport, topology, 0, { snap: true }).camState;

  const input = config.input ?? createInputController();
  const scheduler = config.scheduler ?? createFrameScheduler(config.schedulerOpts);
  const instanceId = config.instanceId ?? "super:official:v1";
  let tube = {
    statusBanner: null,
    offlineMaintenance: false,
    ...config.tube,
  };
  let localEffects = computeAlcoholEffects(avatar.drunkDegree, avatar.simTimeMs / 1000, Boolean(config.prefersReducedMotion));

  function step(dtSec = 1 / 60, ctx = {}) {
    const sampled = ctx.input ?? input.sample();
    const edges = ctx.input ? { jump: Boolean(ctx.input.jump), action: Boolean(ctx.input.action), kick: Boolean(ctx.input.kick) } : input.consumeEdges();

    const stepInput = {
      ...sampled,
      jump: Boolean(sampled.jump || edges.jump),
      action: Boolean(sampled.action || edges.action),
      kick: Boolean(sampled.kick || edges.kick),
    };

    const pRes = stepAvatar(avatar, stepInput, topology, dtSec, {
      ...ctx,
      prefersReducedMotion: Boolean(ctx.prefersReducedMotion ?? config.prefersReducedMotion),
    });
    avatar = pRes.avatar;
    localEffects = pRes.localEffects;
    const events = [...pRes.events];

    // Context action button interactions (e.g. soccer wall toggle / NE pull-down gate).
    if (edges.action) {
      const nearby = topology.getInteractables(avatar.x, avatar.y, 1.8);
      const target = nearby[0] ?? null;
      if (target) {
        if (target.id === "soccer_wall_button") {
          const cur = topology.getState().soccerWallRaised;
          topology.setGates({ soccerWallRaised: !cur });
          events.push({ type: "toggle_soccer_walls", raised: !cur });
        } else if (target.id === "ne_gate_button") {
          const cur = topology.getState().neGateClosed;
          topology.setGates({ neGateClosed: !cur });
          if (!cur) avatar = topology.nudgeOutOfClosedGates(avatar);
          events.push({ type: "toggle_ne_gate", closed: !cur });
        } else {
          events.push({ type: "interact", targetId: target.id, kind: target.kind, room: target.room });
        }
      }
    }

    // Kick nearest soccer ball in range when kick pressed.
    if (edges.kick) {
      let bestIdx = -1;
      let bestDist = Infinity;
      for (let i = 0; i < balls.length; i++) {
        const d = dist2D(avatar.x, avatar.y, balls[i].x, balls[i].y);
        if (d < bestDist) {
          bestDist = d;
          bestIdx = i;
        }
      }
      if (bestIdx >= 0) {
        const kRes = kickBall(balls[bestIdx], avatar, {
          loft: Boolean(ctx.loft ?? (stepInput.run || avatar.z > 0.08)),
        });
        if (kRes.kicked) {
          balls[bestIdx] = kRes.ball;
          events.push({ type: "kick", ballId: kRes.ball.id, loft: Boolean(ctx.loft ?? (stepInput.run || avatar.z > 0.08)) });
        }
      }
    }

    const sRes = stepSoccerWorld(balls, [avatar, ...entities], topology, dtSec);
    balls = sRes.balls;
    if (sRes.events.length) events.push(...sRes.events);

    const vp = ctx.viewport ?? viewport;
    const cRes = stepCamera(camera, avatar, vp, topology, dtSec * 1000, {
      prefersReducedMotion: Boolean(ctx.prefersReducedMotion ?? config.prefersReducedMotion),
      snap: Boolean(ctx.snapCamera),
    });
    camera = cRes.camState;

    return {
      avatar,
      balls,
      camera,
      events,
      localEffects,
    };
  }

  function render(ctx, customViewport = viewport, opts = {}) {
    return renderWorld(
      ctx,
      { avatar, balls, entities, topology, localEffects },
      customViewport,
      camera,
      { prefersReducedMotion: Boolean(opts.prefersReducedMotion ?? config.prefersReducedMotion), ...opts }
    );
  }

  function getSnapshot() {
    const screen = worldToScreen(camera, avatar.x, avatar.y, avatar.z);
    return {
      instanceId,
      room: avatar.room,
      avatar: {
        x: avatar.x,
        y: avatar.y,
        z: avatar.z,
        screenX: screen.screenX,
        screenY: screen.screenY,
        facing: avatar.facing,
        posture: avatar.posture,
        scaleClass: avatar.scaleClass,
        drunkDegree: avatar.drunkDegree,
        onChair: Boolean(avatar.onChairId),
        onTable: false,
      },
      camera: {
        x: camera.x,
        y: camera.y,
        viewW: camera.viewW,
        viewH: camera.viewH,
      },
      landmarks: topology.getLandmarks(),
      balls: balls.map((b) => ({
        id: b.id,
        x: b.x,
        y: b.y,
        z: b.z,
        vx: b.vx,
        vy: b.vy,
        vz: b.vz,
        room: b.room,
      })),
      entities: entities.map((e) => ({ ...e })),
      tube: {
        statusBanner: tube.statusBanner ?? null,
        offlineMaintenance: Boolean(tube.offlineMaintenance),
      },
    };
  }

  return {
    step,
    render,
    getSnapshot,
    getTopology: () => topology,
    getAvatar: () => ({ ...avatar }),
    setAvatar(patch) {
      avatar = createAvatarState({ ...avatar, ...patch });
      return avatar;
    },
    getBalls: () => balls.map((b) => ({ ...b })),
    setBalls(nextBalls) {
      balls = nextBalls.map((b) => ({ ...b }));
    },
    getEntities: () => entities.map((e) => ({ ...e })),
    setEntities(nextEntities) {
      entities = nextEntities.map((e) => ({ ...e }));
    },
    setViewport(nextViewport) {
      viewport = nextViewport;
    },
    getCamera: () => ({ ...camera }),
    getInput: () => input,
    getScheduler: () => scheduler,
    setTubeState(patch) {
      tube = { ...tube, ...patch };
    },
    installPublicDebugHook(targetWin) {
      if (targetWin && typeof targetWin === "object") {
        targetWin.__superPublicDebug = Object.freeze({ getSnapshot });
      }
    },
  };
}
