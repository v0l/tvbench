use std::time::Duration;

use crate::autoboot::Autoboot;
use crate::machine::{BootEnv, Effect, Layout, Slot, State};
use crate::trial::{TrialGuard, Verdict};

pub const TRIAL_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    Complete { version: String, draws_frame: bool },
    Partial,
}

#[derive(Clone, Debug)]
pub struct Bundle {
    pub version: String,
    pub signer: String,
    pub corrupt: bool,
    pub draws_frame: bool,
}

impl Bundle {
    pub fn good(version: &str, signer: &str) -> Bundle {
        Bundle {
            version: version.to_string(),
            signer: signer.to_string(),
            corrupt: false,
            draws_frame: true,
        }
    }

    pub fn launcher_exits_at_start(version: &str, signer: &str) -> Bundle {
        Bundle {
            draws_frame: false,
            ..Bundle::good(version, signer)
        }
    }

    pub fn hangs_before_first_frame(version: &str, signer: &str) -> Bundle {
        Bundle {
            draws_frame: false,
            ..Bundle::good(version, signer)
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum InstallError {
    WrongKey,
    Corrupt,
    PowerLost,
    TrialPending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    DuringWrite,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Committed,
    Stable,
    TimedOutAndRebooted,
    DidNotStart,
    StuckOnBadDefault,
}

#[derive(Clone, Debug)]
pub struct Boot {
    pub slot: Slot,
    pub trial: bool,
    pub outcome: Outcome,
}

pub struct Device {
    pub autoboot_file: String,
    pub tryboot_pending: bool,
    pub clock: Duration,
    pub frame_delay: Duration,
    pub lose_next_autoboot_write: bool,
    running: (u32, bool),
    slots: [Content; 2],
    trusted: String,
    layout: Layout,
}

impl Device {
    pub fn new(version: &str, trusted: &str) -> Device {
        let image = Content::Complete {
            version: version.to_string(),
            draws_frame: true,
        };
        Device {
            autoboot_file: Autoboot {
                default: 2,
                tryboot: 3,
            }
            .render(),
            tryboot_pending: false,
            clock: Duration::ZERO,
            frame_delay: Duration::from_secs(8),
            lose_next_autoboot_write: false,
            running: (2, false),
            slots: [image.clone(), image],
            trusted: trusted.to_string(),
            layout: Layout::default(),
        }
    }

    pub fn slot(&self, slot: Slot) -> &Content {
        &self.slots[index(slot)]
    }

    pub fn slot_state(&self, slot: Slot) -> State {
        let (partition, tryboot) = self.running;
        self.env(partition, tryboot).get_state(slot).unwrap()
    }

    pub fn default_slot(&self) -> Slot {
        let ab = Autoboot::parse(&self.autoboot_file).unwrap();
        self.layout.slot_of(ab.default).unwrap()
    }

    fn firmware_partition(&mut self) -> (u32, bool) {
        let ab = Autoboot::parse(&self.autoboot_file).unwrap();
        let tryboot = self.tryboot_pending;
        self.tryboot_pending = false;
        (if tryboot { ab.tryboot } else { ab.default }, tryboot)
    }

    fn env(&self, partition: u32, tryboot_flag: bool) -> BootEnv {
        BootEnv {
            autoboot: Autoboot::parse(&self.autoboot_file).unwrap(),
            booted_partition: partition,
            tryboot_flag,
            layout: self.layout,
        }
    }

    fn apply(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::SetTryboot => self.tryboot_pending = true,
                Effect::WriteAutoboot(text) => {
                    if self.lose_next_autoboot_write {
                        self.lose_next_autoboot_write = false;
                    } else {
                        self.autoboot_file = text;
                    }
                }
            }
        }
    }

    pub fn boot(&mut self) -> Boot {
        let (partition, tryboot) = self.firmware_partition();
        self.running = (partition, tryboot);
        let env = self.env(partition, tryboot);
        let slot = env.get_current().unwrap();
        let trial = env.is_trial();
        let draws_frame = match self.slot(slot) {
            Content::Complete { draws_frame, .. } => *draws_frame,
            Content::Partial => {
                return Boot {
                    slot,
                    trial,
                    outcome: Outcome::DidNotStart,
                };
            }
        };
        let mut guard = TrialGuard::new(trial, self.clock, TRIAL_TIMEOUT);
        let frame_at = self.clock + self.frame_delay;
        let step = Duration::from_secs(1);
        loop {
            if draws_frame && self.clock >= frame_at {
                guard.first_frame_seen();
            }
            match guard.poll(self.clock) {
                Verdict::MarkGood => {
                    let effects = env.set_state(slot, State::Good).unwrap();
                    self.apply(effects);
                    return Boot {
                        slot,
                        trial,
                        outcome: Outcome::Committed,
                    };
                }
                Verdict::Reboot => {
                    return Boot {
                        slot,
                        trial,
                        outcome: Outcome::TimedOutAndRebooted,
                    };
                }
                Verdict::Idle => {
                    let outcome = if draws_frame {
                        Outcome::Stable
                    } else {
                        Outcome::StuckOnBadDefault
                    };
                    return Boot {
                        slot,
                        trial,
                        outcome,
                    };
                }
                Verdict::Wait => self.clock += step,
            }
        }
    }

    pub fn start_boot_for_install(&mut self) {
        let (partition, tryboot) = self.firmware_partition();
        self.running = (partition, tryboot);
    }

    pub fn power_cycle(&mut self) {
        self.tryboot_pending = false;
    }

    pub fn boot_until_stable(&mut self, limit: usize) -> Vec<Boot> {
        let mut boots = Vec::new();
        for _ in 0..limit {
            let boot = self.boot();
            let stop = matches!(
                boot.outcome,
                Outcome::Committed | Outcome::Stable | Outcome::StuckOnBadDefault
            );
            boots.push(boot);
            if stop {
                break;
            }
        }
        boots
    }

    pub fn install(&mut self, bundle: &Bundle, cut: Option<Cut>) -> Result<(), InstallError> {
        let (partition, tryboot) = self.running;
        let env = self.env(partition, tryboot);
        if env.is_trial() {
            return Err(InstallError::TrialPending);
        }
        if bundle.signer != self.trusted {
            return Err(InstallError::WrongKey);
        }
        let target = env.get_current().unwrap().other();
        self.slots[index(target)] = Content::Partial;
        if bundle.corrupt {
            return Err(InstallError::Corrupt);
        }
        if cut == Some(Cut::DuringWrite) {
            return Err(InstallError::PowerLost);
        }
        self.slots[index(target)] = Content::Complete {
            version: bundle.version.clone(),
            draws_frame: bundle.draws_frame,
        };
        let effects = env.set_primary(target).unwrap();
        self.apply(effects);
        Ok(())
    }
}

fn index(slot: Slot) -> usize {
    match slot {
        Slot::A => 0,
        Slot::B => 1,
    }
}
