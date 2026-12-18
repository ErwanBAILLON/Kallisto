const test = require('node:test');
const assert = require('node:assert');
const L = require('./logic.js');

test('bubbles stay between 4 and 15 seconds', () => {
  assert.strictEqual(L.bubbleDurationMs('ok'), 4000);
  assert.strictEqual(L.bubbleDurationMs('x'.repeat(100)), 6000);
  assert.strictEqual(L.bubbleDurationMs('x'.repeat(1000)), 15000);
});

test('mood follows vitality, and pause wins', () => {
  assert.strictEqual(L.moodFromState({ vitality: 'awake', paused: false }), 'awake');
  assert.strictEqual(L.moodFromState({ vitality: 'normal', paused: false }), 'awake');
  assert.strictEqual(L.moodFromState({ vitality: 'drowsy', paused: false }), 'drowsy');
  assert.strictEqual(L.moodFromState({ vitality: 'asleep', paused: false }), 'sleep');
  assert.strictEqual(L.moodFromState({ vitality: 'asleep', paused: true }), 'paused');
});

test('only bubble and state messages are accepted', () => {
  assert.deepStrictEqual(L.parseMessage('{"kind":"bubble","text":"salut"}'), { kind: 'bubble', text: 'salut' });
  assert.strictEqual(L.parseMessage('{"kind":"bubble","text":42}'), null);
  assert.strictEqual(L.parseMessage('{"kind":"click","x":1}'), null);
  assert.strictEqual(L.parseMessage('not json'), null);
  assert.strictEqual(L.parseMessage('{"kind":"state","vitality":"awake"}').kind, 'state');
});

test('wander delay is 8 to 20 seconds', () => {
  assert.strictEqual(L.nextWanderDelayMs(() => 0), 8000);
  assert.strictEqual(L.nextWanderDelayMs(() => 0.999999), 19999);
});

test('clamp keeps the sprite in the window', () => {
  assert.strictEqual(L.clamp(-5, 0, 100), 0);
  assert.strictEqual(L.clamp(150, 0, 100), 100);
  assert.strictEqual(L.clamp(50, 0, 100), 50);
});

test('what is typed becomes a say message, trimmed and capped, never empty', () => {
  assert.deepStrictEqual(JSON.parse(L.outgoing('  salut  ')), { kind: 'say', text: 'salut' });
  assert.strictEqual(L.outgoing('   '), null);
  assert.strictEqual(L.outgoing(''), null);
  assert.strictEqual(L.outgoing(undefined), null);
  assert.strictEqual(JSON.parse(L.outgoing('x'.repeat(900))).text.length, 500);
  assert.deepStrictEqual(JSON.parse(L.outgoing('a"b')), { kind: 'say', text: 'a"b' });
});
