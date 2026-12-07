use crate::autoboot::Autoboot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    A,
    B,
}

impl Slot {
    pub fn other(self) -> Slot {
        match self {
            Slot::A => Slot::B,
            Slot::B => Slot::A,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Slot::A => "A",
            Slot::B => "B",
        }
    }

    pub fn parse(name: &str) -> Option<Slot> {
        match name {
            "A" => Some(Slot::A),
            "B" => Some(Slot::B),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Good,
    Bad,
}

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub boot_a: u32,
    pub boot_b: u32,
}

impl Default for Layout {
    fn default() -> Self {
        Layout {
            boot_a: 2,
            boot_b: 3,
        }
    }
}

impl Layout {
    pub fn slot_of(&self, partition: u32) -> Result<Slot, Error> {
        if partition == self.boot_a {
            Ok(Slot::A)
        } else if partition == self.boot_b {
            Ok(Slot::B)
        } else {
            Err(Error::UnknownPartition(partition))
        }
    }

    pub fn partition_of(&self, slot: Slot) -> u32 {
        match slot {
            Slot::A => self.boot_a,
            Slot::B => self.boot_b,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BootEnv {
    pub autoboot: Autoboot,
    pub booted_partition: u32,
    pub tryboot_flag: bool,
    pub layout: Layout,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    SetTryboot,
    WriteAutoboot(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    UnknownPartition(u32),
}

impl BootEnv {
    pub fn get_primary(&self) -> Result<Slot, Error> {
        self.layout.slot_of(self.autoboot.default)
    }

    pub fn get_current(&self) -> Result<Slot, Error> {
        self.layout.slot_of(self.booted_partition)
    }

    pub fn is_trial(&self) -> bool {
        self.tryboot_flag && self.booted_partition == self.autoboot.tryboot
    }

    pub fn get_state(&self, slot: Slot) -> Result<State, Error> {
        if slot == self.get_current()? || self.tryboot_flag {
            Ok(State::Good)
        } else {
            Ok(State::Bad)
        }
    }

    fn commit(&self) -> Vec<Effect> {
        vec![Effect::WriteAutoboot(self.autoboot.swapped().render())]
    }

    pub fn set_primary(&self, slot: Slot) -> Result<Vec<Effect>, Error> {
        if self.is_trial() && slot == self.get_current()? {
            return Ok(self.commit());
        }
        if slot != self.get_primary()? {
            return Ok(vec![Effect::SetTryboot]);
        }
        Ok(Vec::new())
    }

    pub fn set_state(&self, slot: Slot, state: State) -> Result<Vec<Effect>, Error> {
        if state == State::Good && self.is_trial() && slot == self.get_current()? {
            return Ok(self.commit());
        }
        Ok(Vec::new())
    }
}
