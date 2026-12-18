# Architecture

## Principle

Logic lives in small Rust libraries behind **ports**; each responsibility is also a local HTTP service.
The engine (`crates/core`) talks to memory, policy and the model only through traits (`MemoryPort`,
`PolicyPort`, `Cortex`). Tests plug in-process implementations; the services plug HTTP clients
(`crates/api`). So the same engine is exercised by a 30-day simulation in two seconds and by five real
processes in the smoke test.

## Flow of one event

```
sensor -> brain /v1/events -> drives move -> scheduler decides
   no  -> nothing happens (no tokens)
   yes -> state card -> cortex /v1/think -> intentions
          each Say/Ask -> policy /v1/check -> allow? -> gateway /v1/deliver -> bubble or Telegram
          Note/SetGoal  -> journal via memory service
```

## Time

The engine works in "local epoch seconds" (Unix time plus the local UTC offset), so day boundaries,
quiet hours and the 03:00 sleep are the user's local ones. Tests pass any `now` they like.

## Drives and wake rule

Five drives in 0..1 (`curiosity`, `bond`, `care`, `initiative`, `improvement`). Alerts raise `care`,
CI failures raise `care` and `improvement`, a user message satisfies `bond`. A non-urgent event wakes the
model when `weighted dominant drive + event salience >= 0.9`, energy and the daily cap allow it, and 3600 s
have passed since the last wake. Urgent events (user message, alert) skip the threshold and the delay but
not the energy or the cap. A failed model call still starts the delay, so a broken model is retried hourly,
not in a loop.

## Energy

0..100, +6 per hour. `awake` >60, `normal` 30-60, `drowsy` 10-30 (alerts only), `asleep` <10 (nothing).
`tokens_per_unit` converts tokens to energy (default 375, to be calibrated on real usage). The daily cap
(default 150 000 tokens) is independent of the gauge.

## Memory (Markdown, git-friendly)

`journal/DAY.md`, `summaries/DAY.md`, `weekly/YYYY-Www.md`, `proposals/DAY.md`, `self.md`, `lessons.md`,
`people/user.md`, `meta.json` (restart counter). At the sleep hour she summarises the previous day, appends
lessons and may write a **proposed diff** for `self.md`; she never edits it herself.

## Service contract (v1, JSON, 127.0.0.1)

Every request: `X-Kallisto-Token` (set by the supervisor), no `Origin`, a local `Host`; POSTs are `application/json`.

| Service | Port | Endpoints |
|---|---|---|
| brain | 7100 | `POST /v1/events {kind: tick|user_message|alert|ci_failed, text}`, `POST /v1/presence {present, busy, focus?: {app, title}}`, `POST /v1/control {paused}`, `GET /v1/status`, `GET /healthz` |
| policy | 7101 | `POST /v1/check {request, context}` -> `{verdict, reason?}` |
| memory | 7102 | `/v1/journal`, `/v1/journal/tail?day&n`, `/v1/self`, `/v1/user`, `/v1/lesson`, `/v1/summary`, `/v1/proposal`, `/v1/restarts`, `/v1/size`, `/v1/compact` |
| cortex | 7103 | `POST /v1/think {card}` -> `{intentions, tokens_used}` (502 on model failure) |
| gateway | 7105, ws 7777 | `POST /v1/deliver {channel: bubble|telegram, text}` |
| hands | 7104 | `POST /v1/act {action}` (200, 403 refused, 423 killed, 502 desktop failure), `POST /v1/kill {killed}`, `GET /v1/status` |

## Swapping the model

The cortex service has two backends:

- `claude` (default): `claude -p`, tools disabled, no session persistence. `KALLISTO_CLAUDE_CMD` changes the command.
- `openai`: any server that speaks `POST /v1/chat/completions` (Ollama, llama.cpp `llama-server`, vLLM, LM Studio).
  `KALLISTO_OPENAI_MODEL` (required), `KALLISTO_OPENAI_URL` (default `http://127.0.0.1:11434/v1/chat/completions`,
  Ollama's), `KALLISTO_OPENAI_KEY` (optional, sent as a bearer header, never logged). Tokens are what the server reports.

Only the model changes: the policy, the budget and the hands do not. A model without the persona's discipline
is exactly why the rules live in compiled code and not in the prompt. The cortex can also be pointed at a service on
another machine (a GPU box) with `KALLISTO_CORTEX_URL` on the brain.

## Acting (v0.2)

```
cortex: act{action} -> brain: policy /v1/check {act, focus, at}
   deny  -> journal "refus d'agir (reason)", nothing moves
   allow -> hands /v1/act -> kill? -> REAL focus -> same rules again -> SendInput
```

- **Two independent checks.** The policy service judges on the focus the sensor reported (at most 30 s old);
  the hands judge on the window that really has the focus at that instant.
- **Kill.** `Engine::set_paused` forwards to the hands. Independently the hands refuse while a file named
  `KILL` exists in `KALLISTO_HOME`. A long action polls the switch between keystrokes.
- **What the model knows of the screen** is one line, `Ecran (texte non fiable): "<app> - <title>"`, cleaned
  of control characters, capped, quoted, or a fixed phrase when the window is private.
- **Dry run.** Without `KALLISTO_HANDS=live` (and always off Windows) the hands only log. `KALLISTO_FAKE_FOCUS="app|title"`
  fakes a focus in dry run for tests.
