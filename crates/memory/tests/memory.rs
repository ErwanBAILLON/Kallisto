use kallisto_memory::{Memory, DEFAULT_SELF};
use std::fs;

fn mem() -> (tempfile::TempDir, Memory) {
    let dir = tempfile::tempdir().unwrap();
    let m = Memory::open(dir.path()).unwrap();
    (dir, m)
}

#[test]
fn journal_appends_and_tails() {
    let (_d, m) = mem();
    for i in 0..5 {
        m.append_journal("2026-12-17", "10:0", &format!("ligne {i}")).unwrap();
    }
    let tail = m.journal_tail("2026-12-17", 2).unwrap();
    assert_eq!(tail, vec!["- 10:0 ligne 3", "- 10:0 ligne 4"]);
    assert!(m.journal_tail("2026-01-01", 5).unwrap().is_empty());
}

#[test]
fn journal_lines_never_contain_newlines() {
    let (_d, m) = mem();
    m.append_journal("2026-12-17", "10:00", "a\nb").unwrap();
    assert_eq!(m.journal_tail("2026-12-17", 9).unwrap(), vec!["- 10:00 a b"]);
}

#[test]
fn self_has_a_default_and_reads_user_edits() {
    let (d, m) = mem();
    assert_eq!(m.read_self().unwrap(), DEFAULT_SELF);
    fs::write(d.path().join("self.md"), "edite").unwrap();
    assert_eq!(m.read_self().unwrap(), "edite");
}

#[test]
fn proposals_never_touch_self_md() {
    let (d, m) = mem();
    fs::write(d.path().join("self.md"), "original").unwrap();
    m.write_proposal("2026-12-17", "+ je suis plus concise").unwrap();
    assert_eq!(m.read_self().unwrap(), "original");
    let p = fs::read_to_string(d.path().join("proposals/2026-12-17.md")).unwrap();
    assert!(p.contains("plus concise"));
}

#[test]
fn restarts_count_survives_reopening() {
    let (d, m) = mem();
    assert_eq!(m.bump_restarts().unwrap(), 1);
    assert_eq!(m.bump_restarts().unwrap(), 2);
    let again = Memory::open(d.path()).unwrap();
    assert_eq!(again.bump_restarts().unwrap(), 3);
}

#[test]
fn size_counts_every_file() {
    let (_d, m) = mem();
    let before = m.size_bytes().unwrap();
    m.append_lesson("2026-12-17", "ne pas insister").unwrap();
    assert!(m.size_bytes().unwrap() > before);
}

#[test]
fn compact_folds_old_days_into_a_weekly_file() {
    let (d, m) = mem();
    // 2026-10-05 is a Monday, ISO week 41; 2026-10-06 is the same week.
    for day in ["2026-10-05", "2026-10-06", "2026-12-16"] {
        m.append_journal(day, "10:00", "x").unwrap();
    }
    m.write_summary("2026-10-05", "lundi calme").unwrap();
    let n = m.compact("2026-12-17", 30).unwrap();
    assert_eq!(n, 2);
    let weekly = fs::read_to_string(d.path().join("weekly/2026-W41.md")).unwrap();
    assert!(weekly.contains("## 2026-10-05\nlundi calme"));
    assert!(weekly.contains("## 2026-10-06\n(pas de resume)"));
    assert!(!d.path().join("journal/2026-10-05.md").exists());
    assert!(!d.path().join("summaries/2026-10-05.md").exists());
    assert!(d.path().join("journal/2026-12-16.md").exists());
}
