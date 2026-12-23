//! earlyoom, the system's own tool that stops a program before the RAM runs
//! out: when it acts, read from the options it runs with, as earlyoom(1)
//! describes them at 1.9.0.

use std::fmt;

/// When earlyoom asks a program to stop.
#[derive(Debug, Clone, PartialEq)]
pub struct Trigger {
    pub available: Threshold,
    /// Whether it waits for the swap to fill too: the machine stalls before
    /// that, its RAM full.
    pub waits_for_swap: bool,
}

/// The RAM available under which earlyoom acts at the earliest: it turns a
/// size into a share of the whole RAM, then compares that share with the RAM
/// programs can use, which is less.
#[derive(Debug, Clone, PartialEq)]
pub enum Threshold {
    Percent(f64),
    Mib(f64),
    LowerOf { percent: f64, mib: f64 },
}

impl Threshold {
    /// In MiB, on a machine of `total_mib`.
    pub fn at_most_mib(&self, total_mib: u64) -> u64 {
        let share = |percent: f64| total_mib as f64 * percent / 100.0;
        let at_most = match *self {
            Self::Percent(percent) => share(percent),
            Self::Mib(mib) => mib,
            Self::LowerOf { percent, mib } => share(percent).min(mib),
        };
        at_most as u64
    }
}

impl fmt::Display for Threshold {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Percent(percent) => write!(f, "{percent} %"),
            Self::Mib(mib) => write!(f, "{} MiB", mib.floor()),
            Self::LowerOf { percent, mib } => {
                write!(f, "the lower of {percent} % and {} MiB", mib.floor())
            }
        }
    }
}

/// What guards the machine when another program fills its RAM.
#[derive(Debug, Clone, PartialEq)]
pub enum Earlyoom {
    Missing,
    /// Installed, and not running.
    Stopped,
    /// Running, and waiting for the swap to fill too.
    WaitsForSwap,
    /// Running on the RAM alone, under the RAM available it holds.
    Acts(Threshold),
}

impl Earlyoom {
    /// An earlyoom that runs with `args`.
    pub fn running(args: &[String]) -> Self {
        let trigger = trigger(args);
        if trigger.waits_for_swap {
            Self::WaitsForSwap
        } else {
            Self::Acts(trigger.available)
        }
    }

    /// Why the machine is not protected, after `earlyoom`; `None` when it is.
    pub fn flaw(&self) -> Option<&'static str> {
        match self {
            Self::Missing => Some("is not installed"),
            Self::Stopped => Some("does not run"),
            Self::WaitsForSwap => {
                Some("waits for the swap to fill too, when the machine has stalled")
            }
            Self::Acts(_) => None,
        }
    }
}

/// What earlyoom takes for a threshold it is not given, in percent.
const DEFAULT_PERCENT: f64 = 10.0;
/// The options followed by a value, but the four thresholds'.
const VALUED: &[&str] = &["-r", "-N", "-P", "--prefer", "--avoid", "--ignore"];

/// When earlyoom acts, run with `args`. It stops a program once the RAM
/// available and the free swap are both under their thresholds, each the
/// lower of a percentage and a size when both are given.
pub fn trigger(args: &[String]) -> Trigger {
    let mut values: [Option<&str>; 4] = [None; 4];
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        let threshold = ["-m", "-M", "-s", "-S"]
            .iter()
            .position(|option| arg.starts_with(option));
        match threshold {
            Some(index) if arg.len() > 2 => values[index] = Some(&arg[2..]),
            Some(index) => values[index] = args.next(),
            None if VALUED.contains(&arg) => {
                args.next();
            }
            None => {}
        }
    }
    // The second number of a pair is SIGKILL's threshold. earlyoom takes a
    // decimal number, and exits on a value that is none.
    let first = |value: &str| value.split(',').next().and_then(|n| n.parse::<f64>().ok());
    let [memory_percent, memory_kib, swap_percent, swap_kib] = values;
    let percent = memory_percent.and_then(first);
    let mib = memory_kib.and_then(first).map(|kib| kib / 1024.0);
    let available = match (percent, mib) {
        (Some(percent), Some(mib)) => Threshold::LowerOf { percent, mib },
        (None, Some(mib)) => Threshold::Mib(mib),
        (percent, None) => Threshold::Percent(percent.unwrap_or(DEFAULT_PERCENT)),
    };
    let ignores_swap = swap_kib.is_none()
        && swap_percent
            .and_then(first)
            .is_some_and(|percent| percent >= 100.0);
    Trigger {
        available,
        waits_for_swap: !ignores_swap,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(args: &str) -> Trigger {
        let args: Vec<String> = args.split(' ').map(str::to_owned).collect();
        trigger(&args)
    }

    /// What a message tells of `args`, and whether the swap must fill.
    fn told(args: &str) -> (String, bool) {
        let trigger = read(args);
        (trigger.available.to_string(), trigger.waits_for_swap)
    }

    fn expected(available: &str, waits_for_swap: bool) -> (String, bool) {
        (available.to_owned(), waits_for_swap)
    }

    #[test]
    fn a_threshold_is_the_lower_of_its_share_of_the_machine_and_its_size() {
        let at_most = |args| read(args).available.at_most_mib(15_700);
        assert_eq!(at_most("-m 10,6"), 1570);
        assert_eq!(at_most("-M 5242880,3145728"), 5120);
        assert_eq!(at_most("-m 4 -M 409600"), 400);
        assert_eq!(at_most("-m 1 -M 409600"), 157);
        assert_eq!(at_most("-s 100"), 1570);
    }

    #[test]
    fn the_options_ai_ctl_gives_act_on_the_ram_alone() {
        assert_eq!(
            told("-r 0 -m 10,6 -s 100,100 --avoid ^(qemu-.*|code.*|dnf)$"),
            expected("10 %", false)
        );
    }

    #[test]
    fn fedoras_options_wait_for_the_swap() {
        // `/etc/default/earlyoom` of earlyoom-1.9.0-2.fc44, its lists of
        // names cut.
        assert_eq!(
            told("-r 0 -m 4 -M 409600 --prefer ^(Web)$ --avoid ^(dnf|sway)$"),
            expected("the lower of 4 % and 400 MiB", true)
        );
    }

    #[test]
    fn without_options_both_thresholds_are_ten_percent() {
        assert_eq!(told(""), expected("10 %", true));
    }

    #[test]
    fn the_swap_is_ignored_only_at_a_hundred_percent_and_without_a_size() {
        assert!(read("-s 99").waits_for_swap);
        assert!(!read("-s 100").waits_for_swap);
        assert!(!read("-s100").waits_for_swap);
        assert!(read("-s 100 -S 1024").waits_for_swap);
        // The last one given counts.
        assert!(read("-s 100 -s 10").waits_for_swap);
        assert!(read("-s nonsense").waits_for_swap);
    }

    #[test]
    fn a_threshold_with_decimals_is_read_as_earlyoom_reads_it() {
        // earlyoom 1.9.0 takes a decimal number for each threshold.
        assert!(!read("-s 100.0").waits_for_swap);
        assert!(!read("-s100.0").waits_for_swap);
        assert!(!read("-s 100.0,100.0").waits_for_swap);
        assert!(read("-s 99.99").waits_for_swap);
        assert_eq!(told("-M 5242880.5 -s 100"), expected("5120 MiB", false));
        assert_eq!(told("-M5242880.5,3145728.5"), expected("5120 MiB", true));
        assert_eq!(told("-M 1023.9"), expected("0 MiB", true));
        assert_eq!(
            told("-m 4.5 -M 409600.0"),
            expected("the lower of 4.5 % and 400 MiB", true)
        );
    }

    #[test]
    fn an_options_value_is_not_read_as_an_option() {
        assert_eq!(told("--avoid -m 4 -m 7"), expected("7 %", true));
        assert_eq!(told("-N -s -m 5"), expected("5 %", true));
        // This one takes no value.
        assert_eq!(told("--sort-by-rss -m 5"), expected("5 %", true));
    }

    #[test]
    fn only_an_earlyoom_that_acts_on_the_ram_protects_the_machine() {
        assert_eq!(Earlyoom::Missing.flaw(), Some("is not installed"));
        assert_eq!(Earlyoom::Stopped.flaw(), Some("does not run"));
        let running = |args: &str| {
            let args: Vec<String> = args.split(' ').map(str::to_owned).collect();
            Earlyoom::running(&args)
        };
        assert_eq!(running("-m 4"), Earlyoom::WaitsForSwap);
        assert_eq!(
            running("-m 4").flaw(),
            Some("waits for the swap to fill too, when the machine has stalled")
        );
        assert_eq!(
            running("-m 4 -s 100"),
            Earlyoom::Acts(Threshold::Percent(4.0))
        );
        assert_eq!(running("-m 4 -s 100").flaw(), None);
    }
}
