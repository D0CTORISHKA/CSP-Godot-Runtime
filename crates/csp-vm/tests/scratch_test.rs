//! Временный стенд для диагностики классов ошибок Ч5.1 (удаляется после).
use csp_vm::parser::Parser;

const PROG: &str = "E:/Games/Corsairs Ship Pack/Program";

const FILES: &[&str] = &[
    "DIALOGS/russian/hotkey_travel.c",
    "Weather/WhrBattlePresets.c",
    "INTERFACE/Achievements.c",
    "Addons/Arena.c",
    "INTERFACE/Cannons.c",
    "Addons/GenerateQuests.c",
    "battle_interface/utils.c",
    "characters/init/Guadeloupe.c",
    "Controls/init_pc.c",
    "Weather/WhrUtils.c",
    "Locations/locations_caustic.c",
    "SEA_AI/AITasks/AIRunaway.c",
    "Locations/locations.c",
    "Weather/WhrSeaPresets.c",
];

#[test]
fn scratch() {
    for rel in FILES {
        let path = format!("{PROG}/{rel}");
        let src = match std::fs::read_to_string(&path) {
            Ok(s) => s,
            Err(_) => {
                println!("== {rel} => ФАЙЛ НЕ НАЙДЕН");
                continue;
            }
        };
        let err = match Parser::new(&src).parse_program() {
            Ok(_) => continue,
            Err(e) => e,
        };
        let line = err.line as usize;
        let lines: Vec<&str> = src.lines().collect();
        println!("== {rel} => {}", err.message);
        for i in line.saturating_sub(3)..(line + 2).min(lines.len()) {
            println!("{:>5} | {}", i + 1, lines[i]);
        }
    }
}
