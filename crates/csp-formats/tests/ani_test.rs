//! Integration tests for the `.ani` parser against the real animation
//! descriptors in `RESOURCE/animation/`. Skipped gracefully when the game
//! directory is not available.
//!
//! Game directory: env `CSP_GAME_DIR`, default `E:/Games/Corsairs Ship Pack`.

use csp_formats::ani::Ani;

fn game_dir() -> std::path::PathBuf {
    std::env::var_os("CSP_GAME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("E:/Games/Corsairs Ship Pack"))
}

fn read_lossy(path: &std::path::Path) -> Option<String> {
    std::fs::read(path).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

fn parse_ani(name: &str) -> Option<Ani> {
    let path = game_dir().join("RESOURCE").join("animation").join(name);
    let text = read_lossy(&path)?;
    Some(Ani::parse(&text).expect("parse .ani"))
}

#[test]
fn amazon_ani_references_existing_an() {
    let Some(ani) = parse_ani("amazon.ani") else {
        eprintln!("SKIP: amazon.ani not found");
        return;
    };

    // The `animation` key lives in the default section and points at the .an
    // set sitting next to the .ani file.
    assert_eq!(ani.animation(), Some("amazon.an"));
    let an = game_dir()
        .join("RESOURCE")
        .join("animation")
        .join(ani.animation().unwrap());
    assert!(an.is_file(), "referenced {} is missing", an.display());

    // [idle] clip: loop = true (with trailing space in the real file), times.
    assert_eq!(ani.looping("idle"), Some(true));
    assert_eq!(ani.start_time("idle"), Some(1));
    assert_eq!(ani.end_time("idle"), Some(720));
}

#[test]
fn swim_ani_is_a_full_descriptor() {
    let Some(ani) = parse_ani("swim.ani") else {
        eprintln!("SKIP: swim.ani not found");
        return;
    };

    // swim.ani points at man.an.
    assert_eq!(ani.animation(), Some("man.an"));
    let an = game_dir().join("RESOURCE").join("animation").join("man.an");
    assert!(an.is_file(), "referenced man.an is missing");

    // Many clip sections, including names with spaces.
    let secs: Vec<&str> = ani.sections().collect();
    assert!(secs.len() > 50, "expected many sections, got {}", secs.len());
    for expected in ["idle_1", "attack_fast_1", "block", "walk", "fight stand_1", "fight back walk", "back stairs down"] {
        assert!(
            secs.iter().any(|s| s.eq_ignore_ascii_case(expected)),
            "missing section {expected:?}"
        );
    }

    // loop flags: [block] loops, [attack_fast_1] does not, [walk] has no loop
    // key at all -> None.
    assert_eq!(ani.looping("block"), Some(true));
    assert_eq!(ani.looping("attack_fast_1"), Some(false));
    assert_eq!(ani.looping("walk"), None);

    // Repeated `data` keys inside one section are all preserved.
    let data = ani.get_all("attack_fast_1", "data");
    assert!(data.len() >= 3, "expected repeated data keys, got {data:?}");
    assert!(data.iter().any(|v| v.contains("Blend time")));

    // Inline `;` comments after values were stripped (e.g. `; sec`, `; m`).
    let bt = ani
        .get_all("attack_fast_1", "data")
        .into_iter()
        .find(|v| v.contains("Blend time"))
        .expect("Blend time data");
    assert!(!bt.contains(';'), "inline comment leaked into value: {bt:?}");

    // Times parse as integers even with the `start_time =5282` no-space form.
    assert_eq!(ani.start_time("attack_fast_1"), Some(5282));
    assert_eq!(ani.end_time("attack_fast_1"), Some(5308));

    // Unknown section/key lookups are None, not panics.
    assert_eq!(ani.looping("nosuchclip"), None);
    assert_eq!(ani.get("idle_1", "nosuchkey"), None);
}

#[test]
fn shoulder_parrot_and_sweep_all_animation_files() {
    // shoulder_parrot.ani: first line is a whole-line `;` comment, then the
    // animation key in the default section.
    if let Some(ani) = parse_ani("shoulder_parrot.ani") {
        assert_eq!(ani.animation(), Some("shoulder_parrot.an"));
        assert_eq!(ani.looping("idle"), Some(true));
        assert_eq!(ani.looping("look_left"), Some(false));
    }

    // Sweep every .ani in RESOURCE/animation: every file must parse without
    // panicking, and every `animation` value must be a path to a file that
    // exists somewhere under the animation directory (case-insensitive on
    // Windows; some descriptors reference sets that are genuinely missing —
    // e.g. towngirl.ani vs towngirl3.an — so a missing target is only
    // reported, not failed).
    let dir = game_dir().join("RESOURCE").join("animation");
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(_) => {
            eprintln!("SKIP: {} not found", dir.display());
            return;
        }
    };

    let mut parsed = 0usize;
    let mut missing_targets = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("ani") {
            continue;
        }
        let Some(text) = read_lossy(&path) else { continue };
        let ani = Ani::parse(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        parsed += 1;

        if let Some(target) = ani.animation() {
            let candidate = path.parent().unwrap().join(target);
            if !candidate.is_file() {
                missing_targets += 1;
                eprintln!("note: {} -> {} missing", path.display(), target);
            }
        }
    }

    assert!(parsed > 0, "no .ani files parsed");
    eprintln!("{parsed} .ani files parsed, {missing_targets} with missing .an targets");
}