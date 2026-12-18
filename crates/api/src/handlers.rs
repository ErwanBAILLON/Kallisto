//! HTTP handlers: each service's logic behind its JSON contract. The service
//! binaries only bind a port and call these, so they are tested in-process.

use crate::clients::{action_from_json, focus_from_json, verdict_to_json};
use crate::server::{Reply, Req};
use kallisto_core::engine::local_now;
use kallisto_core::{Engine, Event, MemoryPort, Outgoing, PolicyPort};
use kallisto_cortex::Cortex;
use kallisto_memory::Memory;
use kallisto_policy::{Context, Policy, Request};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str, Reply> {
    v[key]
        .as_str()
        .ok_or_else(|| Reply::error(400, format!("missing string field '{key}'")))
}

fn unwrap_reply(r: Result<Reply, Reply>) -> Reply {
    match r {
        Ok(r) | Err(r) => r,
    }
}

// ---------- policy ----------

pub fn policy_handler(policy: Policy) -> impl Fn(Req) -> Reply + Send + Sync + 'static {
    let policy = Mutex::new(policy);
    move |req: Req| {
        unwrap_reply((|| match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/healthz") => Ok(Reply::json(json!({ "ok": true }))),
            ("POST", "/v1/check") => {
                let v = req.json()?;
                let r = &v["request"];
                let request = match field(r, "kind")? {
                    "say" => Request::Say {
                        spontaneous: r["spontaneous"].as_bool().unwrap_or(true),
                    },
                    "note" => Request::Note,
                    "act" => Request::Act {
                        action: action_from_json(&r["action"])
                            .ok_or_else(|| Reply::error(400, "unreadable act.action"))?,
                        focus: if r["focus"].is_null() {
                            None
                        } else {
                            Some(
                                focus_from_json(&r["focus"])
                                    .ok_or_else(|| Reply::error(400, "unreadable act.focus"))?,
                            )
                        },
                        at: r["at"]
                            .as_i64()
                            .ok_or_else(|| Reply::error(400, "missing act.at"))?,
                    },
                    other => {
                        return Err(Reply::error(400, format!("unknown request kind '{other}'")))
                    }
                };
                let c = &v["context"];
                let ctx = Context {
                    day: c["day"]
                        .as_i64()
                        .ok_or_else(|| Reply::error(400, "missing context.day"))?,
                    hour_local: c["hour_local"].as_u64().unwrap_or(0) as u32,
                    user_busy: c["user_busy"].as_bool().unwrap_or(false),
                };
                let verdict = policy.lock().unwrap().check(&request, &ctx);
                Ok(Reply::json(verdict_to_json(&verdict)))
            }
            _ => Err(Reply::not_found()),
        })())
    }
}

// ---------- memory ----------

pub fn memory_handler(mem: Memory) -> impl Fn(Req) -> Reply + Send + Sync + 'static {
    move |req: Req| {
        unwrap_reply((|| {
            let io = |e: std::io::Error| {
                let status = if e.kind() == std::io::ErrorKind::InvalidInput {
                    400
                } else {
                    500
                };
                Reply::error(status, e)
            };
            match (req.method.as_str(), req.path.as_str()) {
                ("GET", "/healthz") => Ok(Reply::json(json!({ "ok": true }))),
                ("POST", "/v1/journal") => {
                    let v = req.json()?;
                    mem.append_journal(field(&v, "day")?, field(&v, "time")?, field(&v, "line")?)
                        .map_err(io)?;
                    Ok(Reply::empty())
                }
                ("GET", "/v1/journal/tail") => {
                    let day = req
                        .query
                        .get("day")
                        .ok_or_else(|| Reply::error(400, "missing day"))?;
                    let n = req
                        .query
                        .get("n")
                        .and_then(|n| n.parse().ok())
                        .unwrap_or(30);
                    Ok(Reply::json(
                        json!({ "lines": mem.journal_tail(day, n).map_err(io)? }),
                    ))
                }
                ("GET", "/v1/self") => {
                    Ok(Reply::json(json!({ "text": mem.read_self().map_err(io)? })))
                }
                ("GET", "/v1/user") => {
                    Ok(Reply::json(json!({ "text": mem.read_user().map_err(io)? })))
                }
                ("POST", "/v1/lesson") => {
                    let v = req.json()?;
                    mem.append_lesson(field(&v, "day")?, field(&v, "text")?)
                        .map_err(io)?;
                    Ok(Reply::empty())
                }
                ("POST", "/v1/summary") => {
                    let v = req.json()?;
                    mem.write_summary(field(&v, "day")?, field(&v, "text")?)
                        .map_err(io)?;
                    Ok(Reply::empty())
                }
                ("POST", "/v1/proposal") => {
                    let v = req.json()?;
                    mem.write_proposal(field(&v, "day")?, field(&v, "diff")?)
                        .map_err(io)?;
                    Ok(Reply::empty())
                }
                ("POST", "/v1/restarts") => Ok(Reply::json(
                    json!({ "restarts": mem.bump_restarts().map_err(io)? }),
                )),
                ("GET", "/v1/size") => Ok(Reply::json(
                    json!({ "bytes": mem.size_bytes().map_err(io)? }),
                )),
                ("POST", "/v1/compact") => {
                    let v = req.json()?;
                    let keep = v["keep_days"].as_i64().unwrap_or(30);
                    Ok(Reply::json(
                        json!({ "compacted": mem.compact(field(&v, "today")?, keep).map_err(io)? }),
                    ))
                }
                ("GET", "/v1/usage") => Ok(Reply::json(match mem.read_usage().map_err(io)? {
                    Some(u) => json!({ "day": u.day, "tokens": u.tokens, "energy": u.energy }),
                    None => json!({}),
                })),
                ("POST", "/v1/usage") => {
                    let v = req.json()?;
                    let usage = kallisto_memory::Usage {
                        day: field(&v, "day")?.to_owned(),
                        tokens: v["tokens"]
                            .as_u64()
                            .ok_or_else(|| Reply::error(400, "missing integer 'tokens'"))?,
                        energy: v["energy"]
                            .as_f64()
                            .ok_or_else(|| Reply::error(400, "missing number 'energy'"))?,
                    };
                    mem.write_usage(&usage).map_err(io)?;
                    Ok(Reply::empty())
                }
                _ => Err(Reply::not_found()),
            }
        })())
    }
}

// ---------- cortex ----------

pub fn cortex_handler<C: Cortex + Send + Sync + 'static>(
    cortex: C,
) -> impl Fn(Req) -> Reply + Send + Sync + 'static {
    move |req: Req| {
        unwrap_reply((|| match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/healthz") => Ok(Reply::json(json!({ "ok": true }))),
            ("POST", "/v1/think") => {
                let v = req.json()?;
                let thought = cortex
                    .think(field(&v, "card")?)
                    .map_err(|e| Reply::error(502, e))?;
                Ok(Reply::json(json!({
                    "intentions": thought.intentions,
                    "tokens_used": thought.tokens_used,
                })))
            }
            _ => Err(Reply::not_found()),
        })())
    }
}

// ---------- brain ----------

pub type Deliver = Arc<dyn Fn(&Outgoing) + Send + Sync>;

/// The brain owns the engine. `clock` returns local epoch seconds (see
/// `kallisto_core` docs); `deliver` pushes a message to the gateway.
pub fn brain_handler<C, M, P>(
    engine: Engine<C, M, P>,
    deliver: Deliver,
    clock: Arc<dyn Fn() -> i64 + Send + Sync>,
) -> impl Fn(Req) -> Reply + Send + Sync + 'static
where
    C: Cortex + Send + 'static,
    M: MemoryPort + Send + 'static,
    P: PolicyPort + Send + 'static,
{
    let engine = Mutex::new(engine);
    move |req: Req| {
        unwrap_reply((|| match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/healthz") => Ok(Reply::json(json!({ "ok": true }))),
            ("POST", "/v1/events") => {
                let v = req.json()?;
                let text = v["text"].as_str().unwrap_or_default();
                let (event, is_tick) = match field(&v, "kind")? {
                    "tick" => (Event::tick(), true),
                    "user_message" => (Event::user_message(text), false),
                    "alert" => (Event::alert(text), false),
                    "ci_failed" => (Event::ci_failed(text), false),
                    other => {
                        return Err(Reply::error(400, format!("unknown event kind '{other}'")))
                    }
                };
                let now = clock();
                let outgoing = {
                    let mut e = engine.lock().unwrap();
                    let mut out = e.handle(event, now);
                    if is_tick {
                        e.sleep_if_due(now);
                    }
                    std::mem::take(&mut out)
                };
                for o in &outgoing {
                    deliver(o);
                }
                Ok(Reply::json(json!({ "delivered": outgoing.len() })))
            }
            ("POST", "/v1/presence") => {
                let v = req.json()?;
                let mut e = engine.lock().unwrap();
                e.set_user_present(v["present"].as_bool().unwrap_or(false));
                e.set_user_busy(v["busy"].as_bool().unwrap_or(false));
                // `focus` absent or null means unknown. Reports are stamped with
                // the brain's own clock, never one supplied by the sender.
                let focus = focus_from_json(&v["focus"]);
                e.set_focus(focus, clock());
                Ok(Reply::empty())
            }
            ("POST", "/v1/control") => {
                let v = req.json()?;
                engine
                    .lock()
                    .unwrap()
                    .set_paused(v["paused"].as_bool().unwrap_or(false));
                Ok(Reply::empty())
            }
            ("GET", "/v1/status") => {
                let e = engine.lock().unwrap();
                Ok(Reply::json(json!({
                    "energy": e.energy().value(),
                    "vitality": e.energy().vitality().name(),
                    "tokens_today": e.energy().tokens_today(),
                    "drives": e.drives().summary(),
                    "paused": e.is_paused(),
                })))
            }
            _ => Err(Reply::not_found()),
        })())
    }
}

pub fn system_clock() -> Arc<dyn Fn() -> i64 + Send + Sync> {
    Arc::new(local_now)
}

// ---------- hands ----------

/// The hands service. Answers 423 when killed, 403 when the red zones refuse
/// against the real focused window, 502 when the desktop fails.
pub fn hands_handler<D: kallisto_hands::Desktop + 'static>(
    hands: kallisto_hands::Hands<D>,
    clock: Arc<dyn Fn() -> i64 + Send + Sync>,
) -> impl Fn(Req) -> Reply + Send + Sync + 'static {
    use kallisto_hands::HandsError;
    let hands = Arc::new(hands);
    move |req: Req| {
        unwrap_reply((|| match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/healthz") => Ok(Reply::json(json!({ "ok": true }))),
            ("GET", "/v1/status") => Ok(Reply::json(json!({ "killed": hands.is_killed() }))),
            ("POST", "/v1/kill") => {
                let v = req.json()?;
                let killed = v["killed"]
                    .as_bool()
                    .ok_or_else(|| Reply::error(400, "missing boolean 'killed'"))?;
                hands.set_killed(killed);
                Ok(Reply::empty())
            }
            ("POST", "/v1/act") => {
                let v = req.json()?;
                let action = crate::clients::action_from_json(&v["action"])
                    .ok_or_else(|| Reply::error(400, "unreadable action"))?;
                match hands.act(&action, clock()) {
                    Ok(()) => Ok(Reply::empty()),
                    Err(HandsError::Killed) => Err(Reply::error(423, "killed")),
                    Err(HandsError::Refused(d)) => {
                        Err(Reply::error(403, format!("refused: {d:?}")))
                    }
                    Err(HandsError::Failed(e)) => Err(Reply::error(502, e)),
                }
            }
            _ => Err(Reply::not_found()),
        })())
    }
}

// ---------- gateway ----------

pub type Send2 = Arc<dyn Fn(&str, &str) -> Result<(), String> + Send + Sync>;

/// `send(channel, text)` delivers to "bubble" or "telegram".
pub fn gateway_handler(send: Send2) -> impl Fn(Req) -> Reply + Send + Sync + 'static {
    move |req: Req| {
        unwrap_reply((|| match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/healthz") => Ok(Reply::json(json!({ "ok": true }))),
            ("POST", "/v1/deliver") => {
                let v = req.json()?;
                send(field(&v, "channel")?, field(&v, "text")?)
                    .map_err(|e| Reply::error(502, e))?;
                Ok(Reply::empty())
            }
            _ => Err(Reply::not_found()),
        })())
    }
}
