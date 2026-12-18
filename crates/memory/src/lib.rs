//! Kallisto's memory: plain Markdown files under one root directory,
//! readable and editable by the user, versionable with git.
//!
//! Layout: `journal/DAY.md`, `summaries/DAY.md`, `weekly/YYYY-Www.md`,
//! `proposals/DAY.md`, `self.md`, `lessons.md`, `people/user.md`, `meta.json`.
//! `DAY` is always `YYYY-MM-DD`.

use chrono::{Datelike, NaiveDate};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const DEFAULT_SELF: &str = "Je suis Kallisto. Je vis sur cet ordinateur et dans le homelab. \
Je suis fidele a mon createur, je veux son bonheur et je cherche toujours a m'ameliorer.\n";
pub const DEFAULT_USER: &str = "(rien encore: je ne le connais pas bien)\n";

/// A day is exactly `YYYY-MM-DD` and a real date. Days become file names, so
/// anything else (`../x`, `2026-1-5`, empty) is refused before touching disk.
fn check_day(day: &str) -> io::Result<()> {
    let ok = day.len() == 10 && NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok();
    if ok {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid day {day:?}, expected YYYY-MM-DD"),
        ))
    }
}

/// Tokens spent on a day, and the energy left.
#[derive(Debug, Clone, PartialEq)]
pub struct Usage {
    pub day: String,
    pub tokens: u64,
    pub energy: f64,
}

#[derive(Debug, Clone)]
pub struct Memory {
    root: PathBuf,
}

impl Memory {
    /// Open (and create if needed) a memory directory.
    pub fn open(root: impl Into<PathBuf>) -> io::Result<Self> {
        let root = root.into();
        for d in ["journal", "summaries", "weekly", "proposals", "people"] {
            fs::create_dir_all(root.join(d))?;
        }
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Append one line to the journal of `day`, prefixed by `time` (HH:MM).
    pub fn append_journal(&self, day: &str, time: &str, line: &str) -> io::Result<()> {
        check_day(day)?;
        let path = self.root.join("journal").join(format!("{day}.md"));
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        writeln!(f, "- {time} {}", line.replace('\n', " "))
    }

    /// The last `max_lines` lines of the journal of `day` (empty if none).
    pub fn journal_tail(&self, day: &str, max_lines: usize) -> io::Result<Vec<String>> {
        check_day(day)?;
        let path = self.root.join("journal").join(format!("{day}.md"));
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(e),
        };
        let lines: Vec<String> = text.lines().map(str::to_owned).collect();
        let start = lines.len().saturating_sub(max_lines);
        Ok(lines[start..].to_vec())
    }

    pub fn read_self(&self) -> io::Result<String> {
        read_or(&self.root.join("self.md"), DEFAULT_SELF)
    }

    pub fn read_user(&self) -> io::Result<String> {
        read_or(&self.root.join("people").join("user.md"), DEFAULT_USER)
    }

    pub fn append_lesson(&self, day: &str, text: &str) -> io::Result<()> {
        check_day(day)?;
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.root.join("lessons.md"))?;
        writeln!(f, "- {day}: {}", text.replace('\n', " "))
    }

    pub fn write_summary(&self, day: &str, text: &str) -> io::Result<()> {
        check_day(day)?;
        fs::write(self.root.join("summaries").join(format!("{day}.md")), text)
    }

    /// Store a proposed change to `self.md`. It never edits `self.md`
    /// itself: the user reviews and applies it.
    pub fn write_proposal(&self, day: &str, diff: &str) -> io::Result<PathBuf> {
        check_day(day)?;
        let path = self.root.join("proposals").join(format!("{day}.md"));
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)?;
        writeln!(f, "{diff}\n")?;
        Ok(path)
    }

    /// Increment and return the restart counter kept in `meta.json`.
    pub fn bump_restarts(&self) -> io::Result<u64> {
        let path = self.root.join("meta.json");
        let current = fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| v["restarts"].as_u64())
            .unwrap_or(0);
        let next = current + 1;
        fs::write(path, serde_json::json!({ "restarts": next }).to_string())?;
        Ok(next)
    }

    /// What she has spent today, kept across restarts so that restarting her
    /// never resets the daily cap.
    pub fn read_usage(&self) -> io::Result<Option<Usage>> {
        let text = match fs::read_to_string(self.root.join("usage.json")) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let v: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        Ok(
            match (
                v["day"].as_str(),
                v["tokens"].as_u64(),
                v["energy"].as_f64(),
            ) {
                (Some(day), Some(tokens), Some(energy)) => Some(Usage {
                    day: day.to_owned(),
                    tokens,
                    energy,
                }),
                _ => None,
            },
        )
    }

    pub fn write_usage(&self, u: &Usage) -> io::Result<()> {
        check_day(&u.day)?;
        let tmp = self.root.join("usage.json.tmp");
        fs::write(
            &tmp,
            serde_json::json!({ "day": u.day, "tokens": u.tokens, "energy": u.energy }).to_string(),
        )?;
        fs::rename(tmp, self.root.join("usage.json"))
    }

    /// Total size in bytes of every file under the root.
    pub fn size_bytes(&self) -> io::Result<u64> {
        fn walk(p: &Path) -> io::Result<u64> {
            let mut total = 0;
            for entry in fs::read_dir(p)? {
                let entry = entry?;
                let meta = entry.metadata()?;
                total += if meta.is_dir() {
                    walk(&entry.path())?
                } else {
                    meta.len()
                };
            }
            Ok(total)
        }
        walk(&self.root)
    }

    /// Fold journals older than `keep_days` into weekly files made of the
    /// day summaries, then delete the raw journal and summary. Returns the
    /// number of days compacted.
    pub fn compact(&self, today: &str, keep_days: i64) -> io::Result<usize> {
        let today = NaiveDate::parse_from_str(today, "%Y-%m-%d")
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        let mut count = 0;
        for entry in fs::read_dir(self.root.join("journal"))? {
            let path = entry?.path();
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()).map(str::to_owned) else {
                continue;
            };
            let Ok(date) = NaiveDate::parse_from_str(&stem, "%Y-%m-%d") else {
                continue;
            };
            if (today - date).num_days() <= keep_days {
                continue;
            }
            let iso = date.iso_week();
            let weekly =
                self.root
                    .join("weekly")
                    .join(format!("{}-W{:02}.md", iso.year(), iso.week()));
            let summary_path = self.root.join("summaries").join(format!("{stem}.md"));
            let summary =
                fs::read_to_string(&summary_path).unwrap_or_else(|_| "(pas de resume)".into());
            let mut f = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(weekly)?;
            writeln!(f, "## {stem}\n{}\n", summary.trim_end())?;
            fs::remove_file(&path)?;
            let _ = fs::remove_file(summary_path);
            count += 1;
        }
        Ok(count)
    }
}

fn read_or(path: &Path, default: &str) -> io::Result<String> {
    match fs::read_to_string(path) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(default.to_owned()),
        Err(e) => Err(e),
    }
}
