(function () {
  const L = window.KallistoLogic;
  const WS_URL = 'ws://127.0.0.1:7777';
  const k = document.getElementById('k');
  const walker = document.getElementById('walker');
  const bubble = document.getElementById('bubble');
  const MIN_X = 0, MAX_X = 320 - 120;

  let mood = 'awake';
  let talking = false;
  let walking = false;
  let bubbleTimer = null;

  function render() {
    k.setAttribute('class', [mood, talking ? 'talk' : walking ? 'walk' : 'idle'].join(' '));
  }

  function say(text) {
    bubble.textContent = text;
    bubble.hidden = false;
    talking = true;
    render();
    clearTimeout(bubbleTimer);
    bubbleTimer = setTimeout(() => {
      bubble.hidden = true;
      talking = false;
      render();
    }, L.bubbleDurationMs(text));
  }

  function wander() {
    if (mood === 'awake' && !talking) {
      const x = L.clamp(Math.round(MIN_X + Math.random() * (MAX_X - MIN_X)), MIN_X, MAX_X);
      walking = true;
      walker.style.left = x + 'px';
      render();
      setTimeout(() => { walking = false; render(); }, 2400);
    }
    setTimeout(wander, L.nextWanderDelayMs(Math.random));
  }

  let socket = null;
  const talk = document.getElementById('talk');
  const said = document.getElementById('said');

  function openTalk() {
    talk.hidden = false;
    said.focus();
  }
  function closeTalk() {
    talk.hidden = true;
    said.value = '';
  }
  k.addEventListener('click', () => (talk.hidden ? openTalk() : closeTalk()));
  said.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') closeTalk();
  });
  talk.addEventListener('submit', (e) => {
    e.preventDefault();
    const out = L.outgoing(said.value);
    if (!out) return;
    if (socket && socket.readyState === WebSocket.OPEN) {
      socket.send(out);
      closeTalk();
      say('…');
    } else {
      say('Je ne suis pas joignable pour le moment.');
    }
  });

  function connect() {
    const ws = new WebSocket(WS_URL);
    socket = ws;
    ws.onmessage = (ev) => {
      const m = L.parseMessage(ev.data);
      if (!m) return;
      if (m.kind === 'bubble') say(m.text);
      else if (m.kind === 'state') { mood = L.moodFromState(m); render(); }
    };
    ws.onclose = () => setTimeout(connect, 3000);
    ws.onerror = () => ws.close();
  }

  render();
  connect();
  setTimeout(wander, L.nextWanderDelayMs(Math.random));
})();
