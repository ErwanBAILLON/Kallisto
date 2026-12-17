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
| brain | 7100 | `POST /v1/events {kind: tick|user_message|alert|ci_failed, text}`, `POST /v1/presence {present, busy}`, `POST /v1/control {paused}`, `GET /v1/status`, `GET /healthz` |
| policy | 7101 | `POST /v1/check {request, context}` -> `{verdict, reason?}` |
| memory | 7102 | `/v1/journal`, `/v1/journal/tail?day&n`, `/v1/self`, `/v1/user`, `/v1/lesson`, `/v1/summary`, `/v1/proposal`, `/v1/restarts`, `/v1/size`, `/v1/compact` |
| cortex | 7103 | `POST /v1/think {card}` -> `{intentions, tokens_used}` (502 on model failure) |
| gateway | 7105, ws 7777 | `POST /v1/deliver {channel: bubble|telegram, text}` |

## Swapping the model

`services/cortex` runs `claude -p` (tools disabled, no session persistence). To use another model, change
`KALLISTO_CLAUDE_CMD` or point `KALLISTO_CORTEX_URL` at any service that implements `POST /v1/think`
(for instance on a GPU host). The policy and the budget logic do not change.
