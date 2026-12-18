// Pure logic of the body, shared by the browser and the Node tests.
(function (root) {
  function bubbleDurationMs(text) {
    return Math.min(15000, Math.max(4000, text.length * 60));
  }

  // The gateway sends {"kind":"state","vitality":"awake|normal|drowsy|asleep","paused":bool}.
  function moodFromState(msg) {
    if (msg.paused) return 'paused';
    if (msg.vitality === 'asleep') return 'sleep';
    if (msg.vitality === 'drowsy') return 'drowsy';
    return 'awake';
  }

  // Returns a bubble or state message, or null for anything else.
  function parseMessage(raw) {
    try {
      const m = JSON.parse(raw);
      if (m && m.kind === 'bubble' && typeof m.text === 'string') return m;
      if (m && m.kind === 'state') return m;
    } catch (e) {
      /* not JSON */
    }
    return null;
  }

  function nextWanderDelayMs(rand) {
    return 8000 + Math.floor(rand() * 12000);
  }

  function clamp(x, min, max) {
    return Math.max(min, Math.min(max, x));
  }

  // What the input box sends: {"kind":"say","text":...}, or null for nothing worth sending.
  function outgoing(text) {
    const t = String(text == null ? '' : text).trim().slice(0, 500);
    return t ? JSON.stringify({ kind: 'say', text: t }) : null;
  }

  const api = { outgoing, bubbleDurationMs, moodFromState, parseMessage, nextWanderDelayMs, clamp };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.KallistoLogic = api;
})(typeof window !== 'undefined' ? window : this);
