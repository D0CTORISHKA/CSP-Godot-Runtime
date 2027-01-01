//! Кодогенерация AST (Ч5) → байткод VM (Ч6/Ч7).
//!
//! `compile()` принимает плоский список инструкций модуля и возвращает
//! `Vec<CompiledFunction>`: каждый `FuncDef` — отдельная функция, а
//! инструкции вне функций собираются в синтетическую `<global>`.
//!
//! Семантика согласована с `vm_interp.rs`:
//! - все литералы (Int/Float/Str) идут через пул констант (`PushConst`),
//!   `PushInt`/`PushFloat` интерпретатор трактует как индексы пула;
//! - `Call`: `operand0` — индекс строки имени в пуле, `operand1` — argc,
//!   аргументы — на стеке; `DynCall`: `operand1` — argc, на стеке
//!   base (Null), key (значение строковой переменной), аргументы;
//! - `StoreLocal`/`LoadLocal`/`StoreGlobal`/`LoadGlobal` — `operand0`
//!   индекс строки имени; lookup сначала в locals, затем в globals;
//! - `LoadMember`/`StoreMember` — `operand0` индекс строки ключа;
//! - `And`/`Or` в VM без короткого замыкания — поэтому эмитятся
//!   jump-цепочками с нормализацией результата в 0/1.
//!
//! Ограничения (документированы как Ч7):
//! - `Addr`/`AssignAddr` (`&var`) — VM не имеет типа Ref → ошибка;
//! - Storm-форма `for var = 0 { ... }` (без условия) — тело исполняется
//!   один раз (итерация по коллекции движка VM не воспроизводит).

use crate::ast::{BinOp, Expr, Stmt, UnOp};
use crate::bytecode::{CompiledFunction, Instruction, Op};
use crate::vm::Value;
use std::collections::HashSet;
use std::fmt;

/// Ошибки кодогенерации.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodegenError {
    /// Конструкция не поддерживается на текущем этапе.
    Unsupported(String),
    /// Превышено число констант (operand — u8, максимум 255).
    TooManyConstants,
    /// Превышено число локальных переменных (operand — u8).
    TooManyLocals,
    /// Превышено число аргументов вызова (operand — u8).
    TooManyArgs,
    /// Цель перехода не помещается в u8.
    JumpOutOfRange,
    /// `break` вне цикла/switch.
    BreakOutsideLoop,
    /// `continue` вне цикла.
    ContinueOutsideLoop,
    /// Невалидная цель присваивания.
    UnsupportedAssignTarget,
}

impl fmt::Display for CodegenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CodegenError::Unsupported(what) => write!(f, "unsupported construct: {}", what),
            CodegenError::TooManyConstants => write!(f, "too many constants (>255)"),
            CodegenError::TooManyLocals => write!(f, "too many locals (>255)"),
            CodegenError::TooManyArgs => write!(f, "too many call arguments (>255)"),
            CodegenError::JumpOutOfRange => write!(f, "jump target out of u8 range"),
            CodegenError::BreakOutsideLoop => write!(f, "break outside loop/switch"),
            CodegenError::ContinueOutsideLoop => write!(f, "continue outside loop"),
            CodegenError::UnsupportedAssignTarget => {
                write!(f, "unsupported assignment target")
            }
        }
    }
}

impl std::error::Error for CodegenError {}

/// Контекст управления потоком для одного вложенного цикла/switch.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum CtxKind {
    #[default]
    Loop,
    Switch,
}

#[derive(Debug, Default)]
struct ControlCtx {
    kind: CtxKind,
    /// Индексы placeholder-`Jump` от `break` (патчить в конец).
    breaks: Vec<usize>,
    /// Индексы placeholder-`Jump` от `continue` (патчить в post/начало).
    continues: Vec<usize>,
}

/// Генератор байткода одной функции.
struct FunctionGen {
    name: String,
    params: Vec<String>,
    code: Vec<Instruction>,
    constants: Vec<Value>,
    /// Имена локальных переменных (включая параметры и скрытые).
    locals: HashSet<String>,
    /// `true` — внутри пользовательской функции, `false` — `<global>`.
    in_function: bool,
    /// Счётчик скрытых temporaries для `switch`.
    tmp_counter: usize,
    /// Стек контекстов циклов/switch для `break`/`continue`.
    control: Vec<ControlCtx>,
}

impl FunctionGen {
    fn new(name: String, params: Vec<String>, in_function: bool) -> Self {
        Self {
            name,
            params,
            code: Vec::new(),
            constants: Vec::new(),
            locals: HashSet::new(),
            in_function,
            tmp_counter: 0,
            control: Vec::new(),
        }
    }

    fn emit(&mut self, op: Op) -> usize {
        self.code.push(Instruction::new(op));
        self.code.len() - 1
    }

    fn emit2(&mut self, op: Op, a: u8, b: u8) -> usize {
        self.code.push(Instruction::with_operands(op, a, b, 0));
        self.code.len() - 1
    }

    /// Эмитить `Jump`/`JumpIfFalse` с placeholder-целью, вернуть индекс.
    fn emit_jump(&mut self, op: Op) -> usize {
        self.emit(op)
    }

    fn patch(&mut self, idx: usize, target: usize) -> Result<(), CodegenError> {
        let t = u8::try_from(target).map_err(|_| CodegenError::JumpOutOfRange)?;
        self.code[idx].operand0 = t;
        Ok(())
    }

    /// Добавить константу с дедупликацией (Int/Float/Str/Null).
    fn add_const(&mut self, value: Value) -> Result<u8, CodegenError> {
        if let Some(pos) = self.constants.iter().position(|c| *c == value) {
            return Ok(pos as u8);
        }
        if self.constants.len() >= 256 {
            return Err(CodegenError::TooManyConstants);
        }
        self.constants.push(value);
        Ok((self.constants.len() - 1) as u8)
    }

    fn push_const(&mut self, value: Value) -> Result<(), CodegenError> {
        let idx = self.add_const(value)?;
        self.emit2(Op::PushConst, idx, 0);
        Ok(())
    }

    fn mark_local(&mut self, name: &str) {
        if self.in_function {
            self.locals.insert(name.to_string());
        }
    }

    fn store_name(&mut self, name: &str) -> Result<(), CodegenError> {
        let idx = self.add_const(Value::Str(name.to_string()))?;
        if self.in_function {
            self.emit2(Op::StoreLocal, idx, 0);
        } else {
            self.emit2(Op::StoreGlobal, idx, 0);
        }
        Ok(())
    }

    fn load_name(&mut self, name: &str) -> Result<(), CodegenError> {
        let idx = self.add_const(Value::Str(name.to_string()))?;
        if self.in_function {
            self.emit2(Op::LoadLocal, idx, 0);
        } else {
            self.emit2(Op::LoadGlobal, idx, 0);
        }
        Ok(())
    }

    fn finish(mut self) -> Result<CompiledFunction, CodegenError> {
        // `Halt` на fall-through: интерпретатор вернёт Null, если стек пуст.
        self.emit(Op::Halt);
        if self.locals.len() > 255 {
            return Err(CodegenError::TooManyLocals);
        }
        Ok(CompiledFunction {
            name: self.name,
            params: self.params,
            code: self.code,
            constants: self.constants,
            num_locals: self.locals.len() as u8,
        })
    }
}

/// Скомпилировать модуль: `FuncDef` → функции, остальное → `<global>`.
pub fn compile(stmts: &[Stmt]) -> Result<Vec<CompiledFunction>, CodegenError> {
    let mut functions = Vec::new();
    let mut global_stmts: Vec<&Stmt> = Vec::new();

    for stmt in stmts {
        match stmt {
            Stmt::FuncDef { name, params, body, .. } => {
                flush_global(&mut functions, &mut global_stmts)?;
                functions.push(compile_function(name, params, body)?);
            }
            // Прототип (`extern`/`native ...;`): тела нет, компиляции не
            // требует — тело идёт отдельным FuncDef или реализуется движком.
            Stmt::ExternDecl { .. } => {}
            Stmt::EventHandler {
                name,
                body,
                is_call_form,
            } => {
                flush_global(&mut functions, &mut global_stmts)?;
                // Форма `#event_handler("event", "proc");` — только привязка
                // к уже объявленной функции, тела нет. Блочная форма —
                // функция без параметров; диспетчеризация по событию — Ч8.
                if !*is_call_form && !body.is_empty() {
                    functions.push(compile_function(name, &[], body)?);
                }
            }
            _ => global_stmts.push(stmt),
        }
    }
    flush_global(&mut functions, &mut global_stmts)?;
    Ok(functions)
}

fn flush_global(
    functions: &mut Vec<CompiledFunction>,
    global_stmts: &mut Vec<&Stmt>,
) -> Result<(), CodegenError> {
    if global_stmts.is_empty() {
        return Ok(());
    }
    let mut gen = FunctionGen::new("<global>".to_string(), Vec::new(), false);
    let stmts: Vec<Stmt> = global_stmts.iter().map(|s| (*s).clone()).collect();
    gen.gen_block(&stmts)?;
    functions.push(gen.finish()?);
    global_stmts.clear();
    Ok(())
}

fn compile_function(
    name: &str,
    params: &[(Option<String>, String)],
    body: &[Stmt],
) -> Result<CompiledFunction, CodegenError> {
    let names: Vec<String> = params.iter().map(|(_, n)| n.clone()).collect();
    let mut gen = FunctionGen::new(name.to_string(), names, true);
    for param in params {
        gen.locals.insert(param.1.clone());
    }
    gen.gen_block(body)?;
    gen.finish()
}

impl FunctionGen {
    fn gen_block(&mut self, stmts: &[Stmt]) -> Result<(), CodegenError> {
        for stmt in stmts {
            self.gen_stmt(stmt)?;
        }
        Ok(())
    }

    fn gen_stmt(&mut self, stmt: &Stmt) -> Result<(), CodegenError> {
        use Stmt::*;
        match stmt {
            Empty => Ok(()),
            Expr(expr) => {
                self.gen_expr(expr)?;
                self.emit(Op::Pop);
                Ok(())
            }
            Return { value } => {
                match value {
                    Some(e) => self.gen_expr(e)?,
                    None => self.push_const(Value::Null)?,
                }
                self.emit(Op::Return);
                Ok(())
            }
            VarDecl { name, value, .. } => {
                self.mark_local(name);
                match value {
                    Some(v) => {
                        self.gen_expr(v)?;
                        self.store_name(name)?;
                    }
                    None => {
                        // Неинициализированный локал — Null (VM-семантика).
                        self.push_const(Value::Null)?;
                        self.store_name(name)?;
                    }
                }
                Ok(())
            }
            Assign { target, value } => self.gen_assign(target, value, false),
            AssignAddr { .. } => Err(CodegenError::Unsupported("&var assignment".into())),
            If {
                cond,
                then_branch,
                else_branch,
                has_else,
            } => {
                self.gen_expr(cond)?;
                let jif = self.emit_jump(Op::JumpIfFalse);
                self.gen_block(then_branch)?;
                if *has_else {
                    let jmp = self.emit_jump(Op::Jump);
                    self.patch(jif, self.code.len())?;
                    self.gen_block(else_branch)?;
                    self.patch(jmp, self.code.len())?;
                } else {
                    self.patch(jif, self.code.len())?;
                }
                Ok(())
            }
            While { cond, body } => {
                let loop_start = self.code.len();
                self.gen_expr(cond)?;
                let jif = self.emit_jump(Op::JumpIfFalse);
                self.control.push(ControlCtx {
                    kind: CtxKind::Loop,
                    ..ControlCtx::default()
                });
                let result = self.gen_block(body);
                let ctx = self.control.pop().unwrap();
                if result.is_err() {
                    return result;
                }
                for c in ctx.continues {
                    self.patch(c, loop_start)?;
                }
                self.emit2(Op::Jump, u8::try_from(loop_start).map_err(|_| {
                    CodegenError::JumpOutOfRange
                })?, 0);
                let end = self.code.len();
                self.patch(jif, end)?;
                for b in ctx.breaks {
                    self.patch(b, end)?;
                }
                Ok(())
            }
            For {
                init,
                condition,
                post,
                body,
                ..
            } => {
                // Инициализация — выражение-инструкция, результат отбрасывается.
                self.gen_expr(init)?;
                self.emit(Op::Pop);
                match condition {
                    // Storm-форма `for var = 0 { ... }`: без условия тело
                    // исполняется один раз (итерация по коллекции — Ч8).
                    // break/continue всё равно легален: оба ведут к концу тела.
                    None => {
                        self.control.push(ControlCtx {
                            kind: CtxKind::Loop,
                            ..ControlCtx::default()
                        });
                        let result = self.gen_block(body);
                        let ctx = self.control.pop().unwrap();
                        if result.is_err() {
                            return result;
                        }
                        let end = self.code.len();
                        for c in ctx.continues {
                            self.patch(c, end)?;
                        }
                        for b in ctx.breaks {
                            self.patch(b, end)?;
                        }
                        Ok(())
                    }
                    Some(cond) => {
                        let loop_start = self.code.len();
                        self.gen_expr(cond)?;
                        let jif = self.emit_jump(Op::JumpIfFalse);
                        self.control.push(ControlCtx {
                            kind: CtxKind::Loop,
                            ..ControlCtx::default()
                        });
                        let result = self.gen_block(body);
                        let ctx = self.control.pop().unwrap();
                        if result.is_err() {
                            return result;
                        }
                        // `continue` → начало post (или loop_start, если post нет).
                        let post_start = self.code.len();
                        if let Some(post_expr) = post {
                            self.gen_expr(post_expr)?;
                            self.emit(Op::Pop);
                        }
                        for c in ctx.continues {
                            self.patch(c, post_start)?;
                        }
                        self.emit2(Op::Jump, u8::try_from(loop_start).map_err(|_| {
                            CodegenError::JumpOutOfRange
                        })?, 0);
                        let end = self.code.len();
                        self.patch(jif, end)?;
                        for b in ctx.breaks {
                            self.patch(b, end)?;
                        }
                        Ok(())
                    }
                }
            }
            Switch { subject, body } => self.gen_switch(subject, body),
            Block(stmts) => self.gen_block(stmts),
            Label { .. } => Ok(()),
            Case { .. } | Default { .. } => Err(CodegenError::Unsupported(
                "Case/Default outside Switch".into(),
            )),
            EventHandler { .. } | ExternDecl { .. } => Err(CodegenError::Unsupported(
                "event handler / extern decl in codegen".into(),
            )),
            Break => {
                if !self.control.iter().any(|c| c.kind == CtxKind::Loop || c.kind == CtxKind::Switch) {
                    return Err(CodegenError::BreakOutsideLoop);
                }
                let idx = self.emit_jump(Op::Jump);
                self.control
                    .last_mut()
                    .expect("break context checked above")
                    .breaks
                    .push(idx);
                Ok(())
            }
            Continue => {
                // `continue` принадлежит ближайшему циклу (не switch).
                let Some(pos) = self
                    .control
                    .iter()
                    .rposition(|c| c.kind == CtxKind::Loop)
                else {
                    return Err(CodegenError::ContinueOutsideLoop);
                };
                let idx = self.emit_jump(Op::Jump);
                self.control[pos].continues.push(idx);
                Ok(())
            }
            FuncDef { .. } => Err(CodegenError::Unsupported(
                "nested FuncDef".to_string(),
            )),
        }
    }

    /// `switch` — диспетчеризация сравнением subject с каждым `case`.
    ///
    /// В AST тело switch — плоский список инструкций, разрезанный на
    /// сегменты `Case { value, body, has_break }` / `Default { body, .. }`
    /// (границы групп задаёт парсер: тело case собирается до `break;` или
    /// следующего case/`}`). Инструкции до первого case — прелюдия,
    /// эмиттится безусловно.
    ///
    /// VM не имеет Dup, поэтому subject один раз сохраняется в синтетический
    /// локал (уникальный префикс `__switch_`, не встречающийся в корпусе),
    /// и каждый `case` сравнивается с ним через `Eq` + `JumpIfTrue`.
    /// Тело case с `has_break` завершается Jump к концу switch; без
    /// `has_break` — fallthrough в следующее тело. `break;` внутри тела
    /// обрабатывается через `ControlCtx`.
    fn gen_switch(&mut self, subject: &Expr, body: &[Stmt]) -> Result<(), CodegenError> {
        let tmp = format!("__switch_{}", self.tmp_counter);
        self.tmp_counter += 1;
        self.mark_local(&tmp);

        // Разрезаем body на прелюдию и сегменты (value, stmts, has_break).
        // Тела клонируются: gen_block принимает &[Stmt], а не &[&Stmt].
        let mut prelude: Vec<&Stmt> = Vec::new();
        let mut segments: Vec<(Option<&Expr>, Vec<Stmt>, bool)> = Vec::new();
        for stmt in body {
            match stmt {
                Stmt::Case {
                    value,
                    body: case_body,
                    has_break,
                } => segments.push((Some(value), case_body.clone(), *has_break)),
                Stmt::Default {
                    body: def_body,
                    has_break,
                } => segments.push((None, def_body.clone(), *has_break)),
                // Пустые `;` между case-метками — шум парсера, пропускаем.
                Stmt::Empty => {}
                _ => {
                    if segments.is_empty() {
                        prelude.push(stmt);
                    } else {
                        return Err(CodegenError::Unsupported(
                            "stmt between switch cases".into(),
                        ));
                    }
                }
            }
        }

        for stmt in &prelude {
            self.gen_stmt(stmt)?;
        }

        self.gen_expr(subject)?;
        self.store_name(&tmp)?;

        self.control.push(ControlCtx {
            kind: CtxKind::Switch,
            ..ControlCtx::default()
        });
        let mut result = Ok(());

        // Сначала: тест каждого case (Eq + JumpIfTrue → тело).
        // Default получает обычный Jump к своему телу после всех тестов.
        let mut body_jumps: Vec<usize> = Vec::new();
        if result.is_ok() {
            for (value, _, _) in &segments {
                match value {
                    Some(case_value) => {
                        self.load_name(&tmp)?;
                        self.gen_expr(case_value)?;
                        self.emit(Op::Eq);
                        body_jumps.push(self.emit_jump(Op::JumpIfTrue));
                    }
                    None => body_jumps.push(self.emit_jump(Op::Jump)),
                }
            }
        }

        // Ни один case не совпал → Jump к концу (если нет Default, тела
        // case не выполняются; с Default его Jump уже ведёт в тело).
        let end_jump = if result.is_ok() {
            Some(self.emit_jump(Op::Jump))
        } else {
            None
        };

        // Тела по порядку; fallthrough при отсутствии has_break.
        if result.is_ok() {
            for ((_, case_body, has_break), jump) in segments.iter().zip(body_jumps.iter()) {
                if let Err(e) = self.patch(*jump, self.code.len()) {
                    result = Err(e);
                    break;
                }
                if let Err(e) = self.gen_block(case_body) {
                    result = Err(e);
                    break;
                }
                if *has_break && result.is_ok() {
                    let j = self.emit_jump(Op::Jump);
                    if let Some(ctx) = self.control.last_mut() {
                        ctx.breaks.push(j);
                    }
                }
            }
        }

        let ctx = self.control.pop().unwrap();
        if result.is_ok() {
            if let Some(ej) = end_jump {
                self.patch(ej, self.code.len())?;
            }
            for b in ctx.breaks {
                self.patch(b, self.code.len())?;
            }
        }
        result
    }
}

impl FunctionGen {
    fn argc(&self, count: usize) -> Result<u8, CodegenError> {
        u8::try_from(count).map_err(|_| CodegenError::TooManyArgs)
    }

    fn gen_expr(&mut self, expr: &Expr) -> Result<(), CodegenError> {
        use Expr::*;
        match expr {
            Int(v) => self.push_const(Value::Int(*v)),
            Float(v) => self.push_const(Value::Float(*v)),
            Str(s) => self.push_const(Value::Str(s.clone())),
            Ident(name) => self.load_name(name),
            Index { base, index } => {
                self.gen_expr(base)?;
                self.gen_expr(index)?;
                self.emit(Op::LoadIndex);
                Ok(())
            }
            Member { base, name } => {
                self.gen_expr(base)?;
                let idx = self.add_const(Value::Str(name.clone()))?;
                self.emit2(Op::LoadMember, idx, 0);
                Ok(())
            }
            MemberDyn { base, name } => {
                self.gen_expr(base)?;
                self.gen_expr(&Ident(name.clone()))?;
                self.emit(Op::LoadMemberDyn);
                Ok(())
            }
            Call { name, args } => {
                let argc = self.argc(args.len())?;
                for arg in args {
                    self.gen_expr(arg)?;
                }
                let idx = self.add_const(Value::Str(name.clone()))?;
                self.emit2(Op::Call, idx, argc);
                Ok(())
            }
            DynCall { target, args } => {
                // На стеке: base (Null), key (строка переменной), аргументы.
                self.push_const(Value::Null)?;
                self.gen_expr(&Ident(target.clone()))?;
                let argc = self.argc(args.len())?;
                for arg in args {
                    self.gen_expr(arg)?;
                }
                self.emit2(Op::DynCall, 0, argc);
                Ok(())
            }
            Binary { op, lhs, rhs } => self.gen_binary(*op, lhs, rhs),
            Unary { op, operand } => match op {
                UnOp::Plus => self.gen_expr(operand),
                UnOp::Minus => {
                    self.gen_expr(operand)?;
                    self.emit(Op::Neg);
                    Ok(())
                }
                UnOp::Not => {
                    self.gen_expr(operand)?;
                    self.emit(Op::Not);
                    Ok(())
                }
            },
            Assign { target, value } => self.gen_assign(target, value, true),
            Array(items) => {
                for item in items {
                    self.gen_expr(item)?;
                }
                self.emit2(Op::BuildArray, u8::try_from(items.len()).map_err(|_| {
                    CodegenError::TooManyArgs
                })?, 0);
                Ok(())
            }
            Seq(items) => {
                if items.is_empty() {
                    return self.push_const(Value::Null);
                }
                for item in &items[..items.len() - 1] {
                    self.gen_expr(item)?;
                    self.emit(Op::Pop);
                }
                self.gen_expr(items.last().unwrap())
            }
            Addr(_) => Err(CodegenError::Unsupported("&var (Addr)".into())),
        }
    }

    fn gen_binary(&mut self, op: BinOp, left: &Expr, right: &Expr) -> Result<(), CodegenError> {
        use BinOp::*;
        // `And`/`Or` в VM без короткого замыкания — эмитим jump-цепочку
        // с нормализацией результата в 0/1.
        match op {
            And => {
                self.gen_expr(left)?;
                let jif1 = self.emit_jump(Op::JumpIfFalse);
                self.gen_expr(right)?;
                let jif2 = self.emit_jump(Op::JumpIfFalse);
                self.push_const(Value::Int(1))?;
                let jmp = self.emit_jump(Op::Jump);
                let zero = self.code.len();
                self.patch(jif1, zero)?;
                self.patch(jif2, zero)?;
                self.push_const(Value::Int(0))?;
                self.patch(jmp, self.code.len())?;
                Ok(())
            }
            Or => {
                self.gen_expr(left)?;
                let jif = self.emit_jump(Op::JumpIfFalse);
                self.push_const(Value::Int(1))?;
                let jmp = self.emit_jump(Op::Jump);
                self.patch(jif, self.code.len())?;
                self.gen_expr(right)?;
                let jif2 = self.emit_jump(Op::JumpIfFalse);
                self.push_const(Value::Int(1))?;
                let jmp2 = self.emit_jump(Op::Jump);
                let zero = self.code.len();
                self.patch(jif2, zero)?;
                self.push_const(Value::Int(0))?;
                self.patch(jmp, self.code.len())?;
                self.patch(jmp2, self.code.len())?;
                Ok(())
            }
            _ => {
                let vm_op = match op {
                    Eq => Op::Eq,
                    Ne => Op::Ne,
                    Lt => Op::Lt,
                    Le => Op::Le,
                    Gt => Op::Gt,
                    Ge => Op::Ge,
                    Add => Op::Add,
                    Sub => Op::Sub,
                    Mul => Op::Mul,
                    Div => Op::Div,
                    Mod => Op::Mod,
                    Pow => Op::Pow,
                    BitAnd => Op::BitAnd,
                    BitOr => Op::BitOr,
                    And | Or => unreachable!("And/Or handled above"),
                };
                self.gen_expr(left)?;
                self.gen_expr(right)?;
                self.emit(vm_op);
                Ok(())
            }
        }
    }

    /// Присвоение. `as_expr == true` — присваивание как выражение:
    /// после store значение перезагружается на стек.
    fn gen_assign(&mut self, target: &Expr, value: &Expr, as_expr: bool) -> Result<(), CodegenError> {
        match target {
            Expr::Ident(name) => {
                self.gen_expr(value)?;
                self.store_name(name)?;
                if as_expr {
                    self.load_name(name)?;
                }
                Ok(())
            }
            Expr::Index { base, index } => {
                self.gen_expr(base)?;
                self.gen_expr(index)?;
                self.gen_expr(value)?;
                self.emit(Op::StoreIndex);
                if as_expr {
                    self.gen_expr(target)?;
                }
                Ok(())
            }
            Expr::Member { base, name } => {
                self.gen_expr(base)?;
                self.gen_expr(value)?;
                let idx = self.add_const(Value::Str(name.clone()))?;
                self.emit2(Op::StoreMember, idx, 0);
                if as_expr {
                    self.gen_expr(target)?;
                }
                Ok(())
            }
            Expr::MemberDyn { base, name } => {
                self.gen_expr(base)?;
                self.gen_expr(&Expr::Ident(name.clone()))?;
                self.gen_expr(value)?;
                self.emit(Op::StoreMemberDyn);
                if as_expr {
                    self.gen_expr(target)?;
                }
                Ok(())
            }
            _ => Err(CodegenError::UnsupportedAssignTarget),
        }
    }
}

