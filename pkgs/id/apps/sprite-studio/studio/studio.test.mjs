import test from 'node:test';
import assert from 'node:assert/strict';

function makeClassList() {
  const set = new Set();
  return {
    add(...c) { for (const x of c) set.add(x); },
    remove(...c) { for (const x of c) set.delete(x); },
    toggle(c, force) {
      if (force === undefined) {
        if (set.has(c)) { set.delete(c); return false; }
        set.add(c); return true;
      }
      if (force) set.add(c); else set.delete(c);
      return Boolean(force);
    },
    contains(c) { return set.has(c); },
  };
}

function makeElement(tag = 'div', id = '') {
  const listeners = new Map();
  let rect = { left: 0, top: 0, width: 240, height: 240 };
  let lastImageData = null;
  let putCount = 0;
  let clickCount = 0;
  const el = {
    id,
    tagName: tag.toUpperCase(),
    textContent: '',
    value: '',
    title: '',
    hidden: false,
    disabled: false,
    open: false,
    width: 24,
    height: 24,
    checked: false,
    placeholder: '',
    dataset: {},
    style: {},
    children: [],
    options: [],
    files: [],
    classList: makeClassList(),
    attributes: new Map(),
    setAttribute(k, v) { this.attributes.set(k, String(v)); },
    getAttribute(k) { return this.attributes.get(k) ?? null; },
    hasAttribute(k) { return this.attributes.has(k); },
    removeAttribute(k) { this.attributes.delete(k); },
    append(...nodes) { this.children.push(...nodes); },
    replaceChildren(...nodes) { this.children = [...nodes]; },
    add(opt) { this.options.push(opt); if (!this.value) this.value = opt.value; },
    close() { this.open = false; this.onclose?.(); },
    showModal() { this.open = true; },
    focus() {},
    scrollIntoView() {},
    closest() { return makeElement('details'); },
    querySelector() { return makeElement('p'); },
    querySelectorAll() { return this.children; },
    getBoundingClientRect() { return rect; },
    _setRect(r) { rect = r; },
    _getLastImageData() { return lastImageData; },
    _getPutCount() { return putCount; },
    _resetPutCount() { putCount = 0; },
    _getClickCount() { return clickCount; },
    _resetClickCount() { clickCount = 0; },
    click() {
      if (this.disabled) return;
      clickCount++;
      this.onclick?.({ target: this, preventDefault() {} });
    },
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, []);
      listeners.get(type).push(fn);
    },
    removeEventListener(type, fn) {
      const list = listeners.get(type);
      if (list) listeners.set(type, list.filter(f => f !== fn));
    },
    dispatch(type, ev) {
      for (const fn of listeners.get(type) || []) fn(ev);
    },
    getContext() {
      return {
        clearRect() {},
        fillRect() {},
        drawImage() {},
        putImageData(img) {
          lastImageData = img;
          putCount++;
        },
        imageSmoothingEnabled: false,
      };
    },
  };
  return el;
}

const byId = new Map();
const docListeners = new Map();
let openDialog = false;

function getEl(id) {
  if (!byId.has(id)) {
    const tag = id === 'draw' || id === 'mark' || id === 'mini' || id === 'preview' ? 'canvas'
      : id === 'theme' || id === 'effect' || id === 'group' || id === 'slot' || id === 'swap' || id === 'packFilter' || id === 'filterBy' ? 'select'
        : 'div';
    byId.set(id, makeElement(tag, id));
  }
  return byId.get(id);
}

globalThis.Option = class Option {
  constructor(text = '', value = text) {
    this.text = text;
    this.value = value;
  }
};
globalThis.ImageData = class ImageData {
  constructor(data, width, height) {
    if (typeof data === 'number') {
      this.width = data;
      this.height = width;
      this.data = new Uint8ClampedArray(data * width * 4);
    } else {
      this.data = data;
      this.width = width;
      this.height = height;
    }
  }
};
globalThis.location = new URL('http://localhost/studio/index.html');
globalThis.history = { replaceState() {} };
globalThis.innerWidth = 1024;
globalThis.scrollY = 0;
let rafCb = null;
globalThis.requestAnimationFrame = fn => { rafCb = fn; return 1; };
globalThis.cancelAnimationFrame = () => {};
globalThis.confirm = () => true;
globalThis.localStorage = { getItem() { return null; }, setItem() {}, removeItem() {} };
globalThis.sessionStorage = { getItem() { return null; }, setItem() {}, removeItem() {} };
globalThis.fetch = async () => { throw new Error('offline test stub'); };
globalThis.indexedDB = {
  open() {
    const req = { onerror: null };
    queueMicrotask(() => req.onerror?.());
    return req;
  },
};
const winListeners = new Map();
globalThis.window = globalThis;
globalThis.addEventListener = (type, fn) => {
  if (!winListeners.has(type)) winListeners.set(type, new Set());
  winListeners.get(type).add(fn);
};
globalThis.removeEventListener = (type, fn) => {
  winListeners.get(type)?.delete(fn);
};
function dispatchWin(type, ev) {
  for (const fn of [...(winListeners.get(type) || [])]) fn(ev);
}
const toolButtons = ['Pen', 'Erase', 'Fill', 'Pick'].map(name => {
  const btn = makeElement('button');
  btn.dataset.tool = name;
  btn.textContent = name;
  return btn;
});

globalThis.document = {
  body: makeElement('body'),
  getElementById: getEl,
  createElement: tag => makeElement(tag),
  querySelector(sel) {
    if (sel === 'dialog[open]') return openDialog ? makeElement('dialog') : null;
    return null;
  },
  querySelectorAll(sel) {
    if (sel === '[data-tool]') return toolButtons;
    return [];
  },
  addEventListener(type, fn) {
    if (!docListeners.has(type)) docListeners.set(type, []);
    docListeners.get(type).push(fn);
  },
  dispatch(type, ev) {
    for (const fn of docListeners.get(type) || []) fn(ev);
  },
};

await import('./studio.mjs');

function dispatchKey(opts) {
  let prevented = false;
  const ev = {
    key: '',
    ctrlKey: false,
    metaKey: false,
    shiftKey: false,
    target: { tagName: 'BODY' },
    preventDefault() { prevented = true; },
    ...opts,
  };
  document.dispatch('keydown', ev);
  return prevented;
}

function selectBrush(name) {
  const btn = toolButtons.find(c => c.dataset.tool === name);
  assert.ok(btn, `brush button ${name} exists`);
  btn.click();
}

test('oracle: zero-dim or non-finite canvas rect in point() safely no-ops across Pen, Erase, Fill, Pick and move', () => {
  const draw = getEl('draw');
  const xy = getEl('xy');
  xy.textContent = '0, 0';
  const badRects = [
    { left: 0, top: 0, width: 0, height: 0 },
    { left: 0, top: 0, width: 0, height: 240 },
    { left: 0, top: 0, width: 240, height: 0 },
    { left: 0, top: 0, width: Number.NaN, height: 240 },
  ];
  for (const brush of ['Pen', 'Erase', 'Fill', 'Pick']) {
    selectBrush(brush);
    for (const rect of badRects) {
      draw._setRect(rect);
      draw._resetPutCount();
      let prevented = false;
      draw.onpointerdown({
        isPrimary: true, button: 0, pointerId: 1, clientX: 10, clientY: 10,
        preventDefault() { prevented = true; },
      });
      draw.onpointermove({ isPrimary: true, pointerId: 1, clientX: 20, clientY: 20 });
      assert.equal(prevented, false, `zero-dim ${brush} should not preventDefault`);
      assert.equal(draw._getPutCount(), 0, `zero-dim ${brush} should not paint`);
      assert.ok(!xy.textContent.includes('NaN'), `xy must never show NaN (got ${xy.textContent})`);
    }
  }
  draw._setRect({ left: 0, top: 0, width: 240, height: 240 });
  selectBrush('Pen');
});

test('oracle: throwing setPointerCapture with pointerup/pointercancel finishes strokes without sticking drag', () => {
  const draw = getEl('draw');
  draw._setRect({ left: 0, top: 0, width: 240, height: 240 });
  selectBrush('Pen');
  draw.setPointerCapture = () => {
    throw Object.assign(new Error('No active pointer'), { name: 'InvalidStateError' });
  };

  // Stroke 1: pointerdown -> pointermove -> pointerup (no lostpointercapture fired)
  draw._resetPutCount();
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 10, clientX: 5, clientY: 5, preventDefault() {} });
  draw.onpointermove({ isPrimary: true, pointerId: 10, clientX: 45, clientY: 5 });
  assert.ok(draw._getPutCount() >= 2, 'stroke 1 should paint pixels despite throwing setPointerCapture');
  draw.onpointerup({ isPrimary: true, pointerId: 10 });
  assert.equal(getEl('status').textContent, 'Editing');

  // Stroke 2 immediately after: pointerdown -> pointermove -> pointercancel (proves drag was not stuck)
  draw._resetPutCount();
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 11, clientX: 15, clientY: 25, preventDefault() {} });
  draw.onpointermove({ isPrimary: true, pointerId: 11, clientX: 55, clientY: 25 });
  assert.ok(draw._getPutCount() >= 2, 'stroke 2 should start cleanly after pointerup');
  draw.onpointercancel({ isPrimary: true, pointerId: 11 });
  assert.equal(getEl('status').textContent, 'Editing');

  // Stroke 3 immediately after pointercancel succeeds too
  draw._resetPutCount();
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 12, clientX: 25, clientY: 45, preventDefault() {} });
  assert.ok(draw._getPutCount() >= 1, 'stroke 3 should start cleanly after pointercancel');
  draw.onpointerup({ isPrimary: true, pointerId: 12 });
});

test('oracle: secondary pointers do not abort primary stroke and pointerup+lostpointercapture refreshes once', () => {
  const draw = getEl('draw');
  const status = getEl('status');
  draw._setRect({ left: 0, top: 0, width: 240, height: 240 });
  selectBrush('Pen');
  let captured = new Set();
  draw.setPointerCapture = id => captured.add(id);
  draw.hasPointerCapture = id => captured.has(id);
  draw.releasePointerCapture = id => {
    captured.delete(id);
    // Simulate browser firing synchronous lostpointercapture during releasePointerCapture.
    draw.onlostpointercapture({ pointerId: id });
  };

  let editingCount = 0;
  let statusText = '';
  Object.defineProperty(status, 'textContent', {
    configurable: true,
    get() { return statusText; },
    set(v) { statusText = v; if (v === 'Editing') editingCount++; },
  });

  draw._resetPutCount();
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 1, clientX: 10, clientY: 10, preventDefault() {} });
  // Secondary finger events must not end or disturb primary drag.
  draw.onpointerdown({ isPrimary: false, button: 0, pointerId: 2, clientX: 200, clientY: 200, preventDefault() {} });
  draw.onpointermove({ isPrimary: false, pointerId: 2, clientX: 210, clientY: 210 });
  draw.onpointerup({ isPrimary: false, pointerId: 2 });
  draw.onpointercancel({ isPrimary: false, pointerId: 2 });
  draw.onlostpointercapture({ isPrimary: false, pointerId: 2 });
  assert.equal(editingCount, 0, 'secondary pointer must not terminate primary stroke');

  // Primary continues drawing, then finishes via pointerup + lostpointercapture.
  const beforeMovePuts = draw._getPutCount();
  draw.onpointermove({ isPrimary: true, pointerId: 1, clientX: 40, clientY: 10 });
  assert.ok(draw._getPutCount() > beforeMovePuts, 'primary drag must still be active after secondary pointer events');
  draw.onpointerup({ isPrimary: true, pointerId: 1 });
  draw.onlostpointercapture({ isPrimary: true, pointerId: 1 });
  assert.equal(editingCount, 1, 'refresh/Editing must run exactly once per stroke');

  // Restore plain property
  delete status.textContent;
  status.textContent = statusText;
});

test('oracle: keyboard shortcuts ignore TEXTAREA/INPUT/SELECT/isContentEditable/null targets and fire on BODY', () => {
  const undo = getEl('undo');
  const redo = getEl('redo');
  const play = getEl('play');
  undo._resetClickCount();
  redo._resetClickCount();
  play._resetClickCount();

  for (const target of [
    { tagName: 'TEXTAREA' },
    { tagName: 'textarea' },
    { tagName: 'INPUT' },
    { tagName: 'SELECT' },
    { tagName: 'DIV', isContentEditable: true },
  ]) {
    assert.equal(dispatchKey({ key: 'z', ctrlKey: true, target }), false);
    assert.equal(dispatchKey({ key: 'z', ctrlKey: true, shiftKey: true, target }), false);
    assert.equal(dispatchKey({ key: 'y', ctrlKey: true, target }), false);
    assert.equal(dispatchKey({ key: ' ', target }), false);
  }
  assert.equal(undo._getClickCount(), 0);
  assert.equal(redo._getClickCount(), 0);
  assert.equal(play._getClickCount(), 0);

  // Space on BUTTON is ignored, while null/empty target does not throw.
  assert.equal(dispatchKey({ key: ' ', target: { tagName: 'BUTTON' } }), false);
  assert.equal(play._getClickCount(), 0);
  assert.doesNotThrow(() => dispatchKey({ key: 'a', target: null }));
  assert.doesNotThrow(() => dispatchKey({ key: 'a', target: {} }));

  // Normal non-editable target triggers undo, redo, and play (with real disabled-button semantics).
  assert.equal(dispatchKey({ key: 'z', ctrlKey: true, target: { tagName: 'BODY' } }), true);
  assert.equal(dispatchKey({ key: 'z', ctrlKey: true, target: { tagName: 'BODY' } }), true);
  assert.equal(undo._getClickCount(), 2);
  assert.equal(redo.disabled, false);
  assert.equal(dispatchKey({ key: 'z', metaKey: true, shiftKey: true, target: { tagName: 'BODY' } }), true);
  assert.equal(dispatchKey({ key: 'y', ctrlKey: true, target: { tagName: 'BODY' } }), true);
  assert.equal(redo._getClickCount(), 2);
  assert.equal(redo.disabled, true);
  // Once redo is disabled (after stack empty), Ctrl+Y must not click a disabled button.
  assert.equal(dispatchKey({ key: 'y', ctrlKey: true, target: { tagName: 'BODY' } }), true);
  assert.equal(redo._getClickCount(), 2);
  assert.equal(dispatchKey({ key: ' ', target: { tagName: 'BODY' } }), true);
  assert.equal(play._getClickCount(), 1);
  // Stop playback so subsequent tests start paused.
  assert.equal(dispatchKey({ key: ' ', target: { tagName: 'BODY' } }), true);
});

test('oracle: throwing or missing setPointerCapture installs window pointerup/pointercancel fallback so off-canvas release never freezes touch drawing', () => {
  const draw = getEl('draw');
  draw._setRect({ left: 0, top: 0, width: 240, height: 240 });
  selectBrush('Pen');

  // (a) Throwing setPointerCapture + off-canvas window pointerup & pointercancel releases drag cleanly.
  draw.setPointerCapture = () => {
    throw Object.assign(new Error('No active pointer'), { name: 'InvalidStateError' });
  };
  draw.hasPointerCapture = () => false;

  draw._resetPutCount();
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 30, clientX: 10, clientY: 10, preventDefault() {} });
  draw.onpointermove({ isPrimary: true, pointerId: 30, clientX: 40, clientY: 10 });
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 1, 'window pointerup fallback must register when setPointerCapture throws');
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 1, 'window pointercancel fallback must register when setPointerCapture throws');
  // Unrelated pointer release on window must not terminate active drag.
  dispatchWin('pointerup', { isPrimary: false, pointerId: 99 });
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 1, 'unrelated window pointerup must not end active drag');
  // Off-canvas release for active pointerId 30 ends drag and removes both window listeners.
  dispatchWin('pointerup', { isPrimary: true, pointerId: 30 });
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 0, 'window pointerup fallback must be removed after endDrag');
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 0, 'window pointercancel fallback must be removed after endDrag');

  // Subsequent touch stroke (new incrementing pointerId: 31) paints normally and ends on window pointercancel.
  draw._resetPutCount();
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 31, clientX: 100, clientY: 100, preventDefault() {} });
  assert.ok(draw._getPutCount() >= 1, 'subsequent touch stroke (pointerId: 31) must paint after off-canvas window pointerup');
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 1);
  dispatchWin('pointercancel', { isPrimary: true, pointerId: 31 });
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 0, 'window pointerup fallback must be removed after pointercancel');
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 0, 'window pointercancel fallback must be removed after pointercancel');

  // (b) Missing (undefined) setPointerCapture + off-canvas window pointerup releases drag cleanly.
  delete draw.setPointerCapture;
  delete draw.hasPointerCapture;
  draw._resetPutCount();
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 40, clientX: 20, clientY: 20, preventDefault() {} });
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 1, 'window pointerup fallback must register when setPointerCapture is undefined');
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 1, 'window pointercancel fallback must register when setPointerCapture is undefined');
  dispatchWin('pointerup', { isPrimary: true, pointerId: 40 });
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 0, 'window pointerup fallback must be removed after missing-capture release');
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 0, 'window pointercancel fallback must be removed after missing-capture release');

  // Subsequent touch stroke (pointerId: 41) paints normally.
  draw._resetPutCount();
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 41, clientX: 60, clientY: 60, preventDefault() {} });
  assert.ok(draw._getPutCount() >= 1, 'subsequent stroke (pointerId: 41) must paint after missing-capture off-canvas release');

  // (c) Switching sprites mid-drag aborts active drag and removes window fallback listeners.
  const gridButtons = getEl('grid').children;
  if (gridButtons.length > 0) {
    gridButtons[0].click();
    assert.equal(winListeners.get('pointerup')?.size ?? 0, 0, 'select() mid-drag must clean up window pointerup fallback');
    assert.equal(winListeners.get('pointercancel')?.size ?? 0, 0, 'select() mid-drag must clean up window pointercancel fallback');
    draw._resetPutCount();
    draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 42, clientX: 80, clientY: 80, preventDefault() {} });
    assert.ok(draw._getPutCount() >= 1, 'drawing after mid-drag select() must work cleanly');
    dispatchWin('pointerup', { isPrimary: true, pointerId: 42 });
  } else {
    dispatchWin('pointerup', { isPrimary: true, pointerId: 41 });
  }
});

test('oracle: F20 zoom controls scale stage width cleanly and pixel-cursor D-pad moves and paints with Undo/Redo parity', async () => {
  const stage = getEl('stage');
  const zoomIn = getEl('zoomIn');
  const zoomOut = getEl('zoomOut');
  const zoomLevel = getEl('zoomLevel');
  const cursorToggle = getEl('cursorToggle');
  const pixelPad = getEl('pixelPad');
  const cursorRight = getEl('cursorRight');
  const cursorDown = getEl('cursorDown');
  const cursorAct = getEl('cursorAct');
  const xy = getEl('xy');
  const undo = getEl('undo');
  const draw = getEl('draw');

  assert.equal(zoomLevel.textContent, '100%');
  await zoomIn.onclick();
  assert.equal(zoomLevel.textContent, '150%');
  assert.match(stage.style.width, /\* 1\.5\)$/);
  await zoomOut.onclick();
  assert.equal(zoomLevel.textContent, '100%');
  assert.doesNotMatch(stage.style.width, /\* 1\.5\)$/);

  selectBrush('Erase');
  assert.equal(cursorAct.textContent, 'Erase');
  selectBrush('Pen');
  assert.equal(cursorAct.textContent, 'Paint');

  await cursorToggle.onclick();
  assert.equal(pixelPad.hidden, false);
  const startXy = xy.textContent;
  await cursorRight.onclick();
  await cursorDown.onclick();
  assert.notEqual(xy.textContent, startXy, 'D-pad movement must update pixel cursor coordinates');

  draw._resetPutCount();
  await cursorAct.onclick();
  assert.ok(draw._getPutCount() >= 1, 'cursorAct Paint must draw onto canvas');
  assert.equal(undo.disabled, false, 'cursorAct Paint must record an undo checkpoint');
  await undo.onclick();
});

test('oracle: window blur, pagehide, and document visibilitychange(hidden) end active stroke, clear fallback listeners, and unblock subsequent painting', () => {
  const draw = getEl('draw');
  draw._setRect({ left: 0, top: 0, width: 240, height: 240 });
  selectBrush('Pen');
  draw.setPointerCapture = () => {
    throw Object.assign(new Error('No active pointer'), { name: 'InvalidStateError' });
  };
  draw.hasPointerCapture = () => false;

  // 1. window blur ends active drag and cleans up window fallback listeners
  draw._resetPutCount();
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 60, clientX: 10, clientY: 10, preventDefault() {} });
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 1);
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 1);
  dispatchWin('blur', {});
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 0, 'blur must remove window pointerup fallback');
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 0, 'blur must remove window pointercancel fallback');
  assert.equal(getEl('status').textContent, 'Editing');

  // Subsequent stroke paints normally after blur
  draw._resetPutCount();
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 61, clientX: 30, clientY: 30, preventDefault() {} });
  assert.ok(draw._getPutCount() >= 1, 'stroke after blur must paint normally');

  // 2. visibilitychange with hidden=false must NOT abort active stroke
  document.hidden = false;
  document.dispatch('visibilitychange', {});
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 1, 'visibilitychange while visible must keep active stroke');

  // 3. visibilitychange with hidden=true ends active drag and cleans up fallback listeners
  document.hidden = true;
  document.dispatch('visibilitychange', {});
  document.hidden = false;
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 0, 'visibilitychange(hidden) must remove pointerup fallback');
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 0, 'visibilitychange(hidden) must remove pointercancel fallback');

  // Subsequent stroke paints normally after visibilitychange(hidden)
  draw._resetPutCount();
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 62, clientX: 50, clientY: 50, preventDefault() {} });
  assert.ok(draw._getPutCount() >= 1, 'stroke after visibilitychange(hidden) must paint normally');

  // 4. window pagehide ends active drag and cleans up fallback listeners
  dispatchWin('pagehide', {});
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 0, 'pagehide must remove pointerup fallback');
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 0, 'pagehide must remove pointercancel fallback');

  draw._resetPutCount();
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 63, clientX: 70, clientY: 70, preventDefault() {} });
  assert.ok(draw._getPutCount() >= 1, 'stroke after pagehide must paint normally');
  dispatchWin('pointerup', { isPrimary: true, pointerId: 63 });
});

test('oracle: Ctrl+Z (restore) and Clear (edit) mid-drag abort active drag, remove window fallbacks, and prevent subsequent pointermove corruption', async () => {
  const draw = getEl('draw');
  const clearBtn = getEl('clear');
  draw._setRect({ left: 0, top: 0, width: 240, height: 240 });
  selectBrush('Pen');
  draw.setPointerCapture = () => {
    throw Object.assign(new Error('No active pointer'), { name: 'InvalidStateError' });
  };
  draw.hasPointerCapture = () => false;

  // Start from a clean canvas state
  await clearBtn.onclick();
  const blankSnapshot = new Uint8ClampedArray(draw._getLastImageData().data);

  // 1. Ctrl+Z (undo / restore) mid-drag aborts drag, removes window fallbacks, and blocks subsequent pointermove
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 70, clientX: 5, clientY: 5, preventDefault() {} });
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 1, 'pointerdown attaches pointerup fallback');
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 1, 'pointerdown attaches pointercancel fallback');

  assert.equal(dispatchKey({ key: 'z', ctrlKey: true, target: { tagName: 'BODY' } }), true);
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 0, 'Ctrl+Z mid-drag must remove window pointerup fallback');
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 0, 'Ctrl+Z mid-drag must remove window pointercancel fallback');
  assert.deepEqual(new Uint8ClampedArray(draw._getLastImageData().data), blankSnapshot, 'Ctrl+Z mid-drag must restore pre-stroke pixels');

  draw._resetPutCount();
  draw.onpointermove({ isPrimary: true, pointerId: 70, clientX: 60, clientY: 60 });
  assert.equal(draw._getPutCount(), 0, 'subsequent pointermove after mid-drag Ctrl+Z must not paint onto restored canvas');
  assert.deepEqual(new Uint8ClampedArray(draw._getLastImageData().data), blankSnapshot, 'restored canvas pixels must remain uncorrupted');

  // 2. Clear (edit) mid-drag aborts drag, removes window fallbacks, and blocks subsequent pointermove
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 71, clientX: 15, clientY: 15, preventDefault() {} });
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 1);
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 1);

  await clearBtn.onclick();
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 0, 'Clear (edit) mid-drag must remove window pointerup fallback');
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 0, 'Clear (edit) mid-drag must remove window pointercancel fallback');
  const clearedSnapshot = new Uint8ClampedArray(draw._getLastImageData().data);

  draw._resetPutCount();
  draw.onpointermove({ isPrimary: true, pointerId: 71, clientX: 80, clientY: 80 });
  assert.equal(draw._getPutCount(), 0, 'subsequent pointermove after mid-drag Clear must not paint onto cleared canvas');
  assert.deepEqual(new Uint8ClampedArray(draw._getLastImageData().data), clearedSnapshot);

  // 3. New stroke right after works cleanly
  draw._resetPutCount();
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 72, clientX: 25, clientY: 25, preventDefault() {} });
  assert.ok(draw._getPutCount() >= 1, 'new stroke after mid-drag abort must paint normally');
  dispatchWin('pointerup', { isPrimary: true, pointerId: 72 });
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 0);
});

test('oracle: checkpoint() immediately syncs undo/redo disabled state so Ctrl+Z mid-drag works on first stroke of fresh sprite and after undoing to empty', async () => {
  const draw = getEl('draw');
  const undo = getEl('undo');
  const redo = getEl('redo');
  const newBtn = getEl('new');
  draw._setRect({ left: 0, top: 0, width: 240, height: 240 });
  selectBrush('Pen');
  draw.setPointerCapture = () => {
    throw Object.assign(new Error('No active pointer'), { name: 'InvalidStateError' });
  };
  draw.hasPointerCapture = () => false;

  // (a) Fresh blank sprite: before = [], after = [], undo.disabled = true, redo.disabled = true
  await newBtn.onclick();
  assert.equal(undo.disabled, true, 'fresh sprite starts with undo disabled');
  assert.equal(redo.disabled, true, 'fresh sprite starts with redo disabled');
  const initialBlank = new Uint8ClampedArray(draw._getLastImageData().data);

  // Stroke 1 begins -> checkpoint() must immediately enable undo mid-drag
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 80, clientX: 15, clientY: 15, preventDefault() {} });
  assert.equal(undo.disabled, false, 'checkpoint() on first stroke must immediately enable undo button mid-drag');
  assert.equal(redo.disabled, true, 'redo must remain disabled on first stroke');
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 1);
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 1);
  assert.notDeepEqual(new Uint8ClampedArray(draw._getLastImageData().data), initialBlank, 'first stroke painted a pixel');

  // Ctrl+Z mid-drag via spec-compliant disabled-respecting click() restores blank canvas & aborts drag
  assert.equal(dispatchKey({ key: 'z', ctrlKey: true, target: { tagName: 'BODY' } }), true);
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 0, 'Ctrl+Z mid-drag on first stroke must remove window pointerup fallback');
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 0, 'Ctrl+Z mid-drag on first stroke must remove window pointercancel fallback');
  assert.deepEqual(new Uint8ClampedArray(draw._getLastImageData().data), initialBlank, 'Ctrl+Z mid-drag on first stroke must restore initial blank canvas');
  assert.equal(undo.disabled, true, 'after undoing first stroke back to empty, undo is disabled');
  assert.equal(redo.disabled, false, 'after undoing first stroke, redo is enabled');

  // Subsequent pointermove from aborted stroke 1 must not corrupt canvas
  draw._resetPutCount();
  draw.onpointermove({ isPrimary: true, pointerId: 80, clientX: 90, clientY: 90 });
  assert.equal(draw._getPutCount(), 0, 'subsequent pointermove after first-stroke Ctrl+Z must not paint');
  assert.deepEqual(new Uint8ClampedArray(draw._getLastImageData().data), initialBlank);

  // (b) After undoing back to empty (undo.disabled === true, redo.disabled === false):
  // Starting Stroke 2 must immediately flip undo.disabled = false AND redo.disabled = true
  redo._resetClickCount();
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 81, clientX: 35, clientY: 35, preventDefault() {} });
  assert.equal(undo.disabled, false, 'checkpoint() on Stroke 2 after undo-to-empty must immediately enable undo');
  assert.equal(redo.disabled, true, 'checkpoint() on Stroke 2 must immediately disable redo once after=[]');
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 1);
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 1);

  // Ctrl+Y mid-drag must be a no-op since redo is disabled
  assert.equal(dispatchKey({ key: 'y', ctrlKey: true, target: { tagName: 'BODY' } }), true);
  assert.equal(redo._getClickCount(), 0, 'disabled redo button must ignore Ctrl+Y mid-drag');
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 1, 'ignored Ctrl+Y must not disturb active stroke');

  // Ctrl+Z mid-drag on Stroke 2 restores blank canvas and aborts drag cleanly
  assert.equal(dispatchKey({ key: 'z', ctrlKey: true, target: { tagName: 'BODY' } }), true);
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 0, 'Ctrl+Z mid-drag on Stroke 2 must remove window pointerup fallback');
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 0, 'Ctrl+Z mid-drag on Stroke 2 must remove window pointercancel fallback');
  assert.deepEqual(new Uint8ClampedArray(draw._getLastImageData().data), initialBlank, 'Ctrl+Z mid-drag on Stroke 2 must restore blank canvas');

  draw._resetPutCount();
  draw.onpointermove({ isPrimary: true, pointerId: 81, clientX: 120, clientY: 120 });
  assert.equal(draw._getPutCount(), 0, 'subsequent pointermove after Stroke 2 Ctrl+Z must not paint');
  assert.deepEqual(new Uint8ClampedArray(draw._getLastImageData().data), initialBlank);
});

test('oracle: Space (Play), filmstrip frame-switch, and tool switch mid-drag end drag cleanly and prevent painting onto animating or switched frames', async () => {
  const draw = getEl('draw');
  const newBtn = getEl('new');
  const blankBtn = getEl('blank');
  const playBtn = getEl('play');
  const pos = getEl('pos');
  const film = getEl('film');
  draw._setRect({ left: 0, top: 0, width: 240, height: 240 });
  selectBrush('Pen');
  draw.setPointerCapture = () => {
    throw Object.assign(new Error('No active pointer'), { name: 'InvalidStateError' });
  };
  draw.hasPointerCapture = () => false;

  // Build a 2-frame blank sprite and return to frame 1 (index 0)
  await newBtn.onclick();
  await blankBtn.onclick();
  assert.equal(pos.textContent, '2 / 2');
  const frame2Blank = new Uint8ClampedArray(draw._getLastImageData().data);
  film.children[0].click();
  assert.equal(pos.textContent, '1 / 2');

  // (a) Space (Play) pressed mid-drag on frame 1
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 90, clientX: 15, clientY: 15, preventDefault() {} });
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 1);
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 1);
  const frame1AfterStroke = new Uint8ClampedArray(draw._getLastImageData().data);

  assert.equal(dispatchKey({ key: ' ', target: { tagName: 'BODY' } }), true);
  assert.equal(playBtn.textContent, 'Ⅱ Pause', 'Space mid-drag must start playback');
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 0, 'Space (Play) mid-drag must detach window pointerup fallback');
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 0, 'Space (Play) mid-drag must detach window pointercancel fallback');

  // Advance animation clock so playback moves from frame 1 / 2 to frame 2 / 2
  assert.equal(typeof rafCb, 'function', 'animate rAF callback must be registered');
  rafCb(performance.now() + 150);
  assert.equal(pos.textContent, '2 / 2', 'playback must advance to frame 2');

  // Stale pointermove from the ended drag must NOT paint onto animating frame 2
  draw._resetPutCount();
  draw.onpointermove({ isPrimary: true, pointerId: 90, clientX: 100, clientY: 100 });
  assert.equal(draw._getPutCount(), 0, 'pointermove while playing must not paint onto animating frame');
  assert.deepEqual(new Uint8ClampedArray(draw._getLastImageData().data), frame2Blank, 'frame 2 pixels must remain untouched during playback');

  // Stop playback and return to frame 1; verify frame 1 kept its committed stroke
  assert.equal(dispatchKey({ key: ' ', target: { tagName: 'BODY' } }), true);
  assert.equal(playBtn.textContent, '▶ Play');
  film.children[0].click();
  assert.equal(pos.textContent, '1 / 2');
  assert.deepEqual(new Uint8ClampedArray(draw._getLastImageData().data), frame1AfterStroke, 'frame 1 must preserve stroke committed before Space');

  // (b) Filmstrip frame-switch mid-drag from frame 1 to frame 2
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 91, clientX: 45, clientY: 45, preventDefault() {} });
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 1);
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 1);
  const frame1AfterSecondStroke = new Uint8ClampedArray(draw._getLastImageData().data);

  film.children[1].click();
  assert.equal(pos.textContent, '2 / 2', 'filmstrip click mid-drag must switch to frame 2');
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 0, 'filmstrip click mid-drag must detach window pointerup fallback');
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 0, 'filmstrip click mid-drag must detach window pointercancel fallback');

  draw._resetPutCount();
  draw.onpointermove({ isPrimary: true, pointerId: 91, clientX: 130, clientY: 130 });
  assert.equal(draw._getPutCount(), 0, 'pointermove after filmstrip switch must not paint onto frame 2');
  assert.deepEqual(new Uint8ClampedArray(draw._getLastImageData().data), frame2Blank, 'frame 2 must remain uncorrupted after filmstrip switch');

  // Verify frame 1 kept the stroke painted right before switching frames
  film.children[0].click();
  assert.deepEqual(new Uint8ClampedArray(draw._getLastImageData().data), frame1AfterSecondStroke, 'frame 1 must preserve stroke committed before filmstrip switch');

  // (c) Tool switch mid-drag ends drag cleanly and prevents subsequent pointermove painting with new tool
  draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 92, clientX: 75, clientY: 75, preventDefault() {} });
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 1);
  selectBrush('Erase');
  assert.equal(winListeners.get('pointerup')?.size ?? 0, 0, 'tool switch mid-drag must detach window pointerup fallback');
  assert.equal(winListeners.get('pointercancel')?.size ?? 0, 0, 'tool switch mid-drag must detach window pointercancel fallback');
  draw._resetPutCount();
  draw.onpointermove({ isPrimary: true, pointerId: 92, clientX: 15, clientY: 15 });
  assert.equal(draw._getPutCount(), 0, 'pointermove after mid-drag tool switch must not erase');
  selectBrush('Pen');
});

test('oracle: select() calls endDrag() before confirm() and non-numeric #ms input restores finite duration without NaN', () => {
  const draw = getEl('draw');
  const msInput = getEl('ms');
  const grid = getEl('grid');
  draw._setRect({ left: 0, top: 0, width: 240, height: 240 });
  selectBrush('Pen');

  // 1. Non-numeric #ms restores finite value instead of poisoning sprite.frames[frame].ms with NaN
  const beforeMs = Number(msInput.value);
  assert.ok(Number.isFinite(beforeMs) && beforeMs >= 20);
  msInput.value = 'abc';
  msInput.onchange();
  assert.equal(Number(msInput.value), beforeMs, 'non-numeric #ms must restore previous finite ms');

  // 2. Active drag + select() when confirm() returns false must still end drag cleanly
  const prevConfirm = globalThis.confirm;
  let confirmCalls = 0;
  globalThis.confirm = () => { confirmCalls++; return false; };
  try {
    draw.onpointerdown({ isPrimary: true, button: 0, pointerId: 95, clientX: 20, clientY: 20, preventDefault() {} });
    const other = grid.children.find(b => !b.classList.contains('active'));
    if (other) other.onclick();
    assert.ok(confirmCalls >= 1, 'select() should prompt confirm() when dirty');
    assert.equal(winListeners.get('pointerup')?.size ?? 0, 0, 'endDrag() must run before confirm()');
    draw._resetPutCount();
    draw.onpointermove({ isPrimary: true, pointerId: 95, clientX: 180, clientY: 180 });
    assert.equal(draw._getPutCount(), 0, 'pointermove after cancelled select() must not paint');
  } finally {
    globalThis.confirm = prevConfirm;
  }
});




