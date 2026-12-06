// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
import assert from 'node:assert/strict';
import {test} from 'node:test';
import {installBoardNavigation} from '../www/bridge.js';

test('only a claimed board drag changes into a midpoint-anchored pinch', t => {
  const document = new EventTarget();
  class Canvas { getBoundingClientRect() { return {left: 10, top: 20}; } }
  for (const [name, value] of Object.entries({document, window: new EventTarget(), HTMLCanvasElement: Canvas})) {
    Object.defineProperty(globalThis, name, {value, configurable:true});
    t.after(() => { delete globalThis[name]; });
  }
  const canvas = new Canvas();
  const point = (identifier, clientX, clientY) => ({identifier, clientX, clientY, target:canvas});
  const emit = (type, touches, changedTouches = touches) => {
    const event = Object.assign(new Event(type, {cancelable:true}), {touches, changedTouches});
    document.dispatchEvent(event);
    return event.defaultPrevented;
  };
  let claimed = false;
  const calls = [];
  installBoardNavigation((...args) => { calls.push(args); return claimed; });
  const a = point(1, 30, 50), b = point(2, 70, 50);
  assert.equal(emit('touchstart', [a]), false);
  assert.deepEqual(calls, []);
  assert.equal(emit('touchstart', [a,b]), false);
  assert.equal(emit('touchmove', [a,b]), false);
  claimed = true;
  assert.equal(emit('touchstart', [a,b]), true);
  assert.equal(emit('touchmove', [point(2,100,60),point(1,20,60)]), true);
  assert.deepEqual(calls.at(-1), [1,40,30,50,40,2]);
  emit('touchcancel', [a], [b]);
  assert.equal(calls.at(-1)[0], 2);
  assert.equal(emit('touchmove', [a]), false);
});
