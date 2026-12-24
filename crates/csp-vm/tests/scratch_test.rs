//! Временный стенд для диагностики конструкций корпуса (удаляется после Ч5.1).
use csp_vm::parser::Parser;

#[test]
fn scratch() {
    let src = r#"
void AddAchievementPoints(int points)
{
	pchar.ach_points = sti(pchar.ach_points)+points;
	Log_Info("x");
}
"#;
    match Parser::new(src).parse_program() {
        Ok(s) => println!("OK {}", s.len()),
        Err(e) => println!("ERR {}", e),
    }
}