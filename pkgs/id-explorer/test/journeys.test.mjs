// Usage: node --test test/journeys.test.mjs
import assert from "node:assert/strict";
import test from "node:test";
import { journeySites, journeyReport } from "../realms/journeys.mjs";

const make = (world = 1, day = 0) => ({world, day, sites: []});
const shift = (n, delta) => (n + delta + 4096) % 4096;
const hall = (point, id, signal = 0, guild = 0) => ({
  x:point.x, y:point.y, id, guild, signal, signalUntil:12,
});

test("oracle: landmarks depend only on realm and 96-day cycle, never on viewer, guild or roster", () => {
  for (let world = 1; world <= 64; world++) {
    for (const cycle of [0, 1, 2, 33, 64, 12_345, 10_000_000_000]) {
      const time = cycle * 96;
      const sites = journeySites(make(world, time));
      const other = {...make(world, time + 95), me: 512, sites: [hall(sites[0], 1, 2, 3)]};
      assert.deepEqual(journeySites(other), sites);
      assert.deepEqual(sites.map(s => s.number), [1, 2, 3]);
      assert.equal(new Set(sites.map(s => s.name)).size, 3);
      const next = journeySites(make(world, time + 96));
      for (const point of sites) {
        assert.ok(Number.isInteger(point.x) && point.x >= 0 && point.x < 4096);
        assert.ok(Number.isInteger(point.y) && point.y >= 0 && point.y < 4096);
        const changed = next[point.number - 1];
        assert.ok(point.x !== changed.x || point.y !== changed.y);
        for (const item of sites) {
          if (item.number === point.number) continue;
          const gap = (a,b) => Math.min(Math.abs(a-b), 4096 - Math.abs(a-b));
          assert.ok(Math.max(gap(item.x,point.x),gap(item.y,point.y)) > 2 * point.radius);
        }
      }
    }
  }
});

test("oracle: ETA equals the first day Roc movement enters the square, including both seams", () => {
  const step = (a, b) => {
    const forward = (b + 4096 - a) % 4096;
    if (forward <= 32 || forward >= 4096 - 32) return b;
    return shift(a, forward <= 2048 ? 32 : -32);
  };
  for (const world of [1, 15, 23, 31, 64]) {
    const frame = make(world);
    const start = {x:world*173%4096, y:world*263%4096};
    assert.equal(journeyReport(frame, start)[0].travel, 1);
    assert.equal(journeyReport(frame, null)[0].travel, null);
    for (const p of journeySites(frame)) {
      for (const d of [0, 1, 32, 63, 64, 65, 96, 97, 512, 2047, 2048]) {
        const mover = {x:shift(p.x, d), y:shift(p.y, -d)};
        let ticks = 0;
        const estimate = journeyReport(frame, mover)[p.number - 1].travel;
        const close = (a,b) => Math.abs(a-b) <= 64 || Math.abs(a-b) >= 4032;
        while (!close(mover.x,p.x) || !close(mover.y,p.y)) {
          assert.ok(++ticks < 65);
          mover.x = step(mover.x,p.x);
          mover.y = step(mover.y,p.y);
        }
        assert.equal(estimate,ticks);
      }
    }
  }
});

test("oracle: a rally needs a present, active scout and expires on its exact day", () => {
  const frame = make(31);
  const [site] = journeySites(frame);
  const scout = hall(site, 1, 3);
  frame.sites.push(scout);
  const result = () => journeyReport(frame, scout)[0];
  scout.x = shift(site.x, 65);
  assert.equal(result().count, 0);
  scout.x = shift(site.x, 64);
  frame.day = 11;
  assert.equal(result().complete, true);
  frame.day = 12;
  assert.equal(result().count, 1);
  assert.equal(result().complete, false);
  frame.day = 95;
  assert.equal(result().left, 1);
  frame.day++;
  assert.equal(result().left, 96);
});

test("oracle: an exchange requires simultaneous complementary requests and offers within reach", () => {
  const frame = make(47,1);
  const site = journeySites(frame)[1];
  const first = hall(site, 1, 1), second = hall(site, 2, 1);
  first.x = shift(site.x,-64);
  second.x = shift(site.x,64);
  frame.sites.push(first,second);
  const result = () => journeyReport(frame, first)[1];
  assert.equal(result().count, 1);
  second.signal = 2;
  assert.equal(result().complete, true);
  second.x = shift(site.x,65);
  assert.equal(result().complete, false);
  second.x = site.x;
  first.signal = 0;
  assert.equal(result().complete, false);
});

test("oracle: only a sharing member of a guild with a quorum can complete a council", () => {
  const frame = make();
  const site = journeySites(frame)[2];
  frame.sites = Array.from({length:512}, (_, i) => hall(site, i + 1, 0, 1));
  const result = () => journeyReport(frame, frame.sites[0])[2];
  frame.sites[0].guild = 0;
  frame.sites[0].signal = 4;
  assert.equal(result().complete, false);
  frame.sites[0].guild = 8;
  assert.equal(result().complete, false);
  frame.sites[1].guild = 8;
  assert.equal(result().complete, true);
  assert.match(result().status, /Guild 8/);
  const old = structuredClone(frame);
  const report = journeyReport(frame, frame.sites[0]);
  assert.deepEqual(frame, old);
  assert.deepEqual(journeyReport({...frame, sites: frame.sites.slice().reverse()}, frame.sites[0]), report);
  frame.sites[1].y = shift(site.y, -65);
  assert.equal(result().complete, false);
});
