use crate::card::{build_sleep_card, build_wake_card, Proprioception, WakeInputs};
use crate::drives::Drives;
use crate::energy::{Energy, EnergyConfig, Vitality};
use crate::event::Event;
use crate::ports::{HandsPort, MemoryPort, PolicyPort};
use crate::scheduler::{Decision, Scheduler, SchedulerConfig};
use kallisto_cortex::{ActSpec, Cortex, Intention};
use kallisto_memory::Usage;
use kallisto_policy::{
    scrub_secrets, ActDeny, Action, Blacklist, Context, DenyReason, Focus, Request, Verdict,
};
use std::io;

#[derive(Debug, Clone)]
pub struct Config {
    pub energy: EnergyConfig,
    pub scheduler: SchedulerConfig,
    /// Local hour at which the nightly consolidation runs.
    pub sleep_hour: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            energy: EnergyConfig::default(),
            scheduler: SchedulerConfig::default(),
            sleep_hour: 3,
        }
    }
}

/// Where a message to the user should go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outgoing {
    Bubble(String),
    Telegram(String),
}

pub fn day_string(now: i64) -> String {
    format_ts(now, "%Y-%m-%d")
}

pub fn time_string(now: i64) -> String {
    format_ts(now, "%H:%M")
}

fn format_ts(now: i64, fmt: &str) -> String {
    chrono::DateTime::from_timestamp(now, 0)
        .map(|d| d.format(fmt).to_string())
        .unwrap_or_else(|| "?".into())
}

/// Local epoch seconds: the Unix time plus the local UTC offset, so that
/// day boundaries and hours of the day are the user's.
pub fn local_now() -> i64 {
    let n = chrono::Local::now();
    n.timestamp() + i64::from(n.offset().local_minus_utc())
}

fn hour_of(now: i64) -> u32 {
    (now.rem_euclid(86_400) / 3600) as u32
}

/// A focus report older than this is treated as unknown: she does not act
/// on a window she last saw a while ago.
pub const FOCUS_MAX_AGE_SECS: i64 = 30;

fn to_action(spec: ActSpec) -> Action {
    match spec {
        ActSpec::Click { x, y } => Action::Click { x, y },
        ActSpec::Type { text } => Action::Type { text },
        ActSpec::Key { combo } => Action::Key { combo },
        ActSpec::Scroll { dy } => Action::Scroll { dy },
    }
}

pub struct Engine<C: Cortex, M: MemoryPort, P: PolicyPort> {
    cortex: C,
    memory: M,
    energy: Energy,
    drives: Drives,
    scheduler: Scheduler,
    policy: P,
    sleep_hour: u32,
    paused: bool,
    user_present: bool,
    user_busy: bool,
    started_at: i64,
    restarts: u64,
    last_sleep_day: Option<i64>,
    hands: Option<Box<dyn HandsPort + Send>>,
    focus: Option<(Focus, i64)>,
    blacklist: Blacklist,
}

impl<C: Cortex, M: MemoryPort, P: PolicyPort> Engine<C, M, P> {
    pub fn new(cortex: C, memory: M, policy: P, cfg: Config, now: i64) -> io::Result<Self> {
        let restarts = memory.bump_restarts()?;
        let mut energy = Energy::new(cfg.energy, now);
        // Pick up today's spending where the last run left it.
        if let Ok(Some(u)) = memory.read_usage() {
            if u.day == day_string(now) {
                energy.resume(u.tokens, u.energy);
            }
        }
        Ok(Self {
            cortex,
            memory,
            energy,
            drives: Drives::new(now),
            scheduler: Scheduler::new(cfg.scheduler),
            policy,
            sleep_hour: cfg.sleep_hour,
            paused: false,
            user_present: false,
            user_busy: false,
            started_at: now,
            restarts,
            last_sleep_day: None,
            hands: None,
            focus: None,
            blacklist: Blacklist::default(),
        })
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        // The hands follow the pause: stopping her stops them immediately.
        if let Some(h) = &self.hands {
            h.kill(paused);
        }
    }
    pub fn set_hands(&mut self, hands: Box<dyn HandsPort + Send>) {
        self.hands = Some(hands);
    }
    /// The window that has the focus, as the sensor last saw it.
    pub fn set_focus(&mut self, focus: Option<Focus>, now: i64) {
        self.focus = focus.map(|f| (f, now));
    }
    pub fn set_blacklist(&mut self, blacklist: Blacklist) {
        self.blacklist = blacklist;
    }

    fn fresh_focus(&self, now: i64) -> Option<&Focus> {
        self.focus
            .as_ref()
            .filter(|(_, at)| now - at <= FOCUS_MAX_AGE_SECS)
            .map(|(f, _)| f)
    }

    /// What the model is allowed to know about the screen.
    fn screen_line(&self, now: i64) -> String {
        match self.fresh_focus(now) {
            Some(f) => self.blacklist.redact(f),
            None => "inconnue".to_owned(),
        }
    }
    pub fn set_user_present(&mut self, present: bool) {
        self.user_present = present;
    }
    pub fn set_user_busy(&mut self, busy: bool) {
        self.user_busy = busy;
    }
    pub fn energy(&self) -> &Energy {
        &self.energy
    }
    pub fn drives(&self) -> &Drives {
        &self.drives
    }
    pub fn cortex(&self) -> &C {
        &self.cortex
    }
    pub fn memory(&self) -> &M {
        &self.memory
    }

    fn save_usage(&self, now: i64) {
        let u = Usage {
            day: day_string(now),
            tokens: self.energy.tokens_today(),
            energy: self.energy.value(),
        };
        if let Err(e) = self.memory.write_usage(&u) {
            eprintln!("kallisto: could not save the usage: {e}");
        }
    }

    fn log(&self, now: i64, line: &str) {
        // Nothing that looks like a secret is ever written down.
        let line = scrub_secrets(line);
        if let Err(e) = self
            .memory
            .append_journal(&day_string(now), &time_string(now), &line)
        {
            eprintln!("kallisto: journal write failed: {e}");
        }
    }

    fn proprio(&self, now: i64) -> Proprioception {
        Proprioception {
            uptime_secs: (now - self.started_at).max(0) as u64,
            restarts: self.restarts,
            memory_bytes: self.memory.size_bytes().unwrap_or(0),
            version: env!("CARGO_PKG_VERSION").to_owned(),
        }
    }

    fn route(&self, text: String) -> Outgoing {
        if self.user_present {
            Outgoing::Bubble(text)
        } else {
            Outgoing::Telegram(text)
        }
    }

    /// Feed one event. Returns the messages to deliver to the user.
    pub fn handle(&mut self, event: Event, now: i64) -> Vec<Outgoing> {
        self.energy.tick(now);
        self.drives.tick(now);
        self.drives.apply(&event);
        if self.paused {
            return vec![];
        }
        if self
            .scheduler
            .decide(&self.energy, &self.drives, &event, now)
            != Decision::Wake
        {
            return vec![];
        }
        let (dominant, _) = self.drives.dominant();
        let self_md = self.memory.read_self().unwrap_or_default();
        let user_md = self.memory.read_user().unwrap_or_default();
        let journal_tail = self
            .memory
            .journal_tail(&day_string(now), 30)
            .unwrap_or_default();
        let proprio = self.proprio(now);
        let time_label = time_string(now);
        let screen = self.screen_line(now);
        let card = build_wake_card(&WakeInputs {
            self_md: &self_md,
            user_md: &user_md,
            energy: &self.energy,
            drives: &self.drives,
            event: &event,
            journal_tail: &journal_tail,
            proprio: &proprio,
            time_label: &time_label,
            screen: &screen,
        });
        self.scheduler.record_wake(now);
        let thought = match self.cortex.think(&card) {
            Ok(t) => t,
            Err(e) => {
                self.log(now, &format!("erreur du cortex: {e}"));
                return vec![];
            }
        };
        self.energy.spend(thought.tokens_used);
        self.scheduler.observe_tokens(thought.tokens_used);
        self.save_usage(now);
        self.log(
            now,
            &format!("reveil ({}), pulsion {}", event.describe(), dominant.name()),
        );
        if !event.is_urgent() {
            self.drives.satisfy(dominant);
        }
        let mut out = vec![];
        // Acts run first, and she only learns the outcome now. Whatever she said
        // in this same breath was written before it was known: if an act did not
        // go through, her words are replaced by the facts, never shown as said.
        let (acts, rest): (Vec<_>, Vec<_>) = thought
            .intentions
            .into_iter()
            .partition(|i| matches!(i, Intention::Act { .. }));
        let mut failure: Option<String> = None;
        for intention in acts {
            if let Intention::Act { action } = intention {
                let ctx = self.context(now);
                if let Err(why) = self.act(to_action(action), &ctx, now) {
                    failure.get_or_insert(why);
                }
            }
        }
        let mut told = false;
        for intention in rest {
            match (&failure, intention) {
                (Some(why), Intention::Say { .. } | Intention::Ask { .. }) => {
                    if !told {
                        told = true;
                        self.apply(
                            Intention::Say {
                                text: format!("Je n'ai pas pu le faire : {why}."),
                            },
                            &event,
                            now,
                            &mut out,
                        );
                    }
                }
                (_, intention) => self.apply(intention, &event, now, &mut out),
            }
        }
        out
    }

    fn context(&self, now: i64) -> Context {
        Context {
            day: now.div_euclid(86_400),
            hour_local: hour_of(now),
            user_busy: self.user_busy,
        }
    }

    fn apply(&mut self, intention: Intention, event: &Event, now: i64, out: &mut Vec<Outgoing>) {
        let ctx = Context {
            day: now.div_euclid(86_400),
            hour_local: hour_of(now),
            user_busy: self.user_busy,
        };
        match intention {
            Intention::Say { text: t } | Intention::Ask { question: t } => {
                let req = Request::Say {
                    spontaneous: !event.is_urgent(),
                };
                match self.policy.check(&req, &ctx) {
                    Verdict::Allow => {
                        self.log(now, &format!("dit: {t}"));
                        self.drives.satisfy(crate::drives::Drive::Bond);
                        out.push(self.route(t));
                    }
                    Verdict::Deny(reason) => self.log(now, &format!("se tait ({reason:?}): {t}")),
                }
            }
            Intention::Note { text } => {
                if self.policy.check(&Request::Note, &ctx) == Verdict::Allow {
                    self.log(now, &format!("note: {text}"));
                }
            }
            // Acts are run by the caller, before any speech (see `wake`).
            Intention::Act { .. } => {}
            Intention::SetGoal { text } => self.log(now, &format!("but: {text}")),
            Intention::Sleep => self.log(now, "dort un peu"),
            // Consolidation intentions only make sense while sleeping.
            Intention::Summary { .. }
            | Intention::Lesson { .. }
            | Intention::ProposeSelf { .. } => {}
        }
    }

    /// Try an action. `Err` carries a short plain-French reason for the user.
    fn act(&mut self, action: Action, ctx: &Context, now: i64) -> Result<(), String> {
        let what = action.describe();
        let req = Request::Act {
            action: action.clone(),
            focus: self.fresh_focus(now).cloned(),
            at: now,
        };
        match self.policy.check(&req, ctx) {
            Verdict::Allow => match &self.hands {
                None => {
                    self.log(now, &format!("pas de mains: {what}"));
                    Err("je n'ai pas de mains actives".into())
                }
                Some(h) => match h.perform(&action) {
                    Ok(()) => {
                        self.log(now, &format!("agit: {what}"));
                        Ok(())
                    }
                    Err(e) => {
                        self.log(now, &format!("action ratee ({what}): {e}"));
                        Err(if e.contains("killed") {
                            "l'arrêt d'urgence est enclenché".into()
                        } else if e.contains("refused") {
                            "les règles l'ont refusé au dernier moment".into()
                        } else {
                            "l'action a échoué".into()
                        })
                    }
                },
            },
            // The journal never records the text she tried to type.
            Verdict::Deny(reason) => {
                self.log(now, &format!("refus d'agir ({reason:?}): {what}"));
                Err(deny_text(&reason).into())
            }
        }
    }

    /// Run the nightly consolidation if due (at `sleep_hour`, or when
    /// exhausted), at most once per day. Returns true when it ran.
    pub fn sleep_if_due(&mut self, now: i64) -> bool {
        self.energy.tick(now);
        let today = now.div_euclid(86_400);
        let at_hour = hour_of(now) == self.sleep_hour;
        let exhausted = self.energy.vitality() == Vitality::Asleep;
        if self.paused
            || self.last_sleep_day == Some(today)
            || !(at_hour || exhausted)
            || !self
                .energy
                .within_daily_cap(self.scheduler.est_tokens(self.energy.daily_token_cap()))
        {
            return false;
        }
        self.last_sleep_day = Some(today);
        // At night we consolidate yesterday; when exhausted, today so far.
        let target = if at_hour { now - 86_400 } else { now };
        let target_day = day_string(target);
        let card = build_sleep_card(
            &self.memory.read_self().unwrap_or_default(),
            &self.memory.read_user().unwrap_or_default(),
            &target_day,
            &self
                .memory
                .journal_tail(&target_day, 150)
                .unwrap_or_default(),
            &self.proprio(now),
        );
        let thought = match self.cortex.think(&card) {
            Ok(t) => t,
            Err(e) => {
                self.log(now, &format!("sommeil rate: {e}"));
                return false;
            }
        };
        self.energy.spend(thought.tokens_used);
        self.scheduler.observe_tokens(thought.tokens_used);
        self.save_usage(now);
        let mut kept = 0;
        for intention in thought.intentions {
            let res = match intention {
                Intention::Summary { text } => self.memory.write_summary(&target_day, &text),
                Intention::Lesson { text } => self.memory.append_lesson(&target_day, &text),
                Intention::ProposeSelf { diff } => self.memory.write_proposal(&target_day, &diff),
                _ => continue,
            };
            match res {
                Ok(()) => kept += 1,
                Err(e) => eprintln!("kallisto: memory write failed: {e}"),
            }
        }
        self.energy.restore(40.0);
        self.save_usage(now);
        if let Err(e) = self.memory.compact(&day_string(now), 30) {
            eprintln!("kallisto: compaction failed: {e}");
        }
        self.log(
            now,
            &format!("sommeil: {kept} element(s) consolides pour {target_day}"),
        );
        true
    }
}

/// The refusal in words the user can read.
fn deny_text(reason: &DenyReason) -> &'static str {
    match reason {
        DenyReason::QuietHours => "ce sont mes heures calmes",
        DenyReason::UserBusy => "tu es en train d'utiliser l'ordinateur",
        DenyReason::DailyLimit => "ma limite du jour est atteinte",
        DenyReason::Unavailable => "mes garde-fous ne répondent pas",
        DenyReason::Act(a) => match a {
            ActDeny::AppNotAllowed => "le programme au premier plan n'est pas autorisé",
            ActDeny::ClickOutside => "le clic tombait hors de la fenêtre vérifiée",
            ActDeny::Disabled => "mes mains sont désactivées",
            ActDeny::QuietHours => "ce sont mes heures calmes",
            ActDeny::UserBusy => "tu es en train d'utiliser l'ordinateur",
            ActDeny::NoFocus => "je ne vois pas quelle fenêtre est au premier plan",
            ActDeny::Blacklisted => "la fenêtre est sur ma liste noire",
            ActDeny::RateLimit => "j'ai atteint ma limite par minute",
            ActDeny::DailyLimit => "j'ai atteint ma limite du jour",
            ActDeny::UnsafeAction => "cette action n'est jamais permise",
        },
    }
}
