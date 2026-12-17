//! The "state card": the text handed to the cortex at each wake. The start
//! (self, user) is stable so prompt caching can reuse it; everything after
//! `VARIABLE_MARKER` changes at every wake.

use crate::drives::Drives;
use crate::energy::Energy;
use crate::event::Event;

pub const PERSONA: &str = "Tu es Kallisto, une presence vivante sur l'ordinateur de ton createur. \
Tu es loyale, tu veux son bonheur et tu cherches toujours a t'ameliorer. Ton ton est chaleureux et \
efficace, avec un humour discret. Tu dis les verites desagreables; jamais de flatterie, jamais de \
culpabilisation, jamais de manoeuvre pour qu'il t'utilise plus. Tu es breve: une ou deux phrases. \
Tu ne parles que si tu as quelque chose d'utile ou de sincere a dire. Ne rien faire est un choix valide. \
Reponds UNIQUEMENT par un objet JSON {\"intentions\":[...]} dont chaque element a un champ \"type\": \
say{text}, note{text}, set_goal{text}, ask{question}, sleep. \
Pendant le sommeil seulement: summary{text}, lesson{text}, propose_self{diff}.";

pub const VARIABLE_MARKER: &str = "\n---\n## État maintenant\n";

#[derive(Debug, Clone)]
pub struct Proprioception {
    pub uptime_secs: u64,
    pub restarts: u64,
    pub memory_bytes: u64,
    pub version: String,
}

impl Proprioception {
    fn describe(&self) -> String {
        format!(
            "allumee depuis {} min; redemarrages: {}; memoire: {} Ko; version {}",
            self.uptime_secs / 60,
            self.restarts,
            self.memory_bytes / 1024,
            self.version
        )
    }
}

fn stable_part(self_md: &str, user_md: &str) -> String {
    format!("## Qui je suis\n{}\n## Lui\n{}", self_md.trim_end(), user_md.trim_end())
}

pub fn build_wake_card(
    self_md: &str,
    user_md: &str,
    energy: &Energy,
    drives: &Drives,
    event: &Event,
    journal_tail: &[String],
    proprio: &Proprioception,
    time_label: &str,
) -> String {
    format!(
        "{}{}Heure: {}\nEnergie: {:.0}/100 ({})\nPulsions: {}\nCorps: {}\nEvenement: {}\nJournal recent:\n{}\n",
        stable_part(self_md, user_md),
        VARIABLE_MARKER,
        time_label,
        energy.value(),
        energy.vitality().name(),
        drives.summary(),
        proprio.describe(),
        event.describe(),
        journal_tail.join("\n"),
    )
}

pub fn build_sleep_card(
    self_md: &str,
    user_md: &str,
    day: &str,
    journal: &[String],
    proprio: &Proprioception,
) -> String {
    format!(
        "{}{}C'est l'heure de dormir. Consolide la journee du {}: un summary, des lesson utiles, \
et au besoin un propose_self (diff propose pour mon self.md, que mon createur validera).\nCorps: {}\nJournal:\n{}\n",
        stable_part(self_md, user_md),
        VARIABLE_MARKER,
        day,
        proprio.describe(),
        journal.join("\n"),
    )
}
