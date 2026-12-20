//! Integration tests for the generic INI reader against the real game config
//! files (`engine.ini`, root `options`). Skipped gracefully when the game
//! directory is not available.
//!
//! Game directory: env `CSP_GAME_DIR`, default `E:/Games/Corsairs Ship Pack`.

use csp_formats::ini::Ini;

fn game_dir() -> std::path::PathBuf {
    std::env::var_os("CSP_GAME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("E:/Games/Corsairs Ship Pack"))
}

/// Read a file lossily: real game files may be cp1251/UTF-8/whatever; the
/// parser only cares about ASCII keys/values, and we must not fail on junk
/// bytes in comments.
fn read_lossy(path: &std::path::Path) -> Option<String> {
    std::fs::read(path).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

#[test]
fn engine_ini_real_file() {
    let path = game_dir().join("engine.ini");
    let Some(text) = read_lossy(&path) else {
        eprintln!("SKIP: {} not found", path.display());
        return;
    };

    let ini = Ini::parse(&text).expect("parse engine.ini");

    // Keys before the first section header live in the default section ("").
    assert_eq!(ini.get("", "Steam"), Some("0"), "default Steam");
    assert_eq!(ini.get("", "logs"), Some("1"), "default logs");
    assert_eq!(ini.get("", "screen_x"), Some("1920"), "default screen_x");
    assert_eq!(ini.get("", "screen_y"), Some("1080"), "default screen_y");
    assert_eq!(
        ini.get("", "screen_bpp"),
        Some("D3DFMT_X8R8G8B8"),
        "default screen_bpp"
    );
    assert_eq!(ini.get("", "run"), Some("seadogs.c"), "default run");
    assert_eq!(
        ini.get("", "startFontIniFile"),
        Some("resource\\ini\\fonts.ini"),
        "default startFontIniFile"
    );

    // Case-insensitive lookup of the same keys.
    assert_eq!(ini.get("", "steam"), Some("0"));
    assert_eq!(ini.get("", "SCREEN_X"), Some("1920"));

    // Sections from the task description.
    assert_eq!(
        ini.get("compatibility", "target_version"),
        Some("coas"),
        "[compatibility] target_version"
    );
    assert_eq!(ini.get("script", "debuginfo"), Some("1"), "[script] debuginfo");
    assert_eq!(ini.get("script", "runtimelog"), Some("1"));
    assert_eq!(ini.get("sound", "UseMM"), Some("0"));
    assert_eq!(
        ini.get("sound", "sound path"),
        Some("resource\\sounds\\"),
        "key containing a space"
    );
    assert_eq!(ini.get("ProgressImage", "RelativePosX"), Some("0.90"));
    assert_eq!(ini.get("Network", "MasterServerAddr"), Some("master_k3.akella.com"));

    // Case-insensitive section lookup too.
    assert_eq!(ini.get("COMPATIBILITY", "TARGET_VERSION"), Some("coas"));

    // Commented-out lines must NOT appear (e.g. `;tracefiles = 0` under [script],
    // and the disabled `; ... EnableSSE = 1` in the default section).
    assert_eq!(ini.get("script", "tracefiles"), None, "commented key stays out");
    assert_eq!(ini.get("", "EnableSSE"), None, "commented key stays out");

    // Section list contains the expected sections, in file order.
    let secs: Vec<&str> = ini.sections().collect();
    for expected in ["compatibility", "script", "sound", "stats", "ProgressImage"] {
        assert!(
            secs.iter().any(|s| s.eq_ignore_ascii_case(expected)),
            "missing section {expected} in {secs:?}"
        );
    }

    // Keys of a section are reported.
    let script_keys = ini.keys("script");
    assert!(script_keys.contains(&"debuginfo"));
    assert!(script_keys.contains(&"cache_mode"));

    // Absent things are None, not panics.
    assert_eq!(ini.get("nosuchsection", "nokey"), None);
    assert_eq!(ini.get("", "nosuchkey"), None);
    assert!(ini.keys("nosuchsection").is_empty());
}

#[test]
fn options_file_real() {
    let path = game_dir().join("options");
    let Some(text) = read_lossy(&path) else {
        eprintln!("SKIP: {} not found", path.display());
        return;
    };

    let ini = Ini::parse(&text).expect("parse options");

    // The root `options` file is a flat key=value file with dotted keys and
    // no sections — everything lands in the default section.
    assert_eq!(ini.get("", "volume.music"), Some("0.1000000"));
    assert_eq!(ini.get("", "volume.sound"), Some("0.1000000"));
    assert_eq!(ini.get("", "cameramode.follow_on"), Some("1"));
    assert_eq!(ini.get("", "cameramode.radarrange"), Some("60.0000000"));

    // Dotted keys are ordinary keys; case-insensitive lookup works.
    assert_eq!(ini.get("", "VOLUME.MUSIC"), Some("0.1000000"));

    // Whatever section handling the file has, it must not blow up and must be
    // queryable; report for diagnostics.
    let n = ini.sections().count();
    eprintln!("options: {n} section(s), {} default keys", ini.keys("").len());
    assert!(!ini.keys("").is_empty(), "options must have keys");
}

#[test]
fn synthetic_format_behaviour() {
    // Documents and pins the chosen semantics: inline `;` comments, duplicate
    // keys (last wins via get, all via get_all), lines without '=', BOM,
    // default section, section names with spaces, missing ']'.
    let text = "\u{feff}\
        top_key = top value\r\n\
        ; whole-line comment\r\n\
        spaced   =   value with trailing spaces   \r\n\
        no_space=value\r\n\
        inline = real value ; trailing comment\r\n\
        bare prose line without equals sign\r\n\
        dup = first\r\n\
        dup = second\r\n\
        [Some Section] \r\n\
        key = val ; comment\r\n\
        [unclosed\r\n\
        a = 1\r\n";

    let ini = Ini::parse(text).unwrap();

    assert_eq!(ini.get("", "top_key"), Some("top value"));
    assert_eq!(ini.get("", "spaced"), Some("value with trailing spaces"));
    assert_eq!(ini.get("", "no_space"), Some("value"));
    assert_eq!(ini.get("", "inline"), Some("real value"));
    assert_eq!(ini.get("", "dup"), Some("second"), "last duplicate wins");
    assert_eq!(ini.get_all("", "dup"), vec!["first", "second"]);
    assert_eq!(ini.get("some section", "key"), Some("val"));
    assert_eq!(ini.get("unclosed", "a"), Some("1"));

    // Default section is reported and comes first; keys() dedupes case-
    // insensitively keeping first spelling.
    let secs: Vec<&str> = ini.sections().collect();
    assert_eq!(secs.first(), Some(&""));
    assert!(secs.contains(&"Some Section"));
    let keys = ini.keys("");
    assert_eq!(keys.iter().filter(|k| k.eq_ignore_ascii_case("dup")).count(), 1);
}