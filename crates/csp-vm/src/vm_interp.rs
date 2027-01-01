//! VM интерпретатор: исполнение байткода (Ч7.4).
//!
//! Стек-машина поверх CompiledFunction: загружает инструкции, исполняет стек-операции.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::bytecode::{CompiledFunction, Op};
use crate::vm::Value;

/// VM состояние для исполнения CompiledFunction.
pub struct VMInterp {
    /// Стек значений.
    stack: Vec<Value>,
    /// Текущая исполняемая функция.
    current: CompiledFunction,
    /// Instruction pointer.
    ip: usize,
    /// Глобальные переменные (имя → значение).
    globals: std::collections::HashMap<String, Value>,
    /// Локальные переменные текущего кадра (имя → значение).
    locals: HashMap<String, Value>,
    /// Зарегистрированные функции (имя → байткод).
    functions: HashMap<String, CompiledFunction>,
}

impl VMInterp {
    /// Создать новую VM для функции.
    pub fn new(func: CompiledFunction) -> Self {
        Self {
            stack: Vec::new(),
            current: func,
            ip: 0,
            globals: std::collections::HashMap::new(),
            locals: HashMap::new(),
            functions: HashMap::new(),
        }
    }

    /// Зарегистрировать функцию для вызовов по имени (Call).
    pub fn register_function(&mut self, func: CompiledFunction) {
        self.functions.insert(func.name.clone(), func);
    }

    /// Получить значение по имени: locals → globals → Null.
    fn lookup(&self, name: &str) -> Value {
        if let Some(v) = self.locals.get(name) {
            return v.clone();
        }
        self.globals.get(name).cloned().unwrap_or(Value::Null)
    }

    /// Записать по имени: если имя уже локально — в locals, иначе в globals.
    fn store(&mut self, name: &str, value: Value) {
        if self.locals.contains_key(name) {
            self.locals.insert(name.to_string(), value);
        } else {
            self.globals.insert(name.to_string(), value);
        }
    }

    /// Исполнить функцию до конца (или до Return).
    pub fn execute(&mut self) -> Result<Value, VMError> {
        let func = self.current.clone();
        self.run(&func, &[])
    }

    /// Исполнить функцию с аргументами. Сохраняет/восстанавливает кадр
    /// вызывающего (stack/ip/locals/current).
    fn run(&mut self, func: &CompiledFunction, args: &[Value]) -> Result<Value, VMError> {
        let saved_stack = std::mem::take(&mut self.stack);
        let saved_ip = self.ip;
        let saved_locals = std::mem::take(&mut self.locals);
        let saved_current = std::mem::replace(&mut self.current, func.clone());

        let mut locals = HashMap::new();
        for (name, arg) in func.params.iter().zip(args.iter()) {
            locals.insert(name.clone(), arg.clone());
        }
        self.locals = locals;
        self.ip = 0;

        let result = self.run_loop();

        self.stack = saved_stack;
        self.ip = saved_ip;
        self.locals = saved_locals;
        self.current = saved_current;
        result
    }

    fn run_loop(&mut self) -> Result<Value, VMError> {
        while self.ip < self.current.code.len() {
            let instr = self.current.code[self.ip];
            self.ip += 1;

            match instr.op {
                Op::PushInt | Op::PushFloat => {
                    // Устаревшие: числа теперь через PushConst (пул).
                    // operand0 трактуем как индекс константы, если валиден.
                    let idx = instr.operand0 as usize;
                    if idx < self.current.constants.len() {
                        self.stack.push(self.current.constants[idx].clone());
                    } else {
                        return Err(VMError::InvalidConstantIndex(idx));
                    }
                }
                Op::PushConst => {
                    let const_idx = instr.operand0 as usize;
                    if const_idx < self.current.constants.len() {
                        self.stack.push(self.current.constants[const_idx].clone());
                    } else {
                        return Err(VMError::InvalidConstantIndex(const_idx));
                    }
                }
                Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Mod | Op::Pow => {
                    let b = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let a = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let result = self.eval_binop(instr.op, a, b)?;
                    self.stack.push(result);
                }
                Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge => {
                    let b = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let a = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let result = self.eval_cmpop(instr.op, a, b)?;
                    self.stack.push(result);
                }
                Op::And | Op::Or => {
                    let b = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let a = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let result = self.eval_logicop(instr.op, a, b)?;
                    self.stack.push(result);
                }
                Op::BitAnd | Op::BitOr => {
                    let b = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let a = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let result = self.eval_bitop(instr.op, a, b)?;
                    self.stack.push(result);
                }
                Op::Not => {
                    let a = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let truthy = a.truthy();
                    self.stack.push(Value::Int(if truthy { 0 } else { 1 }));
                }
                Op::Neg => {
                    let a = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    match a {
                        Value::Int(n) => self.stack.push(Value::Int(-n)),
                        Value::Float(f) => self.stack.push(Value::Float(-f)),
                        _ => {
                            return Err(VMError::TypeMismatch {
                                op: Op::Neg,
                                left: Box::new(a),
                                right: Box::new(Value::Null),
                            })
                        }
                    }
                }
                Op::StoreGlobal | Op::StoreLocal => {
                    let value = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let const_idx = instr.operand0 as usize;
                    if let Some(Value::Str(name)) = self.current.constants.get(const_idx) {
                        let name = name.clone();
                        if instr.op == Op::StoreLocal && !self.locals.contains_key(&name) {
                            self.locals.insert(name, value);
                        } else {
                            self.store(&name, value);
                        }
                    }
                }
                Op::LoadGlobal | Op::LoadLocal => {
                    let const_idx = instr.operand0 as usize;
                    if let Some(Value::Str(name)) = self.current.constants.get(const_idx) {
                        self.stack.push(self.lookup(name));
                    }
                }
                Op::Jump => {
                    let target = instr.operand0 as usize;
                    self.ip = target;
                }
                Op::JumpIfFalse => {
                    let value = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    if !value.truthy() {
                        let target = instr.operand0 as usize;
                        self.ip = target;
                    }
                }
                Op::JumpIfTrue => {
                    let value = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    if value.truthy() {
                        let target = instr.operand0 as usize;
                        self.ip = target;
                    }
                }
                Op::Call => {
                    let const_idx = instr.operand0 as usize;
                    let argc = instr.operand1 as usize;
                    let name = match self.current.constants.get(const_idx) {
                        Some(Value::Str(n)) => n.clone(),
                        _ => return Err(VMError::InvalidConstantIndex(const_idx)),
                    };
                    if argc > self.stack.len() {
                        return Err(VMError::StackUnderflow);
                    }
                    let mut args = Vec::with_capacity(argc);
                    for _ in 0..argc {
                        args.push(self.stack.pop().ok_or(VMError::StackUnderflow)?);
                    }
                    args.reverse();
                    let func = match self.functions.get(&name).cloned() {
                        Some(f) => f,
                        None => return Err(VMError::UnsupportedOp(Op::Call)),
                    };
                    let result = self.run(&func, &args)?;
                    self.stack.push(result);
                }
                Op::DynCall => {
                    let argc = instr.operand1 as usize;
                    if argc > self.stack.len() {
                        return Err(VMError::StackUnderflow);
                    }
                    let mut args = Vec::with_capacity(argc);
                    for _ in 0..argc {
                        args.push(self.stack.pop().ok_or(VMError::StackUnderflow)?);
                    }
                    args.reverse();
                    // Key — имя функции (Str); base — контекст объекта,
                    // в Ч7 отбрасывается (привязка `this` — Ч8).
                    let key = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let _base = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let name = match key {
                        Value::Str(n) => n,
                        other => {
                            return Err(VMError::TypeMismatch {
                                op: Op::DynCall,
                                left: Box::new(other),
                                right: Box::new(Value::Null),
                            })
                        }
                    };
                    let func = match self.functions.get(&name).cloned() {
                        Some(f) => f,
                        None => return Err(VMError::UnsupportedOp(Op::DynCall)),
                    };
                    let result = self.run(&func, &args)?;
                    self.stack.push(result);
                }
                Op::Pop => {
                    self.stack.pop().ok_or(VMError::StackUnderflow)?;
                }
                Op::BuildArray => {
                    let count = instr.operand0 as usize;
                    if count > self.stack.len() {
                        return Err(VMError::StackUnderflow);
                    }
                    let mut items = Vec::with_capacity(count);
                    for _ in 0..count {
                        items.push(self.stack.pop().ok_or(VMError::StackUnderflow)?);
                    }
                    items.reverse();
                    self.stack.push(Value::Array(Rc::new(RefCell::new(items))));
                }
                Op::LoadIndex => {
                    let index = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let base = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    self.stack.push(load_index(base, index)?);
                }
                Op::StoreIndex => {
                    let value = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let index = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let base = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    store_index(base, index, value)?;
                }
                Op::LoadMember => {
                    let const_idx = instr.operand0 as usize;
                    let key = match self.current.constants.get(const_idx) {
                        Some(Value::Str(k)) => k.clone(),
                        _ => return Err(VMError::InvalidConstantIndex(const_idx)),
                    };
                    let base = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    self.stack.push(load_member(base, &key)?);
                }
                Op::StoreMember => {
                    let const_idx = instr.operand0 as usize;
                    let key = match self.current.constants.get(const_idx) {
                        Some(Value::Str(k)) => k.clone(),
                        _ => return Err(VMError::InvalidConstantIndex(const_idx)),
                    };
                    let value = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let base = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    store_member(base, &key, value)?;
                }
                Op::LoadMemberDyn => {
                    let key = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let base = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    self.stack.push(load_member_dyn(base, key)?);
                }
                Op::StoreMemberDyn => {
                    let value = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let key = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let base = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    store_member_dyn(base, key, value)?;
                }
                Op::Return => {
                    // Return top of stack
                    if let Some(value) = self.stack.pop() {
                        return Ok(value);
                    }
                    return Ok(Value::Null);
                }
                Op::Halt => {
                    return Ok(self.stack.pop().unwrap_or(Value::Null));
                }
                _ => {
                    return Err(VMError::UnsupportedOp(instr.op));
                }
            }
        }

        // Вернуть последнее значение со стека (или Null если пусто)
        Ok(self.stack.pop().unwrap_or(Value::Null))
    }

    fn eval_binop(&self, op: Op, a: Value, b: Value) -> Result<Value, VMError> {
        // Float promotion: mixed int/float → float (движок data.cpp).
        if matches!((&a, &b), (Value::Int(_), Value::Float(_)) | (Value::Float(_), Value::Int(_)))
        {
            let fa = as_f64(&a);
            let fb = as_f64(&b);
            return Ok(match op {
                Op::Add => Value::Float((fa + fb) as f32),
                Op::Sub => Value::Float((fa - fb) as f32),
                Op::Mul => Value::Float((fa * fb) as f32),
                Op::Div => {
                    if fb == 0.0 {
                        return Err(VMError::DivideByZero);
                    }
                    Value::Float((fa / fb) as f32)
                }
                Op::Mod => {
                    if fb == 0.0 {
                        return Err(VMError::DivideByZero);
                    }
                    Value::Float((fa % fb) as f32)
                }
                Op::Pow => Value::Float((fa.powf(fb)) as f32),
                _ => {
                    return Err(VMError::TypeMismatch {
                        op,
                        left: Box::new(a),
                        right: Box::new(b),
                    })
                }
            });
        }
        // String concatenation: Str + Str (и Str + int → строковое представление).
        if matches!(op, Op::Add) && matches!(&a, Value::Str(_)) && matches!(&b, Value::Str(_)) {
            let Value::Str(x) = a else { unreachable!() };
            let Value::Str(y) = b else { unreachable!() };
            return Ok(Value::Str(format!("{}{}", x, y)));
        }
        if matches!(op, Op::Add)
            && (matches!(&a, Value::Str(_)) || matches!(&b, Value::Str(_)))
            && (matches!(&a, Value::Int(_) | Value::Float(_))
                || matches!(&b, Value::Int(_) | Value::Float(_)))
        {
            return Ok(Value::Str(format!("{}{}", display(&a), display(&b))));
        }
        let result = match (op, &a, &b) {
            (Op::Add, Value::Int(x), Value::Int(y)) => Value::Int(x.wrapping_add(*y)),
            (Op::Sub, Value::Int(x), Value::Int(y)) => Value::Int(x.wrapping_sub(*y)),
            (Op::Mul, Value::Int(x), Value::Int(y)) => Value::Int(x.wrapping_mul(*y)),
            (Op::Div, Value::Int(x), Value::Int(y)) if *y != 0 => Value::Int(x / *y),
            (Op::Div, Value::Int(_), Value::Int(y)) if *y == 0 => {
                return Err(VMError::DivideByZero)
            }
            (Op::Mod, Value::Int(x), Value::Int(y)) if *y != 0 => Value::Int(x % *y),
            (Op::Mod, Value::Int(_), Value::Int(y)) if *y == 0 => {
                return Err(VMError::DivideByZero)
            }
            (Op::Pow, Value::Int(x), Value::Int(y)) if *y >= 0 => Value::Int(x.pow(*y as u32)),
            (Op::Pow, Value::Int(x), Value::Int(y)) => {
                // int ^ отрицательный: движок даёт дробное (квилт Ч6).
                Value::Float(((*x as f64).powf(*y as f64)) as f32)
            }
            _ => {
                return Err(VMError::TypeMismatch {
                    op,
                    left: Box::new(a.clone()),
                    right: Box::new(b.clone()),
                })
            }
        };
        Ok(result)
    }

    fn eval_cmpop(&self, op: Op, a: Value, b: Value) -> Result<Value, VMError> {
        let result = match (op, &a, &b) {
            (Op::Eq, Value::Int(x), Value::Int(y)) => Value::Int(if x == y { 1 } else { 0 }),
            (Op::Ne, Value::Int(x), Value::Int(y)) => Value::Int(if x != y { 1 } else { 0 }),
            (Op::Lt, Value::Int(x), Value::Int(y)) => Value::Int(if x < y { 1 } else { 0 }),
            (Op::Le, Value::Int(x), Value::Int(y)) => Value::Int(if x <= y { 1 } else { 0 }),
            (Op::Gt, Value::Int(x), Value::Int(y)) => Value::Int(if x > y { 1 } else { 0 }),
            (Op::Ge, Value::Int(x), Value::Int(y)) => Value::Int(if x >= y { 1 } else { 0 }),
            (Op::Eq, Value::Float(x), Value::Float(y)) => Value::Int(if x == y { 1 } else { 0 }),
            (Op::Ne, Value::Float(x), Value::Float(y)) => Value::Int(if x != y { 1 } else { 0 }),
            (Op::Lt, Value::Float(x), Value::Float(y)) => Value::Int(if x < y { 1 } else { 0 }),
            (Op::Le, Value::Float(x), Value::Float(y)) => Value::Int(if x <= y { 1 } else { 0 }),
            (Op::Gt, Value::Float(x), Value::Float(y)) => Value::Int(if x > y { 1 } else { 0 }),
            (Op::Ge, Value::Float(x), Value::Float(y)) => Value::Int(if x >= y { 1 } else { 0 }),
            (Op::Eq, Value::Str(x), Value::Str(y)) => Value::Int(if x == y { 1 } else { 0 }),
            (Op::Ne, Value::Str(x), Value::Str(y)) => Value::Int(if x != y { 1 } else { 0 }),
            (Op::Lt, Value::Str(x), Value::Str(y)) => Value::Int(if x < y { 1 } else { 0 }),
            (Op::Le, Value::Str(x), Value::Str(y)) => Value::Int(if x <= y { 1 } else { 0 }),
            (Op::Gt, Value::Str(x), Value::Str(y)) => Value::Int(if x > y { 1 } else { 0 }),
            (Op::Ge, Value::Str(x), Value::Str(y)) => Value::Int(if x >= y { 1 } else { 0 }),
            _ => {
                return Err(VMError::TypeMismatch {
                    op,
                    left: Box::new(a.clone()),
                    right: Box::new(b.clone()),
                })
            }
        };
        Ok(result)
    }

    fn eval_logicop(&self, op: Op, a: Value, b: Value) -> Result<Value, VMError> {
        let a_truthy = a.truthy();
        let b_truthy = b.truthy();
        let result = match op {
            Op::And => {
                if a_truthy && b_truthy {
                    Value::Int(1)
                } else {
                    Value::Int(0)
                }
            }
            Op::Or => {
                if a_truthy || b_truthy {
                    Value::Int(1)
                } else {
                    Value::Int(0)
                }
            }
            _ => return Err(VMError::UnsupportedOp(op)),
        };
        Ok(result)
    }

    fn eval_bitop(&self, op: Op, a: Value, b: Value) -> Result<Value, VMError> {
        let a_val = crate::vm::as_i64(&a);
        let b_val = crate::vm::as_i64(&b);
        let result = match op {
            Op::BitAnd => Value::Int((a_val & b_val) as i32),
            Op::BitOr => Value::Int((a_val | b_val) as i32),
            _ => return Err(VMError::UnsupportedOp(op)),
        };
        Ok(result)
    }
}

/// Число → f64 (для float promotion).
fn as_f64(v: &Value) -> f64 {
    match v {
        Value::Int(n) => *n as f64,
        Value::Float(f) => *f as f64,
        _ => 0.0,
    }
}

/// Человекочитаемое представление для конкатенации строк.
fn display(v: &Value) -> String {
    match v {
        Value::Int(n) => n.to_string(),
        Value::Float(f) => f.to_string(),
        Value::Str(s) => s.clone(),
        Value::Null => String::new(),
        other => format!("{:?}", other),
    }
}

fn load_index(base: Value, index: Value) -> Result<Value, VMError> {
    match (base.clone(), index.clone()) {
        (Value::Array(arr), Value::Int(i)) => {
            if i < 0 {
                return Err(VMError::IndexOutOfBounds(i));
            }
            arr.borrow()
                .get(i as usize)
                .cloned()
                .ok_or(VMError::IndexOutOfBounds(i))
        }
        (Value::Array(_), _) => Err(VMError::TypeMismatch {
            op: Op::LoadIndex,
            left: Box::new(Value::Array(Rc::new(RefCell::new(Vec::new())))),
            right: Box::new(index),
        }),
        _ => Err(VMError::TypeMismatch {
            op: Op::LoadIndex,
            left: Box::new(Value::Null),
            right: Box::new(index),
        }),
    }
}

fn store_index(base: Value, index: Value, value: Value) -> Result<(), VMError> {
    match (base.clone(), index.clone()) {
        (Value::Array(arr), Value::Int(i)) => {
            if i < 0 {
                return Err(VMError::IndexOutOfBounds(i));
            }
            let mut guard = arr.borrow_mut();
            if (i as usize) < guard.len() {
                guard[i as usize] = value;
            } else {
                guard.resize_with(i as usize + 1, || Value::Null);
                guard[i as usize] = value;
            }
            Ok(())
        }
        _ => Err(VMError::TypeMismatch {
            op: Op::StoreIndex,
            left: Box::new(Value::Null),
            right: Box::new(index),
        }),
    }
}

fn load_member(base: Value, key: &str) -> Result<Value, VMError> {
    match base {
        Value::Object(d) => Ok(d.borrow().get(key).cloned().unwrap_or(Value::Null)),
        _ => Err(VMError::TypeMismatch {
            op: Op::LoadMember,
            left: Box::new(Value::Null),
            right: Box::new(Value::Str(key.to_string())),
        }),
    }
}

fn store_member(base: Value, key: &str, value: Value) -> Result<(), VMError> {
    match base {
        Value::Object(d) => {
            d.borrow_mut().insert(key.to_string(), value);
            Ok(())
        }
        _ => Err(VMError::TypeMismatch {
            op: Op::StoreMember,
            left: Box::new(Value::Null),
            right: Box::new(Value::Str(key.to_string())),
        }),
    }
}

fn load_member_dyn(base: Value, key: Value) -> Result<Value, VMError> {
    match key {
        Value::Str(k) => load_member(base, &k),
        other => Err(VMError::TypeMismatch {
            op: Op::LoadMemberDyn,
            left: Box::new(Value::Null),
            right: Box::new(other),
        }),
    }
}

fn store_member_dyn(base: Value, key: Value, value: Value) -> Result<(), VMError> {
    match key {
        Value::Str(k) => store_member(base, &k, value),
        other => Err(VMError::TypeMismatch {
            op: Op::StoreMemberDyn,
            left: Box::new(Value::Null),
            right: Box::new(other),
        }),
    }
}

/// Ошибки VM.
#[derive(Debug, Clone)]
pub enum VMError {
    StackUnderflow,
    DivideByZero,
    IndexOutOfBounds(i32),
    InvalidConstantIndex(usize),
    TypeMismatch {
        op: Op,
        left: Box<Value>,
        right: Box<Value>,
    },
    UnsupportedOp(Op),
}

impl std::fmt::Display for VMError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VMError::StackUnderflow => write!(f, "stack underflow"),
            VMError::DivideByZero => write!(f, "division by zero"),
            VMError::IndexOutOfBounds(i) => write!(f, "index out of bounds: {}", i),
            VMError::InvalidConstantIndex(idx) => write!(f, "invalid constant index: {}", idx),
            VMError::TypeMismatch { op, left, right } => {
                write!(f, "type mismatch for {:?}: {:?} {:?}", op, left, right)
            }
            VMError::UnsupportedOp(op) => write!(f, "unsupported opcode: {:?}", op),
        }
    }
}

impl std::error::Error for VMError {}
