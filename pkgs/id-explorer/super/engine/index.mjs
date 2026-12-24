// Public entrypoint for Super 2.5D Core Engine (M3a).
export * from "./coords.mjs";
export * from "./topology.mjs";
export * from "./physics.mjs";
export * from "./soccer-physics.mjs";
export * from "./camera.mjs";
export * from "./input.mjs";
export * from "./renderer.mjs";

import { dist2D } from "./coords.mjs";
import { createTopology, RECEPTION_SPAWN, roomAt } from "./topology.mjs";
import { createAvatarState, stepAvatar, computeAlcoholEffects, avatarRadius } from "./physics.mjs";
import { createBall, kickBall, stepSoccerWorld } from "./soccer-physics.mjs";
import { computeViewportScale, createCameraState, stepCamera, worldToScreen } from "./camera.mjs";
import { createInputController } from "./input.mjs";
import { createFrameScheduler, renderWorld } from "./renderer.mjs";

export function createSuperEngine(config = {}) {
  const cfg = config && typeof config === "object" ? config : {};
  const topology = cfg.topology ?? createTopology(cfg.topologyState);
  let avatar = createAvatarState({
    id: cfg.avatarId ?? "local",
    x: RECEPTION_SPAWN.x,
    y: RECEPTION_SPAWN.y,
    z: RECEPTION_SPAWN.z,
    facing: RECEPTION_SPAWN.facing,
    ...(cfg.avatar && typeof cfg.avatar === "object" ? cfg.avatar : {}),
  });
  let balls = (
    Array.isArray(cfg.balls)
      ? cfg.balls
      : [
          createBall("ball-field-a", 40, 30, 0),
          createBall("ball-field-b", 55.5, 30, 0),
        ]
  ).map((b, i) => createBall(b?.id ?? `ball-${i + 1}`, b?.x, b?.y, b?.z, b));
  let entities = (Array.isArray(cfg.entities) ? cfg.entities : []).map((e) => ({ ...e }));

  let viewport = cfg.viewport ?? computeViewportScale(cfg.clientWidth ?? 1280, cfg.clientHeight ?? 720);
  let camera = createCameraState({
    viewW: viewport.viewW,
    viewH: viewport.viewH,
    room: avatar.room,
    ...(cfg.camera && typeof cfg.camera === "object" ? cfg.camera : {}),
  });
  // Initialize camera flush to starting focus
  camera = stepCamera(camera, avatar, viewport, topology, 0, { snap: true }).camState;

  const input = cfg.input ?? createInputController();
  const scheduler = cfg.scheduler ?? createFrameScheduler(cfg.schedulerOpts);
  const instanceId = cfg.instanceId ?? "super:official:v1";
  let tube = {
    statusBanner: null,
    offlineMaintenance: false,
    ...(cfg.tube && typeof cfg.tube === "object" ? cfg.tube : {}),
  };
  let localEffects = computeAlcoholEffects(avatar.drunkDegree, avatar.simTimeMs / 1000, Boolean(cfg.prefersReducedMotion));

  const soloActor = [avatar];
  const stepInput = { moveX: 0, moveY: 0, run: false, jump: false, action: false, kick: false };
  const physCtx = { nowMs: undefined, seed: undefined, prefersReducedMotion: Boolean(cfg.prefersReducedMotion) };
  const camOpts = { prefersReducedMotion: Boolean(cfg.prefersReducedMotion), snap: false };

  function step(dtSec = 1 / 60, ctx = {}) {
    const safeCtx = ctx && typeof ctx === "object" ? ctx : {};
    const sampled = safeCtx.input ?? input.sample();
    const hasCtxInput = Boolean(safeCtx.input);
    const edges = hasCtxInput
      ? null
      : input.consumeEdges();

    stepInput.moveX = sampled.moveX ?? 0;
    stepInput.moveY = sampled.moveY ?? 0;
    stepInput.run = Boolean(sampled.run);
    stepInput.jump = hasCtxInput ? Boolean(sampled.jump) : Boolean(sampled.jump || edges.jump);
    stepInput.action = hasCtxInput ? Boolean(sampled.action) : Boolean(sampled.action || edges.action);
    stepInput.kick = hasCtxInput ? Boolean(sampled.kick) : Boolean(sampled.kick || edges.kick);

    const reduced = Boolean(safeCtx.prefersReducedMotion ?? cfg.prefersReducedMotion);
    physCtx.nowMs = safeCtx.nowMs;
    physCtx.seed = safeCtx.seed;
    physCtx.prefersReducedMotion = reduced;

    const pRes = stepAvatar(avatar, stepInput, topology, dtSec, physCtx);
    avatar = pRes.avatar;
    localEffects = pRes.localEffects;
    const events = pRes.events;

    // Context action button interactions (e.g. soccer wall toggle / NE pull-down gate).
    const actionEdge = hasCtxInput ? stepInput.action : edges.action;
    const kickEdge = hasCtxInput ? stepInput.kick : edges.kick;
    if (actionEdge) {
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
          if (!cur) avatar = topology.nudgeOutOfClosedGates(avatar, avatarRadius(avatar.scaleClass));
          events.push({ type: "toggle_ne_gate", closed: !cur });
        } else {
          events.push({ type: "interact", targetId: target.id, kind: target.kind, room: target.room });
        }
      }
    }

    // Kick nearest soccer ball in range when kick pressed.
    if (kickEdge) {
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
        const loft = Boolean(safeCtx.loft ?? (stepInput.run || avatar.z > 0.08));
        const kRes = kickBall(balls[bestIdx], avatar, { loft });
        if (kRes.kicked) {
          balls[bestIdx] = kRes.ball;
          events.push({ type: "kick", ballId: kRes.ball.id, loft });
        }
      }
    }

    let actorList;
    if (entities.length === 0) {
      soloActor[0] = avatar;
      actorList = soloActor;
    } else {
      actorList = [avatar, ...entities];
    }
    const sRes = stepSoccerWorld(balls, actorList, topology, dtSec);
    balls = sRes.balls;
    if (sRes.events.length) {
      for (let i = 0; i < sRes.events.length; i++) events.push(sRes.events[i]);
    }

    const vp = safeCtx.viewport ?? viewport;
    camOpts.prefersReducedMotion = reduced;
    camOpts.snap = Boolean(safeCtx.snapCamera);
    const cRes = stepCamera(camera, avatar, vp, topology, dtSec * 1000, camOpts);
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
    const safeOpts = opts && typeof opts === "object" ? opts : {};
    return renderWorld(
      ctx,
      { avatar, balls, entities, topology, localEffects },
      customViewport,
      camera,
      { prefersReducedMotion: Boolean(safeOpts.prefersReducedMotion ?? cfg.prefersReducedMotion), ...safeOpts }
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
    setAvatar(patch = {}) {
      const safePatch = patch && typeof patch === "object" ? patch : {};
      const next = createAvatarState({ ...avatar, ...safePatch });
      if (safePatch.room === undefined) {
        next.room = roomAt(next.x, next.y) ?? next.room;
      }
      avatar = next;
      return avatar;
    },
    getBalls: () => balls.map((b) => ({ ...b })),
    setBalls(nextBalls = []) {
      const list = Array.isArray(nextBalls) ? nextBalls : [];
      balls = list.map((b, i) => createBall(b?.id ?? `ball-${i + 1}`, b?.x, b?.y, b?.z, b));
    },
    getEntities: () => entities.map((e) => ({ ...e })),
    setEntities(nextEntities = []) {
      entities = (Array.isArray(nextEntities) ? nextEntities : []).map((e) => ({ ...e }));
    },
    setViewport(nextViewport) {
      viewport = nextViewport;
    },
    getCamera: () => ({ ...camera }),
    getInput: () => input,
    getScheduler: () => scheduler,
    setTubeState(patch = {}) {
      if (patch && typeof patch === "object") {
        tube = { ...tube, ...patch };
      }
    },
    installPublicDebugHook(targetWin) {
      if (targetWin && typeof targetWin === "object") {
        targetWin.__superPublicDebug = Object.freeze({ getSnapshot });
      }
    },
  };
}
