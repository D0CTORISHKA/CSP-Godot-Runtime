//! Generic INI reader for Storm Engine config files (`engine.ini`, the root
//! `options` file, `resource/ini/fonts.ini`, foam `*.ini`, ...).
//!
//! # Format observed in the real game files
//!
//! * `key = value` pairs, one per line. Whitespace around `=` is optional
//!   (`start_time =5282` occurs in real `.ani` files), and keys may contain
//!   spaces (`sound path = resource\sounds\` in `engine.ini`).
//! * Sections are `[name]` headers. Section names may contain spaces
//!   (`[fight stand_1]` in `swim.ani`).
//! * `engine.ini` and the `.ani` files start with keys *before* the first
//!   section header (Steam=0, logs=1, ... then `[compatibility]`). Those live
//!   in the *default section*, addressed by the empty name `""`.
//! * `;` starts a comment. Real files use both whole-line comments and
//!   *inline* comments after values (`data = "Blend time", "0.8"  ; sec`).
//! * Lines without `=` exist in real `.ani` files (bare author notes such as
//!   ` стояние упирает обе руки в бока` on line 1162 of `swim.ani`). They
//!   are skipped silently.
//!
//! # Chosen semantics (documented, deliberate)
//!
//! * **Key/section lookup is ASCII case-insensitive**; keys are *stored* with
//!   the casing as written so [`Ini::keys`] can report them. This matches the
//!   forgiving style of the engine's own files (`Steam` vs `steam` both occur
//!   across the config family).
//! * **Duplicate keys**: the last occurrence wins for [`Ini::get`] (standard
//!   overwrite semantics). `.ani` files legitimately repeat keys inside one
//!   section (`data = ...` many times); use [`Ini::get_all`] to see every
//!   occurrence in file order.
//! * **Inline comments**: everything from the first `;` in the value part to
//!   end of line is dropped, then the remainder is trimmed. Consequence: a
//!   value that legitimately contains `;` cannot be represented — no escaping
//!   exists in this format family, and no real game file needs one.
//! * A leading UTF-8 BOM is ignored. `\r\n` line endings are handled by
//!   [`str::lines`].
//! * Parsing never fails on malformed content: unparseable lines are skipped.
//!   [`Error`] is kept in the signature for API symmetry with the binary
//!   readers; [`Ini::parse`] currently always returns `Ok`.

use crate::Result;

/// One parsed key/value occurrence. Keys keep their original casing.
#[derive(Debug, Clone)]
pub struct Entry {
    /// Key as written in the file.
    pub key: String,
    /// Value as written (inline `;` comments stripped, ends trimmed).
    pub value: String,
}

/// One section of an INI file. The default section (keys before the first
/// `[...]` header, or the whole file when there are no headers) has name `""`.
#[derive(Debug, Clone)]
pub struct Section {
    /// Section name as written, trimmed. `""` for the default section.
    pub name: String,
    /// Entries in file order; the same key may appear more than once.
    pub entries: Vec<Entry>,
}

impl Section {
    /// The *last* entry whose key matches `key` case-insensitively (duplicate
    /// keys: last wins, see [module docs](super)).
    pub fn entry(&self, key: &str) -> Option<&Entry> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.key.eq_ignore_ascii_case(key))
    }

    /// All entries whose key matches `key` case-insensitively, in file order.
    pub fn entries_with_key(&self, key: &str) -> Vec<&Entry> {
        self.entries
            .iter()
            .filter(|e| e.key.eq_ignore_ascii_case(key))
            .collect()
    }
}

/// Parsed INI content: an ordered list of sections (file order).
#[derive(Debug, Clone, Default)]
pub struct Ini {
    sections: Vec<Section>,
}

impl Ini {
    /// Parse INI text. See the [module docs](self) for the exact semantics.
    pub fn parse(text: &str) -> Result<Ini> {
        let mut ini = Ini::default();
        // Tolerate a UTF-8 BOM on the first line.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);

        // Section 0 is always reserved for the default (name "") section, so
        // keys before the first header land somewhere. If the file never uses
        // it, it is dropped at the end and never reported by `sections()`.
        ini.sections.push(Section {
            name: String::new(),
            entries: Vec::new(),
        });
        let mut current = 0usize;

        for raw in text.lines() {
            let line = raw.trim();

            if line.is_empty() || line.starts_with(';') {
                continue; // blank line or whole-line comment
            }

            if let Some(rest) = line.strip_prefix('[') {
                // Section header: name is up to the first ']' (or EOL if none).
                let name = match rest.find(']') {
                    Some(end) => rest[..end].trim().to_string(),
                    None => rest.trim().to_string(),
                };
                current = ini.section_index(&name);
                continue;
            }

            // Key/value line. Lines without '=' are author junk (real .ani
            // files contain bare prose lines) and are skipped.
            let Some(eq) = line.find('=') else {
                continue;
            };
            let key = line[..eq].trim();
            if key.is_empty() {
                continue;
            }
            let value = strip_inline_comment(&line[eq + 1..]);

            ini.sections[current].entries.push(Entry {
                key: key.to_string(),
                value,
            });
        }

        // Drop the default section again if the file never used it, so that
        // `sections()` doesn't report a phantom "" entry.
        if ini.sections.first().is_some_and(|s| s.entries.is_empty()) {
            ini.sections.remove(0);
        }

        Ok(ini)
    }

    /// Value of `key` in `section`, case-insensitively. Last duplicate wins.
    /// `section == ""` addresses the default section (keys before the first
    /// header). Returns `None` if the section or key is absent.
    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.section(section).and_then(|s| s.entry(key).map(|e| e.value.as_str()))
    }

    /// All values of `key` in `section`, in file order (duplicates matter in
    /// `.ani` files: `data` / `event` repeat). Empty if absent.
    pub fn get_all(&self, section: &str, key: &str) -> Vec<&str> {
        match self.section(section) {
            Some(s) => s
                .entries
                .iter()
                .filter(|e| e.key.eq_ignore_ascii_case(key))
                .map(|e| e.value.as_str())
                .collect(),
            None => Vec::new(),
        }
    }

    /// Section names in file order. The default section appears as `""` and
    /// only if it actually received keys.
    pub fn sections(&self) -> impl Iterator<Item = &str> {
        self.sections.iter().map(|s| s.name.as_str())
    }

    /// Keys of `section` in order of first appearance, de-duplicated
    /// case-insensitively (first spelling wins). Empty if the section is
    /// absent.
    pub fn keys(&self, section: &str) -> Vec<&str> {
        let Some(s) = self.section(section) else {
            return Vec::new();
        };
        let mut out: Vec<&str> = Vec::new();
        for e in &s.entries {
            if !out.iter().any(|k: &&str| k.eq_ignore_ascii_case(&e.key)) {
                out.push(e.key.as_str());
            }
        }
        out
    }

    /// Whole section by name (case-insensitive), or `None`.
    pub fn section(&self, name: &str) -> Option<&Section> {
        self.sections
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
    }

    /// Number of sections (including the default section when non-empty).
    pub fn len(&self) -> usize {
        self.sections.len()
    }

    /// True when nothing at all parsed.
    pub fn is_empty(&self) -> bool {
        self.sections.is_empty()
    }

    // Section 0 is always reserved for the default (name "") section so that
    // keys before the first header land somewhere even in a file that starts
    // directly with `[...]` — in that case it simply stays empty and is never
    // reported.
    fn section_index(&mut self, name: &str) -> usize {
        if let Some(idx) = self
            .sections
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(name))
        {
            return idx;
        }
        self.sections.push(Section {
            name: name.to_string(),
            entries: Vec::new(),
        });
        self.sections.len() - 1
    }
}

/// Cut an inline `;` comment off a value and trim surrounding whitespace.
fn strip_inline_comment(value: &str) -> String {
    match value.find(';') {
        Some(semi) => value[..semi].trim().to_string(),
        None => value.trim().to_string(),
    }
}