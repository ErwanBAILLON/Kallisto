# Status of v0.1 (what is proven, what is not)

| Area | Proven by | Not proven |
|---|---|---|
| Policy (limits, quiet hours, busy, fail closed) | unit tests, 50 000-request differential model, 14-day random invariants, mutation checks | - |
| Energy, drives, scheduler, engine, nightly sleep | unit tests, 30-day simulation, invariants | measured on the real model on 2026-12-18 (about 4 700 tokens per wake, 375 tokens per energy point holds); a day of real use is still needed to tune the rhythm |
| Memory (Markdown, compaction, traversal refusal, usage kept across restarts, secrets masked) | unit and HTTP tests, real-model run | - |
| Six services, token, Origin/Host/JSON guards | in-process tests with real HTTP, live smoke test with real processes | - |
| Telegram parsing, authorisation, token scrubbing | unit tests | a real bot talking to a real chat |
| WebSocket hub and origin check | unit tests | the real origin presented by Tauri/WebView2 on Windows |
| Windows build of services and body | CI (`windows-latest`) | running the body on a real screen |
| Idle sensor (`GetLastInputInfo`) | compiles on Windows | its values on a real desktop |
| The model (`claude -p`) | JSON envelope parsing, error mapping | a real answer following the persona schema; headless authentication (it failed in the build environment) |
| Acting rules (blacklist, allowlisted chords, rates, kill) | 11 policy tests, 8 hands tests, 4 hands-over-HTTP tests, 8 engine tests, ten-day random run with an independent oracle, 20 deliberate regressions all caught, smoke test | that the blacklist words cover *your* sensitive windows. Live hands in Notepad and the `KILL` file were exercised on a real Windows PC on 2026-12-18 |
| Hands on a real desktop (`SendInput`, foreground window, process name) | compiles and lints for Windows (CI) | everything at runtime: UIPI, DPI scaling of click coordinates, Unicode typing in your apps |
| Active-window sensor | same | its values on your PC |
| Local model backend (OpenAI-compatible) | request/response shape, key in header only, error mapping, over real HTTP | a real Ollama/llama.cpp answering with the persona's JSON discipline |
| Seeing pixels | - | not built: needs a vision-capable model |
| 24 h acceptance | - | everything in `docs/WINDOWS.md` section 6 |

The first release (`v0.1.0`, or `v0.2.0`) is tagged only after the "not proven" column has been checked on a real Windows PC.
