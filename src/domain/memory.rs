//! The machine's RAM, and the rule that lets a model start on it.
//!
//! A model starts only when the RAM available holds what it declares, beside
//! what is kept for everything that is not a model and what the models
//! running already have declared and not taken yet: one still loading, or
//! one whose memory grows with its conversations. All figures are in MiB.

use std::fmt;

/// The `oom_score_adj` of a model's server: the highest the kernel takes, so
/// that the server is the first program stopped when the RAM runs out.
pub const FIRST_VICTIM: &str = "1000";

/// The RAM ai-ctl suggests to keep for everything that is not a model, on a
/// machine of `total_mib`: an eighth, rounded up to the GiB. It stays above
/// the tenth earlyoom acts at, so that a start is refused before a running
/// model is in danger.
pub fn suggested_reserve_mib(total_mib: u64) -> u32 {
    let gib = total_mib.div_ceil(8 * 1024);
    u32::try_from(gib * 1024).unwrap_or(u32::MAX)
}

/// What a start is checked against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    /// The RAM the model holds at its peak, its `ram_mib`.
    pub ram_mib: u32,
    /// The RAM kept for everything that is not a model, the inventory's
    /// `ram_reserve_mib`.
    pub reserve_mib: u32,
}

/// The RAM of a model that runs already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Share {
    pub model: String,
    /// What it declared when it started.
    pub ram_mib: u32,
    /// What it holds now, which the RAM available leaves out already.
    pub held_mib: u64,
}

impl Share {
    /// What it declared and has not taken yet; nothing once it holds more
    /// than it declared.
    pub fn pending_mib(&self) -> u64 {
        u64::from(self.ram_mib).saturating_sub(self.held_mib)
    }
}

/// The systemd scope a model's server runs in, a group of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    pub name: String,
    /// What the group may take, in MiB; no limit when absent.
    pub limit_mib: Option<u64>,
}

/// The name of the scope that the process `pid` starts `model` in. An
/// inventory's IDs hold only characters a unit's name takes.
pub fn scope_name(model: &str, pid: u32) -> String {
    format!("ai-ctl-{model}-{pid}.scope")
}

/// Whether `scope` is one [`scope_name`] gives the process `pid`, whatever
/// its model.
pub fn is_scope_of(scope: &str, pid: u32) -> bool {
    scope
        .strip_prefix("ai-ctl-")
        .and_then(|rest| rest.strip_suffix(&format!("-{pid}.scope")))
        .is_some_and(|model| !model.is_empty())
}

/// A start refused: the machine has too little RAM left for the model. Its
/// message lists the models still loading, so `Display` is written by hand.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub struct Refused {
    pub model: String,
    pub budget: Budget,
    pub available_mib: u64,
    /// What is left for the model, under its `ram_mib`.
    pub left_mib: u64,
    /// The models running already that have RAM still to take.
    pub pending: Vec<Share>,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "model `{}` needs {} MiB of RAM and {} MiB are left for it: {} MiB are available, \
             less the {} MiB kept for the rest of the machine (ram_reserve_mib)",
            self.model,
            self.budget.ram_mib,
            self.left_mib,
            self.available_mib,
            self.budget.reserve_mib
        )?;
        for (index, share) in self.pending.iter().enumerate() {
            let last = index + 1 == self.pending.len();
            write!(
                f,
                "{} the {} MiB `{}` has still to take",
                if last { " and" } else { "," },
                share.pending_mib(),
                share.model
            )?;
        }
        Ok(())
    }
}

/// Whether `model` may start with `available_mib` of RAM available beside
/// the models `running`: the RAM left for it, which bounds what it may take,
/// or why it may not.
pub fn admit(
    model: &str,
    budget: Budget,
    available_mib: u64,
    running: &[Share],
) -> Result<u64, Refused> {
    let pending: u64 = running.iter().map(Share::pending_mib).sum();
    let left_mib = available_mib
        .saturating_sub(u64::from(budget.reserve_mib))
        .saturating_sub(pending);
    if left_mib >= u64::from(budget.ram_mib) {
        return Ok(left_mib);
    }
    Err(Refused {
        model: model.to_owned(),
        budget,
        available_mib,
        left_mib,
        pending: running
            .iter()
            .filter(|share| share.pending_mib() > 0)
            .cloned()
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RESERVE: u32 = 8192;

    fn budget(ram_mib: u32) -> Budget {
        Budget {
            ram_mib,
            reserve_mib: RESERVE,
        }
    }

    fn share(model: &str, ram_mib: u32, held_mib: u64) -> Share {
        Share {
            model: model.to_owned(),
            ram_mib,
            held_mib,
        }
    }

    #[test]
    fn the_reserve_suggested_is_an_eighth_of_the_ram_rounded_up_to_the_gib() {
        // `MemTotal` as machines of 8, 16, 32 and 64 GiB give it.
        for (total_mib, reserve_mib) in [
            (7_700, 1024),
            (8_192, 1024),
            (8_193, 2048),
            (15_700, 2048),
            (31_900, 4096),
            (63_707, 8192),
        ] {
            assert_eq!(suggested_reserve_mib(total_mib), reserve_mib, "{total_mib}");
        }
    }

    #[test]
    fn earlyoom_acts_under_the_reserve_and_both_leave_room_for_a_model() {
        const EARLYOOM_PERCENT: u64 = 10;
        const DESKTOP_MIB: u64 = 5120;
        const MODEL_MIB: u64 = 8192;
        for total_mib in [15_700, 31_900, 63_707] {
            let reserve_mib = u64::from(suggested_reserve_mib(total_mib));
            assert!(reserve_mib * 100 > total_mib * EARLYOOM_PERCENT);
            assert!(total_mib - DESKTOP_MIB - reserve_mib >= MODEL_MIB);
        }
    }

    #[test]
    fn a_model_starts_when_what_is_left_holds_it_to_the_mib() {
        assert_eq!(admit("a", budget(11801), 19993, &[]), Ok(11801));
        let refused = admit("a", budget(11801), 19992, &[]).unwrap_err();
        assert_eq!(refused.left_mib, 11800);
        assert_eq!(refused.available_mib, 19992);
    }

    #[test]
    fn a_model_may_take_all_that_is_left_not_only_what_it_declares() {
        assert_eq!(admit("a", budget(7640), 45000, &[]), Ok(36808));
    }

    #[test]
    fn what_a_running_model_has_still_to_take_is_not_left() {
        let loading = share("b", 11801, 4601);
        assert_eq!(loading.pending_mib(), 7200);
        assert_eq!(
            admit("a", budget(7640), 23032, std::slice::from_ref(&loading)),
            Ok(7640)
        );
        let refused = admit("a", budget(7640), 23031, &[loading]).unwrap_err();
        assert_eq!(refused.left_mib, 7639);
    }

    #[test]
    fn a_model_past_what_it_declared_gives_no_ram_back() {
        let past = share("b", 4000, 9000);
        assert_eq!(past.pending_mib(), 0);
        assert_eq!(admit("a", budget(1000), 20000, &[past]), Ok(11808));
    }

    #[test]
    fn a_machine_under_its_reserve_has_nothing_left() {
        let refused = admit("a", budget(1), 5000, &[share("b", 3000, 0)]).unwrap_err();
        assert_eq!(refused.left_mib, 0);
    }

    #[test]
    fn a_scope_is_named_after_its_model_and_its_process() {
        assert_eq!(
            scope_name("qwen3.8-27b", 4242),
            "ai-ctl-qwen3.8-27b-4242.scope"
        );
    }

    #[test]
    fn a_scope_is_told_by_the_process_it_is_named_after() {
        assert!(is_scope_of(&scope_name("qwen3.8-27b", 4242), 4242));
        for (scope, pid) in [
            ("ai-ctl-qwen3.8-27b-4242.scope", 242),
            ("ai-ctl-4242.scope", 4242),
            ("ai-ctl--4242.scope", 4242),
            ("app-code-4242.scope", 4242),
            ("ai-ctl-qwen-4242.service", 4242),
        ] {
            assert!(!is_scope_of(scope, pid), "{scope} {pid}");
        }
    }

    #[test]
    fn a_refusal_names_what_the_model_needs_and_where_the_ram_goes() {
        let alone = admit("qwen", budget(11801), 12192, &[]).unwrap_err();
        assert_eq!(
            alone.to_string(),
            "model `qwen` needs 11801 MiB of RAM and 4000 MiB are left for it: 12192 MiB are \
             available, less the 8192 MiB kept for the rest of the machine (ram_reserve_mib)"
        );
        let beside = [
            share("b", 3000, 1000),
            share("c", 500, 600),
            share("d", 700, 0),
        ];
        let refused = admit("qwen", budget(11801), 12192, &beside).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "model `qwen` needs 11801 MiB of RAM and 1300 MiB are left for it: 12192 MiB are \
             available, less the 8192 MiB kept for the rest of the machine (ram_reserve_mib), \
             the 2000 MiB `b` has still to take and the 700 MiB `d` has still to take"
        );
    }
}
