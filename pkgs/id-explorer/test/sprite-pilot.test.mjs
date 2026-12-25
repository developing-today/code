import test from 'node:test';
import assert from 'node:assert/strict';
import {pilotPatch} from '../graph/pilot.mjs';
import {art,palettes} from '../../id/packages/id-sprites/web/art.mjs';
import {applyDiff} from '../../id/packages/id-sprites/web/assets.mjs';
test('pilot import oracle: exact indexed drawing survives and other slots are refused',async()=>{
  const scout=art.find(s=>s.name==='hero/scout');
  const custom=structuredClone(scout);
  custom.frames[0].pixels[0]='#ffc94c';
  const patch=JSON.parse(await pilotPatch(custom));
  assert.deepEqual((await applyDiff(scout,patch)).frames,custom.frames);
  custom.frames[0].pixels[0]='#ffc94d';
  const recolored=await applyDiff(scout,JSON.parse(await pilotPatch(custom)));
  assert.equal(recolored.frames[0].pixels[0],palettes.grove[12]);
  await assert.rejects(pilotPatch(art.find(s=>s.name==='creature/fox')));
});
