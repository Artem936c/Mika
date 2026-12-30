//! Preferences for the local desktop. A layout is an address book for the
//! preview only. It cannot carry a path to run, a handle or any permission.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Work,
    Play,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Initiative {
    #[default]
    Usual,
    Important,
    Quiet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tuning {
    /// None leaves the mixer entirely with the owner.
    pub volume: Option<u8>,
    pub tips: bool,
    pub initiative: Initiative,
}
impl Default for Tuning {
    fn default() -> Self {
        Self {
            volume: None,
            tips: true,
            initiative: Initiative::Usual,
        }
    }
}
impl Tuning {
    pub fn silent() -> Self {
        Self {
            volume: Some(0),
            tips: false,
            initiative: Initiative::Quiet,
        }
    }
    /// Explicit orders, status, decisions and alarms are never initiative.
    pub fn suggests(self, important: bool) -> bool {
        match self.initiative {
            Initiative::Usual => true,
            Initiative::Important => important,
            Initiative::Quiet => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slot {
    pub process: String,
    pub caption_hash: String,
    pub display: String,
    /// Work-area fractions, in hundredths of one percent.
    pub units: [i32; 4],
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    pub name: String,
    pub mode: Mode,
    pub slots: Vec<Slot>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profiles {
    pub primary: Mode,
    pub work: Tuning,
    pub play: Tuning,
    pub layouts: Vec<Layout>,
}
impl Default for Profiles {
    fn default() -> Self {
        Self {
            primary: Mode::Work,
            work: Tuning::default(),
            play: Tuning {
                initiative: Initiative::Important,
                ..Default::default()
            },
            layouts: vec![],
        }
    }
}
impl Profiles {
    pub fn active(&self, on_call: bool) -> Tuning {
        if on_call {
            return Tuning::silent();
        }
        let mut t = match self.primary {
            Mode::Work => self.work,
            Mode::Play => self.play,
        };
        t.volume = t.volume.filter(|v| *v <= 100);
        t
    }
}
impl crate::config::Config {
    pub fn auto_listen(&self) -> bool {
        self.privacy.microphone_enabled && !self.voice.on_call
    }
    /// A call permits exactly one explicit, local push-to-talk capture.
    /// Continuous follow-ups always have to pass the automatic gate.
    pub fn can_listen_to_command(&self, manual: bool, local: bool) -> bool {
        self.privacy.microphone_enabled && (!self.voice.on_call || (manual && local))
    }
    pub fn tuning(&self) -> Tuning {
        self.places.active(self.voice.on_call)
    }
}

#[cfg(test)]
mod tests;
