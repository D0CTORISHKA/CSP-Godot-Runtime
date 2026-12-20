//! Parser for `.ani` animation descriptor files (Storm Engine / Corsairs Ship
//! Pack).
//!
//! A `.ani` file is plain-text INI (see [`crate::ini`]) that describes one
//! skeletal animation set:
//!
//! ```ini
//! animation = amazon.an      ; default section: path to the binary .an set
//! data = "Turn speed", "5.5"
//!
//! [idle]
//! loop = true
//! start_time = 1
//! end_time = 720
//!
//! [attack_fast_1]
//! type = normal
//! start_time =5282            ; note: no space after '=' in real files
//! end_time = 5308
//! speed = 2.0
//! loop = false
//! data = "Blend time", "0.2"  ; sec
//! event = "Attack", 5293, normal
//! ```
//!
//! Observed in the real files (`E:\Games\Corsairs Ship Pack\RESOURCE\
//! animation\*.ani`):
//!
//! * The `animation` key (path to the `.an` set, usually relative to the
//!   `.ani`'s own directory) lives in the *default section* — before the first
//!   `[...]` header. A few files omit it entirely.
//! * Each `[section]` is one animation clip. Typical keys: `loop` (true/false),
//!   `start_time`, `end_time`, `speed`, `type` (`normal`, `reverse`,
//!   `pingpong`, `rpingpong`).
//! * `data` and `event` keys repeat many times inside one section; the generic
//!   [`crate::ini::Ini`] keeps every occurrence (last wins for `get`, use
//!   [`crate::ini::Ini::get_all`] for the full list).
//! * Section names may contain spaces (`[fight stand_1]`, `[back stairs down]`).
//! * Real files also contain bare prose lines without `=` (author notes) and
//!   inline `;` comments after values — both tolerated by the ini layer.
//!
//! This module is a thin convenience layer: everything not covered here is
//! available through [`Ani::ini`].

use crate::ini::Ini;
use crate::Result;

/// Parsed `.ani` animation descriptor.
#[derive(Debug, Clone)]
pub struct Ani {
    ini: Ini,
}

impl Ani {
    /// Parse `.ani` text. Never fails on malformed content (the ini layer
    /// skips junk); [`Error`] is kept for API symmetry.
    pub fn parse(text: &str) -> Result<Ani> {
        Ok(Ani {
            ini: Ini::parse(text)?,
        })
    }

    /// Path to the binary `.an` set referenced by the `animation` key of the
    /// default section (e.g. `amazon.an`). `None` if the key is absent.
    ///
    /// The value is returned exactly as written — resolving it against the
    /// filesystem is up to the caller (real files use paths relative to the
    /// `.ani`'s directory, e.g. `RESOURCE/animation/`).
    pub fn animation(&self) -> Option<&str> {
        self.ini.get("", "animation")
    }

    /// Value of `loop` in the given animation-clip section, parsed as bool.
    /// Accepts `true`/`false` (any casing) and `1`/`0`. `None` if the key or
    /// section is absent or the value is not boolean-shaped.
    pub fn looping(&self, section: &str) -> Option<bool> {
        let v = self.ini.get(section, "loop")?.trim();
        if v.eq_ignore_ascii_case("true") || v == "1" {
            Some(true)
        } else if v.eq_ignore_ascii_case("false") || v == "0" {
            Some(false)
        } else {
            None
        }
    }

    /// `start_time` of a clip section, parsed as i64. `None` if absent or not
    /// an integer.
    pub fn start_time(&self, section: &str) -> Option<i64> {
        self.ini.get(section, "start_time")?.trim().parse().ok()
    }

    /// `end_time` of a clip section, parsed as i64. `None` if absent or not
    /// an integer.
    pub fn end_time(&self, section: &str) -> Option<i64> {
        self.ini.get(section, "end_time")?.trim().parse().ok()
    }

    /// Value of an arbitrary key in a clip section (case-insensitive lookup,
    /// last duplicate wins).
    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.ini.get(section, key)
    }

    /// All values of a possibly-repeated key (`data`, `event`, ...), in file
    /// order.
    pub fn get_all(&self, section: &str, key: &str) -> Vec<&str> {
        self.ini.get_all(section, key)
    }

    /// Clip section names in file order (the default section, if any keys
    /// preceded the first header, is reported as `""`).
    pub fn sections(&self) -> impl Iterator<Item = &str> {
        self.ini.sections()
    }

    /// Keys of a section, in order of first appearance.
    pub fn keys(&self, section: &str) -> Vec<&str> {
        self.ini.keys(section)
    }

    /// Access to the underlying generic INI document.
    pub fn ini(&self) -> &Ini {
        &self.ini
    }
}