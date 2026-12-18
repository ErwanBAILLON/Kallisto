//! Differential test: the real policy against a three-line reference model,
//! over tens of thousands of pseudo-random requests (fixed seed, repeatable).

use kallisto_policy::{Context, DenyReason, Policy, Request, SpeechPolicy, Verdict};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn reference(day_state: &mut (i64, u32), req: &Request, ctx: &Context) -> Verdict {
    if ctx.day != day_state.0 {
        *day_state = (ctx.day, 0);
    }
    match req {
        Request::Note | Request::Say { spontaneous: false } => Verdict::Allow,
        Request::Act { .. } => unreachable!("the speech model never generates acts"),
        Request::Say { spontaneous: true } => {
            let quiet = ctx.hour_local >= 23 || ctx.hour_local < 8;
            if quiet {
                Verdict::Deny(DenyReason::QuietHours)
            } else if ctx.user_busy {
                Verdict::Deny(DenyReason::UserBusy)
            } else if day_state.1 >= 2 {
                Verdict::Deny(DenyReason::DailyLimit)
            } else {
                day_state.1 += 1;
                Verdict::Allow
            }
        }
    }
}

#[test]
fn the_policy_agrees_with_the_reference_model_on_50000_random_requests() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut policy = Policy::new(SpeechPolicy::default());
    let mut model = (i64::MIN, 0u32);
    let (mut allowed_spontaneous, mut denied) = (0, 0);
    for i in 0..50_000 {
        let req = match rng.below(3) {
            0 => Request::Note,
            1 => Request::Say { spontaneous: false },
            _ => Request::Say { spontaneous: true },
        };
        // Days mostly advance but sometimes jump back, to exercise resets.
        let ctx = Context {
            day: (i / 40) as i64 + if rng.below(50) == 0 { -3 } else { 0 },
            hour_local: rng.below(24) as u32,
            user_busy: rng.below(5) == 0,
        };
        let got = policy.check(&req, &ctx);
        let want = reference(&mut model, &req, &ctx);
        assert_eq!(got, want, "request #{i}: {req:?} {ctx:?}");
        match (&req, got) {
            (Request::Say { spontaneous: true }, Verdict::Allow) => allowed_spontaneous += 1,
            (_, Verdict::Deny(_)) => denied += 1,
            _ => {}
        }
    }
    // The run must actually have exercised both outcomes.
    assert!(
        allowed_spontaneous > 100 && denied > 1000,
        "{allowed_spontaneous} / {denied}"
    );
}
