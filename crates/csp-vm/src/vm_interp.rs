//! VM интерпретатор: исполнение байткода (Ч7.4).
//!
//! Стек-машина поверх CompiledFunction: загружает инструкции, исполняет стек-операции.

use crate::bytecode::{CompiledFunction, Instruction, Op};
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
}

impl VMInterp {
    /// Создать новую VM для функции.
    pub fn new(func: CompiledFunction) -> Self {
        Self {
            stack: Vec::new(),
            current: func,
            ip: 0,
            globals: std::collections::HashMap::new(),
        }
    }

    /// Исполнить функцию до конца (или до Return).
    pub fn execute(&mut self) -> Result<Value, VMError> {
        while self.ip < self.current.code.len() {
            let instr = self.current.code[self.ip];
            self.ip += 1;

            match instr.op {
                Op::PushInt => {
                    // Decode immediate integer from operands
                    let value = instr.operand0 as i32;
                    self.stack.push(Value::Int(value));
                }
                Op::PushFloat => {
                    // Decode immediate float (simplified: treat operand0 as bits)
                    let bits = instr.operand0 as u32;
                    let value = f32::from_bits(bits);
                    self.stack.push(Value::Float(value));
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
                Op::StoreGlobal => {
                    let value = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                    let const_idx = instr.operand0 as usize;
                    if const_idx < self.current.constants.len() {
                        if let Value::Str(name) = &self.current.constants[const_idx] {
                            self.globals.insert(name.clone(), value);
                        }
                    }
                }
                Op::LoadGlobal => {
                    let const_idx = instr.operand0 as usize;
                    if const_idx < self.current.constants.len() {
                        if let Value::Str(name) = &self.current.constants[const_idx] {
                            if let Some(value) = self.globals.get(name) {
                                self.stack.push(value.clone());
                            } else {
                                self.stack.push(Value::Null);
                            }
                        }
                    }
                }
                Op::StoreLocal | Op::LoadLocal => {
                    // Simplified: treat locals same as globals
                    if instr.op == Op::StoreLocal {
                        let value = self.stack.pop().ok_or(VMError::StackUnderflow)?;
                        let const_idx = instr.operand0 as usize;
                        if const_idx < self.current.constants.len() {
                            if let Value::Str(name) = &self.current.constants[const_idx] {
                                self.globals.insert(name.clone(), value);
                            }
                        }
                    } else {
                        let const_idx = instr.operand0 as usize;
                        if const_idx < self.current.constants.len() {
                            if let Value::Str(name) = &self.current.constants[const_idx] {
                                if let Some(value) = self.globals.get(name) {
                                    self.stack.push(value.clone());
                                } else {
                                    self.stack.push(Value::Null);
                                }
                            }
                        }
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
                Op::Call => {
                    // Simplified: skip for now (functions not fully implemented)
                    return Err(VMError::UnsupportedOp(Op::Call));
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
        let result = match (op, &a, &b) {
            (Op::Add, Value::Int(x), Value::Int(y)) => Value::Int(x.wrapping_add(*y)),
            (Op::Sub, Value::Int(x), Value::Int(y)) => Value::Int(x.wrapping_sub(*y)),
            (Op::Mul, Value::Int(x), Value::Int(y)) => Value::Int(x.wrapping_mul(*y)),
            (Op::Div, Value::Int(x), Value::Int(y)) if *y != 0 => Value::Int(x / *y),
            (Op::Div, Value::Int(_), Value::Int(y)) if *y == 0 => {
                return Err(VMError::TypeMismatch {
                    op,
                    left: Box::new(a.clone()),
                    right: Box::new(b.clone()),
                })
            }
            (Op::Mod, Value::Int(x), Value::Int(y)) if *y != 0 => Value::Int(x % *y),
            (Op::Mod, Value::Int(_), Value::Int(y)) if *y == 0 => {
                return Err(VMError::TypeMismatch {
                    op,
                    left: Box::new(a.clone()),
                    right: Box::new(b.clone()),
                })
            }
            (Op::Pow, Value::Int(x), Value::Int(y)) => Value::Int(x.pow(*y as u32)),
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

/// Ошибки VM.
#[derive(Debug, Clone)]
pub enum VMError {
    StackUnderflow,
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
            VMError::InvalidConstantIndex(idx) => write!(f, "invalid constant index: {}", idx),
            VMError::TypeMismatch { op, left, right } => {
                write!(f, "type mismatch for {:?}: {:?} {:?}", op, left, right)
            }
            VMError::UnsupportedOp(op) => write!(f, "unsupported opcode: {:?}", op),
        }
    }
}

impl std::error::Error for VMError {}
