# Windows: build, configure, run, accept

The desktop body and the idle sensor only make sense on Windows. CI builds and tests on Windows, but only
you can check the screen, the real model and Telegram.

## 1. Toolchain

```powershell
winget install Rustlang.Rustup
winget install Microsoft.VisualStudio.2022.BuildTools   # workload "Desktop development with C++"
winget install OpenJS.NodeJS.LTS
git clone git@github.com:ErwanBAILLON/Kallisto.git $HOME\Kallisto
```

## 2. Check that the model works headless (do this first)

```powershell
claude -p --output-format json --tools "" --no-session-persistence "reponds uniquement: ok" < NUL
```

Expected: `"is_error":false`. If it says `Failed to authenticate: OAuth session expired`, run `claude`
interactively once and `/login`, then retry. Without this, every wake fails (journaled as `erreur du cortex`,
retried hourly, harmless but useless).
Also read your subscription terms about unattended automated use before leaving it running.

## 2b. Or skip the build: download the release

Every tag publishes `kallisto-<tag>-windows-x64.zip` (and its `.sha256`) on the GitHub releases page. Unzip it
anywhere, then use the scripts in `scripts\windows\`: `start.ps1`, `stop.ps1`, `hands-off.ps1` (the panic button,
`-Lift` to undo) and `autostart.ps1` (start at logon, `-Remove` to undo). Windows may refuse to run scripts ("l'exécution de scripts est désactivée"); run them with
`powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\start.ps1` (the bypass applies to that one
process only; `autostart.ps1` already registers its task that way). To keep the model on another OS (for example
`claude` installed in WSL), set `KALLISTO_CLAUDE_CMD=wsl.exe` and `KALLISTO_CLAUDE_PREFIX="-e /home/you/.local/bin/claude"`.
Skip section 3 if you use the release.

## 3. Build

```powershell
cd $HOME\Kallisto
cargo build --release --workspace
cargo build --release --manifest-path crates\body\src-tauri\Cargo.toml
```

Binaries: `target\release\kallisto.exe` (supervisor) and the six `kallisto-*.exe`; the body is
`crates\body\src-tauri\target\release\kallisto-body.exe`.

## 4. Telegram (a dedicated bot)

Do not reuse another bot: two programs long-polling one token fight each other (HTTP 409).
Easiest: run `powershell -ExecutionPolicy Bypass -File scripts\windows\telegram-setup.ps1` (hidden token prompt, checks it with Telegram, finds your chat id, saves both). Manual way: talk to @BotFather, `/newbot`, keep the token private, send the new bot one message, then read
your chat id in `https://api.telegram.org/bot<token>/getUpdates` (`message.chat.id`).

```powershell
[Environment]::SetEnvironmentVariable('KALLISTO_TELEGRAM_TOKEN', '<token>', 'User')
[Environment]::SetEnvironmentVariable('KALLISTO_TELEGRAM_CHAT', '<chat id>', 'User')
[Environment]::SetEnvironmentVariable('KALLISTO_KUBECTL', 'off', 'User')   # remove once kubectl works from Windows
```

Optional CI watcher: `KALLISTO_GITEA_URL`, `KALLISTO_GITEA_TOKEN`, `KALLISTO_GITEA_REPOS` (`owner/repo,owner/repo`).
Check the answer shape first: `GET {url}/api/v1/repos/{owner}/{repo}/actions/runs?limit=1` must return a
`workflow_runs` array whose first item has `id`, `conclusion` and `display_title`; if not, adjust
`parse_latest_run` in `crates/senses`. Never print or commit the token.

## 5. Run

```powershell
.\target\release\kallisto.exe               # the supervisor starts and restarts the six services
.\crates\body\src-tauri\target\release\kallisto-body.exe
```

Expected: the sprite appears bottom-right. In Telegram: `/status` answers, `bonjour` gets a reply (a bubble if
you have been idle at least 10 s, otherwise Telegram), `/stop` pauses her, `/resume` wakes her.
If the sprite never shows a bubble, read the gateway output for `websocket refused for origin ...` and add that
exact value to `KALLISTO_WS_ORIGINS` (comma separated).

Her memory is in `%USERPROFILE%\.kallisto` (override with `KALLISTO_HOME`).

## 6. Calibrate, then the 24 h acceptance run

1. Send five messages and note `tokens_today` after each (`/status`). Set `est_tokens` in
   `SchedulerConfig::default()` to about 1.3 x the mean tokens per wake, and `tokens_per_unit` in
   `EnergyConfig::default()` to `mean / 8` (one wake then costs about 8 energy). Keep the cap at 150 000 until
   you know a normal day. Re-run `cargo test --workspace`.
2. Leave everything running 24 h and check:

| Criterion | Where |
|---|---|
| tokens per day <= cap | `/status`, journal |
| at most 2 spontaneous messages | `dit:` lines in `%USERPROFILE%\.kallisto\journal\<day>.md` not following a user-message wake |
| memory survives a restart | restart `kallisto.exe`; `meta.json` `restarts` goes up, yesterday's journal is still there |
| sprite is fluid | no stutter on a bubble or a wander; body under ~150 MB |
| she slept | `summaries\<yesterday>.md` exists at 03:00 and `lessons.md` grew |

## 7. Acting (v0.2): turn it on last, watch it first

Acting is off. Do the 24 h run of section 6 first. Then:

1. Dry run with acting on (nothing is pressed, everything is logged):
   ```powershell
   [Environment]::SetEnvironmentVariable('KALLISTO_ACT', 'on', 'User')
   ```
   Restart `kallisto.exe`. Ask her in Telegram to write something in Notepad. In `kallisto-hands`'s output you
   should see `dry run: tape N caractere(s)`, and in her journal `agit: ...`. Check that the sensor reports the
   active window: the sprite's journal lines mention `Ecran` only through her answers, so ask "quelle fenetre est active ?".
2. Choose where she may act (default: Notepad only). Names are executable file names:
   ```powershell
   [Environment]::SetEnvironmentVariable('KALLISTO_ACT_APPS', 'notepad.exe,code.exe', 'User')
   ```
   Do not add file managers, browsers or terminals: their address bars and prompts turn typed text into commands.
3. Add your own private words, comma separated (accents and case are ignored):
   ```powershell
   [Environment]::SetEnvironmentVariable('KALLISTO_BLACKLIST', 'mon-client,compta,tableau-de-bord', 'User')
   ```
4. Practise the kill switch **before** going live: `/stop` in Telegram, or create an empty file `%USERPROFILE%\.kallisto\KILL`.
5. Live, with Notepad open and nothing important running:
   ```powershell
   [Environment]::SetEnvironmentVariable('KALLISTO_HANDS', 'live', 'User')
   ```
   Verify, in this order: she types in Notepad; she refuses with a password manager or a browser on your bank
   focused (journal `refus d'agir (Act(Blacklisted))`); she stops mid-sentence when you create the `KILL` file.
6. If `Win32 SendInput` types nothing into an elevated (administrator) window: that is Windows' integrity
   protection (UIPI). She cannot act on elevated windows; this is a feature, leave it.
