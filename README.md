# Kallisto

A companion-butler that lives on your Windows desktop as a small character.

She has **drives** (curiosity, bond, care, initiative, improvement), a **metabolism** tied to her
model budget, a **memory made of plain Markdown files she writes herself**, and she talks to you
through on-screen bubbles and Telegram. She wakes the (expensive) language model only when a drive
and an event are strong enough, and she sleeps at night to consolidate her day.

> Status: **v0.2 release candidate**: she lives, she knows which window is active (never its content
> when private) and she can press keys and click, **off by default**, behind compiled rules and a kill
> switch. The logic, the services and their security are tested on Linux and built on Windows by CI. What has *not* been run yet: the desktop body on a real screen,
> the real model, and a 24 h acceptance run. See [docs/STATUS.md](docs/STATUS.md).
> Roadmap: next she **sees pixels** (needs a vision-capable model), then a local GPU model (v0.4).

## How it works

Seven local HTTP/JSON services on `127.0.0.1`, started and restarted by a supervisor:

| Service | Port | Role |
|---|---|---|
| `brain` | 7100 | the engine: drives, energy, when to wake the model |
| `policy` | 7101 | red zones, in their **own process**, fail closed |
| `memory` | 7102 | journal, `self.md`, lessons, proposals as Markdown |
| `cortex` | 7103 | the model: `claude -p` by default, or any OpenAI-compatible server (Ollama, llama.cpp, vLLM, LM Studio) with `KALLISTO_CORTEX_BACKEND=openai` |
| `senses` | none | clock, idle time, active window, CI failures, unhealthy pods |
| `hands` | 7104 | presses keys and clicks; dry run unless `KALLISTO_HANDS=live`; re-checks everything against the real focused window |
| `gateway` | 7105, ws 7777 | Telegram and the WebSocket the body listens to |

Her **energy** is her budget. A thought costs energy, energy comes back with time, and a hard daily
token cap sits above it. Low energy makes her drowsy (only critical alerts wake her); below 10 she
sleeps. She never wakes the model on her own more than once an hour, and speaks spontaneously at most
twice a day, never between 23:00 and 08:00 and never while you are typing.

More: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Safety

- The policy is **compiled code, not a prompt**, in a separate process. If it is down she says nothing.
- Every service requires a per-run secret token and refuses browser traffic (see [SECURITY.md](SECURITY.md)).
- Only your Telegram chat can talk to her or stop her (`/stop`, `/resume`, `/status`).
- **Acting is off by default** (`KALLISTO_ACT=on` to enable), and only in programs you list
  (`KALLISTO_ACT_APPS`, default `notepad.exe`). Even then: never blind, never in a private window
  (password managers, banks, crypto, terminals, private browsing, your own additions via `KALLISTO_BLACKLIST`),
  never while you type, never at night, 20 actions a minute and 400 a day at most, allowlisted key chords only,
  no text that looks like a secret, no Enter inside typed text. `/stop` on Telegram or a file named `KILL` in
  `~/.kallisto` cuts her hands at once, even mid-sentence.
- She never edits her own code, her safety rules, or `self.md`: she writes proposed diffs to `proposals/`.
- She does not flatter you, guilt-trip you, or try to make you use her more.

## Build and test

```bash
cargo test --workspace          # 141 tests, ~10 s
cargo clippy --workspace --all-targets -- -D warnings
(cd crates/body/ui && node --test)
bash scripts/smoke.sh           # real processes, fake model, no tokens spent
```

Windows setup, configuration and the acceptance run: [docs/WINDOWS.md](docs/WINDOWS.md).

## Layout

```
crates/policy    red zones, std only        crates/api       HTTP contract: server, clients, handlers
crates/memory    Markdown memory            crates/senses    CI and pod watchers, idle sensor
crates/cortex    Cortex trait, claude CLI   crates/channels  Telegram client, WebSocket hub
crates/hands     the only code that presses keys (Windows SendInput, dry run elsewhere)
crates/core      events, energy, drives, scheduler, card, engine
crates/body      Tauri sprite (outside the workspace)
services/*       one binary each + services/supervisor (the `kallisto` binary)
```

## Licence

Apache-2.0, see [LICENSE](LICENSE).
