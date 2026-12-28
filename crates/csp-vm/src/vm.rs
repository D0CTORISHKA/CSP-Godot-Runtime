//!
//! Tree-walking интерпретатор поверх AST. Формулировка поведения — через
//! семантику движка (refs/storm-engine/src/libs/core/src/data.cpp):
//!
//! - `Divide`/`Modul` (data.cpp:1469, 1543): int/int → C++-семантика
//!   (усечение к нулю, C-style `%`), деление на ноль → ошибка рантайма
//!   ("Divide by zero"); mixed int/float → promotion в float.
//! - `Plus`/`Minus`/`Multiply`: аналогично, с приведением типов.
//! - `Power` (data.cpp:1336): int^int — итеративное умножение int32;
//!   int^отрицательный — квилт движка (`lValue = 1/lBase` в цикле),
//!   фиксируем как есть (Ч6).
//!
//! # Отложено на Ч6 (таблицы символов / резолв)
//!
//! - DynCall, Member, MemberDyn, Index, Addr — резолв требует VarTab.
//! - Switch/Case — резолв меток.
//! - FuncDef объявляется при register_program, вызывается через call().

use crate::ast::{AddrOf, BinOp, Expr, Stmt, UnOp};

/// Ошибка VM.
use crate::bytecode::Op;
#[derive(Debug, Clone, PartialEq)]
pub enum VmError {
    /// Неизвестная функция.
    UnknownFunction(String),
    /// Неизвестная переменная (нет в локалях/глобалах).
    UnknownVariable(String),
    /// Деление на ноль (движок: "Divide by zero", data.cpp:1494).
    DivByZero,
    /// Неверный операнд (тип mismatch).
    TypeMismatch(String),
    /// Не реализовано (Ч6).
    NotImplemented(&'static str),
    /// Break/continue вне цикла.
    BreakOutsideLoop,
}

impl std::fmt::Display for VmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VmError::UnknownFunction(name) => write!(f, "unknown function '{}'", name),
            VmError::UnknownVariable(name) => write!(f, "unknown variable '{}'", name),
            VmError::DivByZero => write!(f, "Divide by zero"),
            VmError::TypeMismatch(msg) => write!(f, "type mismatch: {}", msg),
            VmError::NotImplemented(what) => write!(f, "not implemented: {}", what),
            VmError::BreakOutsideLoop => write!(f, "break/continue outside loop"),
        }
    }
}

impl std::error::Error for VmError {}

/// Значение VM.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// Целое (int32 в движке).
    Int(i32),
    /// Вещественное (float в движке).
    Float(f32),
    /// Строка (строковая переменная движка).
    Str(String),
    /// Null (нет значения / void).
    Null,
}

impl Value {
    /// Истинность (движок: nonzero int / non-empty string).
    pub fn truthy(&self) -> bool {
        match self {
            Value::Int(n) => *n != 0,
            Value::Float(f) => *f != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::Null => false,
        }
    }
}

/// Фрейм функции (locals).
#[derive(Debug, Clone, Default)]
pub struct Frame {
    /// Локальные переменные (имя → значение).
    locals: std::collections::HashMap<String, Value>,
    /// Глобальные переменные (имя → значение).
    globals: std::collections::HashMap<String, Value>,
    /// Массивы (имя → элементы). Storm-массивы — flat Vec<Value>.
    arrays: std::collections::HashMap<String, Vec<Value>>,
    /// Стек вызовов (для отладки).
    stack: Vec<String>,
}

/// Извлечь i64 из Value (для битовых операций); не-Int → 0.
fn as_i64(v: &Value) -> i64 {
    match v {
        Value::Int(n) => *n as i64,
        Value::Float(f) => *f as i64,
        _ => 0,
    }
}

impl Frame {
    pub fn new() -> Self {
        Self::default()
    }

    /// Получить значение переменной (locals → globals).
    pub fn get(&self, name: &str) -> Option<Value> {
        self.locals.get(name).cloned().or_else(|| self.globals.get(name).cloned())
    }

    /// Установить значение переменной (locals, если есть, иначе globals).
    pub fn set(&mut self, name: &str, value: Value) {
        if self.locals.contains_key(name) {
            self.locals.insert(name.to_string(), value);
        } else if self.globals.contains_key(name) {
            self.globals.insert(name.to_string(), value);
        } else {
            // Новая переменная → глобал (semantics: объявление = первое присваивание).
            self.globals.insert(name.to_string(), value);
        }
    }

    /// Объявить локальную переменную (frame-scoped).
    pub fn declare_local(&mut self, name: &str, value: Value) {
        self.locals.insert(name.to_string(), value);
    }
}

/// Сигнал управления цикла (break/continue).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ControlFlow {
    Normal,
    Break,
    Continue,
}

/// VM-интерпретатор.
pub struct Vm {
    frame: Frame,
    control: ControlFlow,
    /// FuncTab: имя функции → (параметры, тело).
    func_table: std::collections::HashMap<String, (Vec<(Option<String>, String)>, Vec<Stmt>)>,
}

impl Vm {
    pub fn new() -> Self {
        Self {
            frame: Frame::new(),
            control: ControlFlow::Normal,
            func_table: std::collections::HashMap::new(),
        }
    }

    /// Выполнить список инструкций (тело функции).
    /// Останавливается на Break/Continue (управляется циклом-владельцем).
    pub fn exec(&mut self, stmts: &[Stmt]) -> Result<Value, VmError> {
        let mut last = Value::Null;
        for stmt in stmts {
            last = self.exec_stmt(stmt)?;
            if self.control != ControlFlow::Normal {
                break;
            }
        }
        Ok(last)
    }

    /// Выполнить инструкцию.
    pub fn exec_stmt(&mut self, stmt: &Stmt) -> Result<Value, VmError> {
        match stmt {
            Stmt::Empty => Ok(Value::Null),
            Stmt::Expr(expr) => self.eval_expr(expr).map(|_| Value::Null),
            Stmt::Assign { target, value } => {
                let val = self.eval_expr(value)?;
                self.assign(target, val)?;
                Ok(Value::Null)
            }
            Stmt::If { cond, then_branch, else_branch, has_else } => {
                let c = self.eval_expr(cond)?;
                if c.truthy() {
                    self.exec(then_branch)
                } else if *has_else {
                    self.exec(else_branch)
                } else {
                    Ok(Value::Null)
                }
            }
            Stmt::While { cond, body } => {
                let mut last = Value::Null;
                loop {
                    let c = self.eval_expr(cond)?;
                    if !c.truthy() {
                        break;
                    }
                    last = self.exec(body)?;
                    match self.control {
                        ControlFlow::Break => { self.control = ControlFlow::Normal; break; }
                        ControlFlow::Continue => { self.control = ControlFlow::Normal; continue; }
                        ControlFlow::Normal => {}
                    }
                }
                Ok(last)
            }
            Stmt::For { var, init, condition, post, body } => {
                let init_val = self.eval_expr(init)?;
                if !var.is_empty() {
                    self.frame.declare_local(var, init_val);
                }
                let mut last = Value::Null;
                let mut iteration_count = 0u32;
                let max_iterations = 10000; // safety guard against infinite loops
                loop {
                    // Проверка условия:
                    // - C-style: condition is Some(expr), проверяем её
                    // - Simplified: condition is None, проверяем var != 0
                    let should_continue = if let Some(cond) = &condition {
                        let cond_val = self.eval_expr(cond)?;
                        cond_val.truthy()
                    } else if !var.is_empty() {
                        let v = self.frame.get(var).unwrap_or(Value::Null);
                        v.truthy()
                    } else {
                        false
                    };
                    if !should_continue {
                        break;
                    }
                    // Safety guard: if loop runs too long, break
                    if iteration_count > 0 && iteration_count % max_iterations == 0 {
                        break;
                    }
                    last = self.exec(body)?;
                    // Обработка break/continue из тела цикла.
                    match self.control {
                        ControlFlow::Break => { self.control = ControlFlow::Normal; break; }
                        ControlFlow::Continue => { self.control = ControlFlow::Normal; }
                        ControlFlow::Normal => {}
                    }
                    iteration_count += 1;
                    // Инкремент для упрощённой формы: var += 1
                    if condition.is_none() && !var.is_empty() {
                        if let Some(Value::Int(mut n)) = self.frame.get(var) {
                            n += 1;
                            self.frame.set(var, Value::Int(n));
                        } else {
                            break;
                        }
                    }
                    // C-style post-expression
                    if let Some(post_expr) = &post {
                        self.eval_expr(post_expr)?;
                    }
                }
                Ok(last)
            }
            Stmt::Return { value } => {
                let val = match value {
                    Some(e) => self.eval_expr(e)?,
                    None => Value::Null,
                };
                // Return — выход из функции (implementation: panic-like,
                // в реальном движке — jump to exit; tree-walking — просто return).
                Ok(val)
            }
            Stmt::Break => {
                self.control = ControlFlow::Break;
                Ok(Value::Null)
            }
            Stmt::Continue => {
                self.control = ControlFlow::Continue;
                Ok(Value::Null)
            }
            Stmt::Switch { subject, body } => {
                let subj = self.eval_expr(subject)?;
                // Найти первый Case, совпадающий по subject; исполнить его тело.
                for case_stmt in body {
                    if let Stmt::Case { value, body: case_body, .. } = case_stmt {
                        let case_val = self.eval_expr(value)?;
                        if self.value_eq(&subj, &case_val) {
                            return self.exec(case_body);
                        }
                    }
                }
                Ok(Value::Null) // нет совпадения — no default в storm switch
            }
            Stmt::Case { .. } => Ok(Value::Null), // case исполняется только внутри Switch
            Stmt::Label { .. } => Ok(Value::Null), // метка — no-op (Ч6 резолв)
            Stmt::EventHandler { name, body, .. } => {
                // Зарегистрировать обработчик события как функцию с префиксом.
                let func_name = format!("_event_{}", name);
                self.register_func(func_name, vec![], body.clone());
                Ok(Value::Null)
            }
            Stmt::ExternDecl { .. } => Ok(Value::Null), // прототип — no-op
            Stmt::FuncDef { name, params, body, .. } => {
                // Сохранить функцию в func_table.
                self.func_table.insert(name.clone(), (params.clone(), body.clone()));
                Ok(Value::Null)
            }
            Stmt::VarDecl { name, value, .. } => {
                let val = match value {
                    Some(e) => self.eval_expr(e)?,
                    None => Value::Null,
                };
                // VarDecl → глобал (semantics: объявление = VarTab; tree-walking — globals).
                self.frame.set(name, val);
                Ok(Value::Null)
            }
            Stmt::AssignAddr { addr, value } => {
                let val = self.eval_expr(value)?;
                self.assign_addr(addr, val)?;
                Ok(Value::Null)
            }
        }
    }

    /// Равенство значений для switch/case (Int/Float/Str/Bool/Null).
    fn value_eq(&self, a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Int(x), Value::Int(y)) => x == y,
            (Value::Float(x), Value::Float(y)) => x == y,
            (Value::Str(x), Value::Str(y)) => x == y,
            (Value::Null, Value::Null) => true,
            _ => false,
        }
    }

    fn assign(&mut self, target: &Expr, value: Value) -> Result<(), VmError> {
        match target {
            Expr::Ident(name) => {
                self.frame.set(name, value);
                Ok(())
            }
            Expr::Index { base, index } => {
                // arr[i] = value — запись в массив.
                let base_name = match &**base {
                    Expr::Ident(n) => n.clone(),
                    _ => return Err(VmError::NotImplemented("index assign: non-ident base")),
                };
                let idx_val = self.eval_expr(index)?;
                let idx = match idx_val {
                    Value::Int(n) if n >= 0 => n as usize,
                    Value::Float(f) if f >= 0.0 => f as usize,
                    _ => return Err(VmError::NotImplemented("index assign: negative/non-int")),
                };
                let arr = self.frame.arrays.entry(base_name).or_default();
                if idx >= arr.len() {
                    arr.resize(idx + 1, Value::Null);
                }
                arr[idx] = value;
                Ok(())
            }
            Expr::Addr(addr) => self.assign_addr(addr, value),
            _ => Err(VmError::NotImplemented("assign to non-ident")),
        }
    }

    fn assign_addr(&mut self, addr: &AddrOf, value: Value) -> Result<(), VmError> {
        // Присвоить значение в переменную.
        self.frame.set(&addr.var, value);
        Ok(())
    }

    /// Вычислить выражение.
    pub fn eval_expr(&mut self, expr: &Expr) -> Result<Value, VmError> {
        match expr {
            Expr::Int(n) => Ok(Value::Int(*n)),
            Expr::Float(f) => Ok(Value::Float(*f)),
            Expr::Str(s) => Ok(Value::Str(s.clone())),
            Expr::Ident(name) => {
                self.frame.get(name).ok_or_else(|| VmError::UnknownVariable(name.clone()))
            }
            Expr::Call { name, args } => self.call_function(name, args),
            Expr::Binary { op, lhs, rhs } => self.eval_binary(*op, lhs, rhs),
            Expr::Unary { op, operand } => self.eval_unary(*op, operand),
            Expr::Addr(addr) => {
                // &var — адрес переменной. В VM нет указателей,
                // но если используется, можно вернуть само значение.
                self.frame.get(&addr.var)
                    .ok_or_else(|| VmError::UnknownVariable(addr.var.clone()))
            }
            Expr::Index { base, index } => {
                // arr[i] — чтение из массива.
                let base_name = match &**base {
                    Expr::Ident(n) => n.clone(),
                    _ => return Err(VmError::NotImplemented("index read: non-ident base")),
                };
                let idx_val = self.eval_expr(index)?;
                let idx = match idx_val {
                    Value::Int(n) if n >= 0 => n as usize,
                    Value::Float(f) if f >= 0.0 => f as usize,
                    _ => return Err(VmError::NotImplemented("index read: negative/non-int")),
                };
                match self.frame.arrays.get(&base_name) {
                    Some(arr) => Ok(arr.get(idx).cloned().unwrap_or(Value::Null)),
                    None => Ok(Value::Null),
                }
            }
            Expr::Member { .. } => Err(VmError::NotImplemented("object member access (Ч6: object system)")),
            Expr::MemberDyn { .. } => Err(VmError::NotImplemented("object dynamic member access (Ч6: object system)")),
            Expr::DynCall { target, args } => {
                // Динамический вызов: интерпретируем target как имя функции.
                self.call_function(target, args)
            }
        }
    }

    fn eval_binary(&mut self, op: BinOp, lhs: &Expr, rhs: &Expr) -> Result<Value, VmError> {
        // Короткое замыкание для && / ||.
        match op {
            BinOp::And => {
                let l = self.eval_expr(lhs)?;
                if !l.truthy() {
                    return Ok(l);
                }
                return self.eval_expr(rhs);
            }
            BinOp::Or => {
                let l = self.eval_expr(lhs)?;
                if l.truthy() {
                    return Ok(l);
                }
                return self.eval_expr(rhs);
            }
            _ => {}
        }

        let l = self.eval_expr(lhs)?;
        let r = self.eval_expr(rhs)?;

        match op {
            BinOp::Add => self.arith_add(l, r),
            BinOp::Sub => self.arith_sub(l, r),
            BinOp::Mul => self.arith_mul(l, r),
            BinOp::Div => self.arith_div(l, r),
            BinOp::Mod => self.arith_mod(l, r),
            BinOp::Pow => self.arith_pow(l, r),
            BinOp::Eq => Ok(Value::Int((l == r) as i32)),
            BinOp::Ne => Ok(Value::Int((l != r) as i32)),
            BinOp::Gt => self.arith_cmp(l, r, |a, b| a > b),
            BinOp::Ge => self.arith_cmp(l, r, |a, b| a >= b),
            BinOp::BitAnd => {
                let (li, ri) = (as_i64(&l), as_i64(&r));
                Ok(Value::Int((li & ri) as i32))
            }
            BinOp::BitOr => {
                let (li, ri) = (as_i64(&l), as_i64(&r));
                Ok(Value::Int((li | ri) as i32))
            }
            BinOp::Lt => self.arith_cmp(l, r, |a, b| a < b),
            BinOp::Le => self.arith_cmp(l, r, |a, b| a <= b),
            BinOp::And | BinOp::Or => unreachable!(),
        }
    }

    fn arith_add(&self, l: Value, r: Value) -> Result<Value, VmError> {
        match (l, r) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a.wrapping_add(b))),
            (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a + b)),
            (Value::Int(a), Value::Float(b)) => Ok(Value::Float(a as f32 + b)),
            (Value::Float(a), Value::Int(b)) => Ok(Value::Float(a + b as f32)),
            (Value::Str(a), Value::Str(b)) => Ok(Value::Str(a + &b)),
            (Value::Str(mut a), Value::Int(b)) => {
                a.push_str(&b.to_string());
                Ok(Value::Str(a))
            }
            (Value::Str(mut a), Value::Float(b)) => {
                a.push_str(&b.to_string());
                Ok(Value::Str(a))
            }
            _ => Err(VmError::TypeMismatch("add incompatible types".to_string())),
        }
    }

    fn arith_sub(&self, l: Value, r: Value) -> Result<Value, VmError> {
        match (l, r) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a.wrapping_sub(b))),
            (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a - b)),
            (Value::Int(a), Value::Float(b)) => Ok(Value::Float(a as f32 - b)),
            (Value::Float(a), Value::Int(b)) => Ok(Value::Float(a - b as f32)),
            _ => Err(VmError::TypeMismatch("sub requires numeric".to_string())),
        }
    }

    fn arith_mul(&self, l: Value, r: Value) -> Result<Value, VmError> {
        match (l, r) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a.wrapping_mul(b))),
            (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a * b)),
            (Value::Int(a), Value::Float(b)) => Ok(Value::Float(a as f32 * b)),
            (Value::Float(a), Value::Int(b)) => Ok(Value::Float(a * b as f32)),
            _ => Err(VmError::TypeMismatch("mul requires numeric".to_string())),
        }
    }

    fn arith_div(&self, l: Value, r: Value) -> Result<Value, VmError> {
        match (l, r) {
            (Value::Int(a), Value::Int(b)) => {
                if b == 0 {
                    return Err(VmError::DivByZero);
                }
                Ok(Value::Int(a / b)) // C++: truncation toward zero
            }
            (Value::Float(a), Value::Float(b)) => {
                if b == 0.0 {
                    return Err(VmError::DivByZero);
                }
                Ok(Value::Float(a / b))
            }
            (Value::Int(a), Value::Float(b)) => {
                if b == 0.0 {
                    return Err(VmError::DivByZero);
                }
                Ok(Value::Float(a as f32 / b))
            }
            (Value::Float(a), Value::Int(b)) => {
                if b == 0 {
                    return Err(VmError::DivByZero);
                }
                Ok(Value::Float(a / b as f32))
            }
            _ => Err(VmError::TypeMismatch("div requires numeric".to_string())),
        }
    }

    fn arith_mod(&self, l: Value, r: Value) -> Result<Value, VmError> {
        match (l, r) {
            (Value::Int(a), Value::Int(b)) => {
                if b == 0 {
                    return Err(VmError::DivByZero);
                }
                Ok(Value::Int(a % b)) // C++: sign follows dividend
            }
            (Value::Float(a), Value::Float(b)) => {
                if b == 0.0 {
                    return Err(VmError::DivByZero);
                }
                Ok(Value::Float(a % b))
            }
            (Value::Int(a), Value::Float(b)) => {
                if b == 0.0 {
                    return Err(VmError::DivByZero);
                }
                Ok(Value::Float(a as f32 % b))
            }
            (Value::Float(a), Value::Int(b)) => {
                if b == 0 {
                    return Err(VmError::DivByZero);
                }
                Ok(Value::Float(a % b as f32))
            }
            _ => Err(VmError::TypeMismatch("mod requires numeric".to_string())),
        }
    }

    fn arith_pow(&self, l: Value, r: Value) -> Result<Value, VmError> {
        match (l, r) {
            (Value::Int(base), Value::Int(exp)) => {
                // Движок (data.cpp:1348): итеративное умножение int32.
                if exp == 0 {
                    return Ok(Value::Int(1));
                }
                let mut result = base;
                for _ in 1..exp {
                    result = result.wrapping_mul(base);
                }
                Ok(Value::Int(result))
            }
            (Value::Float(base), Value::Float(exp)) => Ok(Value::Float(base.powf(exp))),
            (Value::Int(base), Value::Float(exp)) => Ok(Value::Float((base as f32).powf(exp))),
            (Value::Float(base), Value::Int(exp)) => {
                Ok(Value::Float(base.powf(exp as f32)))
            }
            _ => Err(VmError::TypeMismatch("pow requires numeric".to_string())),
        }
    }

    fn arith_cmp<F>(&self, l: Value, r: Value, cmp: F) -> Result<Value, VmError>
    where
        F: FnOnce(f64, f64) -> bool,
    {
        let (a, b) = match (l, r) {
            (Value::Int(a), Value::Int(b)) => (a as f64, b as f64),
            (Value::Float(a), Value::Float(b)) => (a as f64, b as f64),
            (Value::Int(a), Value::Float(b)) => (a as f64, b as f64),
            (Value::Float(a), Value::Int(b)) => (a as f64, b as f64),
            _ => return Err(VmError::TypeMismatch("cmp requires numeric".to_string())),
        };
        Ok(Value::Int(cmp(a, b) as i32))
    }

    fn eval_unary(&mut self, op: UnOp, operand: &Expr) -> Result<Value, VmError> {
        let val = self.eval_expr(operand)?;
        match op {
            UnOp::Plus => Ok(val), // NO-OP (движок: L5 не эмитит токен)
            UnOp::Minus => match val {
                Value::Int(n) => Ok(Value::Int(n.wrapping_neg())),
                Value::Float(f) => Ok(Value::Float(-f)),
                _ => Err(VmError::TypeMismatch("unary minus requires numeric".to_string())),
            },
            UnOp::Not => Ok(Value::Int(!val.truthy() as i32)),
        }
    }

    /// Зарегистрировать функцию в func_table.
    pub fn register_func(&mut self, name: String, params: Vec<(Option<String>, String)>, body: Vec<Stmt>) {
        self.func_table.insert(name, (params, body));
    }

    fn call_function(&mut self, name: &str, args: &[Expr]) -> Result<Value, VmError> {
        // Найти функцию в func_table и скопировать.
        let (params, body) = self.func_table.get(name)
            .cloned()
            .ok_or_else(|| VmError::UnknownVariable(name.into()))?;

        // Привязать аргументы к параметрам.
        let mut new_frame = Frame::new();
        for (i, (_, param_name)) in params.iter().enumerate() {
            if i < args.len() {
                let val = self.eval_expr(&args[i])?;
                new_frame.declare_local(param_name, val);
            }
        }

        // Выполнить тело функции.
        let saved_frame = std::mem::replace(&mut self.frame, new_frame);
        let result = self.exec(&body);
        self.frame = saved_frame;

        result
    }
}

impl Default for Vm {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_truthy() {
        assert!(Value::Int(1).truthy());
        assert!(!Value::Int(0).truthy());
        assert!(Value::Float(1.0).truthy());
        assert!(!Value::Float(0.0).truthy());
        assert!(Value::Str("x".into()).truthy());
        assert!(!Value::Str("".into()).truthy());
        assert!(!Value::Null.truthy());
    }

    #[test]
    fn frame_get_set() {
        let mut f = Frame::new();
        f.declare_local("x", Value::Int(42));
        assert_eq!(f.get("x"), Some(Value::Int(42)));
        f.set("x", Value::Int(99));
        assert_eq!(f.get("x"), Some(Value::Int(99)));
        assert_eq!(f.get("y"), None);
    }

    #[test]
    fn eval_int_literal() {
        let mut vm = Vm::new();
        assert_eq!(vm.eval_expr(&Expr::Int(42)).unwrap(), Value::Int(42));
    }

    #[test]
    fn eval_str_literal() {
        let mut vm = Vm::new();
        assert_eq!(
            vm.eval_expr(&Expr::Str("hello".into())).unwrap(),
            Value::Str("hello".into())
        );
    }

    #[test]
    fn eval_ident_unknown() {
        let mut vm = Vm::new();
        let res = vm.eval_expr(&Expr::Ident("x".into()));
        assert_eq!(res.unwrap_err(), VmError::UnknownVariable("x".into()));
    }

    #[test]
    fn eval_vardecl_and_ident() {
        let mut vm = Vm::new();
        vm.exec_stmt(&Stmt::VarDecl {
            ty: None,
            name: "x".into(),
            value: Some(Box::new(Expr::Int(42))),
        })
        .unwrap();
        assert_eq!(vm.eval_expr(&Expr::Ident("x".into())).unwrap(), Value::Int(42));
    }

    #[test]
    fn eval_assign() {
        let mut vm = Vm::new();
        vm.exec_stmt(&Stmt::VarDecl {
            ty: None,
            name: "x".into(),
            value: Some(Box::new(Expr::Int(1))),
        })
        .unwrap();
        vm.exec_stmt(&Stmt::Assign {
            target: Box::new(Expr::Ident("x".into())),
            value: Box::new(Expr::Int(99)),
        })
        .unwrap();
        assert_eq!(vm.eval_expr(&Expr::Ident("x".into())).unwrap(), Value::Int(99));
    }

    #[test]
    fn eval_binary_arith() {
        let mut vm = Vm::new();
        let e = Expr::Binary {
            op: BinOp::Add,
            lhs: Box::new(Expr::Int(10)),
            rhs: Box::new(Expr::Int(32)),
        };
        assert_eq!(vm.eval_expr(&e).unwrap(), Value::Int(42));
    }

    #[test]
    fn eval_binary_div_zero() {
        let mut vm = Vm::new();
        let e = Expr::Binary {
            op: BinOp::Div,
            lhs: Box::new(Expr::Int(10)),
            rhs: Box::new(Expr::Int(0)),
        };
        assert_eq!(vm.eval_expr(&e).unwrap_err(), VmError::DivByZero);
    }

    #[test]
    fn eval_short_circuit_and() {
        let mut vm = Vm::new();
        // 0 && unknown_var → 0 (не вычисляет rhs)
        let e = Expr::Binary {
            op: BinOp::And,
            lhs: Box::new(Expr::Int(0)),
            rhs: Box::new(Expr::Ident("undefined".into())),
        };
        assert_eq!(vm.eval_expr(&e).unwrap(), Value::Int(0));
    }

    #[test]
    fn eval_if_truthy() {
        let mut vm = Vm::new();
        let s = Stmt::If {
            cond: Expr::Int(1),
            then_branch: vec![Stmt::VarDecl {
                ty: None,
                name: "x".into(),
                value: Some(Box::new(Expr::Int(42))),
            }],
            else_branch: vec![],
            has_else: false,
        };
        vm.exec_stmt(&s).unwrap();
        assert_eq!(vm.eval_expr(&Expr::Ident("x".into())).unwrap(), Value::Int(42));
    }

    #[test]
    fn eval_while_loop() {
        let mut vm = Vm::new();
        // while (i < 10) i = i + 1 — через Stmt::While
        vm.exec_stmt(&Stmt::VarDecl {
            ty: None,
            name: "i".into(),
            value: Some(Box::new(Expr::Int(0))),
        })
        .unwrap();
        vm.exec_stmt(&Stmt::While {
            cond: Expr::Binary {
                op: BinOp::Lt,
                lhs: Box::new(Expr::Ident("i".into())),
                rhs: Box::new(Expr::Int(10)),
            },
            body: vec![Stmt::Assign {
                target: Box::new(Expr::Ident("i".into())),
                value: Box::new(Expr::Binary {
                    op: BinOp::Add,
                    lhs: Box::new(Expr::Ident("i".into())),
                    rhs: Box::new(Expr::Int(1)),
                }),
            }],
        })
        .unwrap();
        assert_eq!(vm.eval_expr(&Expr::Ident("i".into())).unwrap(), Value::Int(10));
    }
}
