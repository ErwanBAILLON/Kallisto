# Changelog

Per-version release notes (used as the GitHub release body): [`docs/releases/`](docs/releases/).

## 0.2.0-rc.11

Start-up message tells a refused token from a network failure. Notes: [rc.11](docs/releases/v0.2.0-rc.11.md).

## 0.2.0-rc.10

Telegram bridge tested against a fake server, `getMe` check at start-up, message splitting, setup script.
Notes: [rc.10](docs/releases/v0.2.0-rc.10.md).

## 0.2.0-rc.9

Her words are replaced by the facts when an action did not go through. Live hands and the emergency stop
verified on a real PC. Notes: [rc.9](docs/releases/v0.2.0-rc.9.md).

## 0.2.0-rc.8

Windows dry run reads the real foreground window and sends nothing (it used a fake, empty desktop and
refused everything with `NoFocus`). Notes: [rc.8](docs/releases/v0.2.0-rc.8.md).

## 0.2.0-rc.7

`--tools=` instead of `--tools ""` (refused by wsl.exe); unreadable replies show how they began.
Notes: [rc.7](docs/releases/v0.2.0-rc.7.md).

## 0.2.0-rc.6

The model can live in another OS (`KALLISTO_CLAUDE_PREFIX`). Docs: how to run the scripts when Windows
blocks `.ps1` files. Notes: [rc.6](docs/releases/v0.2.0-rc.6.md).

## 0.2.0-rc.5

You can talk to her from the sprite (click, type, Enter). Typed text is accepted only from a Tauri
origin, capped and rate-limited. Details: [notes](docs/releases/v0.2.0-rc.5.md).

## 0.2.0-rc.4

First run against the real model. A wake dropped from 34 000 to about 4 700 tokens (the CLI no longer
loads skills, MCP servers or the `CLAUDE.md` of its directory). The daily cap now survives a restart.
Secrets typed to her are masked before they reach the journal. Details: [notes](docs/releases/v0.2.0-rc.4.md).

## 0.2.0-rc.3

- Release notes per version, wired into the release workflow (idempotent re-runs).
- Windows release archive and `start`/`stop`/`hands-off`/`autostart` scripts (from rc.2).

## 0.2.0-rc.1

She knows where she is, and she can act (off by default).

- Eyes (text only): the sensor reports the active window; the model only ever sees a sanitised, quoted,
  redacted line (`Ecran`), never a private window.
- Hands: new `hands` service and `kallisto-hands` crate (Windows SendInput; dry run by default, `KALLISTO_HANDS=live`).
  Click, type, key chords, scroll.
- Policy for acting (compiled, std only): disabled unless `KALLISTO_ACT=on`; blacklist; never blind; user busy;
  quiet hours; 20/min and 400/day; chord **allowlist**; no control characters or secret-looking text.
- Second line of defence in the hands: real focused window re-checked at action time, own rate limits.
- Kill switch: pause cuts the hands; `KILL` file; interrupts a running action.
- Fixes from the automated review: Windows key under any name, Enter inside typed text, terminals,
  hostile window titles.
- Second review round: acting only in an allowlist of programs (default Notepad), address-bar chords refused,
  focus re-read after taking the turn and watched during the action, clicks bound to the checked program.
- Windows CI smoke test now uses a native fake model (`tools/fake-claude`) instead of a shell script, so it
  really exercises the stack on Windows.
- Tests: 129 Rust; ten-day random acting run checked by an independent oracle; mutation checks (20 deliberate
  regressions, all caught); smoke test covers allowed, refused and killed actions.
- Local models: `KALLISTO_CORTEX_BACKEND=openai` talks to any OpenAI-compatible server (tested over real HTTP;
  not tried against a real Ollama here).
- Not done: seeing pixels (needs a vision-capable model).

## 0.1.0-rc.1

First release candidate: she lives, she cannot yet see or act.

- Engine: energy, five drives, wake rule, 60 min refractory, hard daily cap that learns real thought sizes.
- Memory: Markdown journal, `self.md`, lessons, proposals (never auto-applied), nightly consolidation, 30-day compaction.
- Policy in its own process: 2 spontaneous messages a day, quiet hours 23-08, silence while the user is busy, fail closed.
- Six HTTP/JSON services and a supervisor; per-run token, Origin/Host/Content-Type checks.
- Telegram (`/stop`, `/resume`, `/status`) and a WebSocket hub for the Tauri body.
- Tests: 77+ Rust, 5 Node; 30-day simulation, 14-day random invariants, differential policy model, live smoke test.
- CI on Linux and Windows.
- Licensed under Apache-2.0.

Not verified yet: the real model, the body on a real screen, the 24 h acceptance run.
