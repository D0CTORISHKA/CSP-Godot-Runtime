//! Байткод: формат инструкций и константный пул (Ч7).
//!
//! Формат инструкции: 4 байта
//!   [opcode: u8][operand0: u8][operand1: u8][operand2: u8]
//!
//! Константный пул: Vec<Value> для строковых и числовых литералов.

use crate::vm::Value;

/// Опкод VM.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Op {
    /// Push constant from constant pool.
    PushConst = 0x01,
    /// Push immediate integer value.
    PushInt = 0x02,
    /// Push immediate float value.
    PushFloat = 0x03,
    /// Add (top two values).
    Add = 0x10,
    /// Subtract.
    Sub = 0x11,
    /// Multiply.
    Mul = 0x12,
    /// Divide.
    Div = 0x13,
    /// Modulo.
    Mod = 0x14,
    Pow = 0x15,
    /// Equal.
    Eq = 0x20,
    /// Not equal.
    Ne = 0x21,
    /// Less than.
    Lt = 0x22,
    /// Less or equal.
    Le = 0x23,
    /// Greater than.
    Gt = 0x24,
    /// Greater or equal.
    Ge = 0x25,
    And = 0x30,
    /// Logical or.
    Or = 0x31,
    BitAnd = 0x16,
    BitOr = 0x17,
    /// Logical not.
    Not = 0x32,
    /// Unary minus.
    Neg = 0x33,
    /// Discard top of stack (expression statement result).
    Pop = 0x34,
    /// Build array from top N values (operand0 = count), leaves array on stack.
    BuildArray = 0x35,
    /// Load element: [..., base, index] -> [..., base[index]].
    LoadIndex = 0x36,
    /// Store element: [..., base, index, value] -> base[index] = value (stack emptied).
    StoreIndex = 0x37,
    /// Load member by constant name: [..., base] -> [..., base[name]] (operand0 = const idx).
    LoadMember = 0x38,
    /// Store member by constant name: [..., base, value] -> base[name] = value.
    StoreMember = 0x39,
    /// Load member by dynamic key: [..., base, key] -> [..., base[key]].
    LoadMemberDyn = 0x3A,
    /// Store member by dynamic key: [..., base, key, value] -> base[key] = value.
    StoreMemberDyn = 0x3B,
    /// Store variable (global).
    StoreGlobal = 0x40,
    /// Load variable (global).
    LoadGlobal = 0x41,
    /// Store local variable.
    StoreLocal = 0x42,
    /// Load local variable.
    LoadLocal = 0x43,
    /// Jump if false (pop value, jump if false).
    JumpIfFalse = 0x50,
    /// Jump if true (pop value, jump if truthy).
    JumpIfTrue = 0x52,
    /// Jump unconditionally.
    Jump = 0x51,
    /// Call function (name in operand, arg count in operand).
    Call = 0x60,
    /// Return value.
    Return = 0x61,
    /// DynCall (operand1 = argc): стек [..., base, key, args...] — base
    /// отбрасывается (контекст `this` — TODO Ч8), key (Str) — имя функции,
    /// результат кладётся на стек. Вызов `base[key](args...)`.
    DynCall = 0x62,
    /// Halt (end program).
    Halt = 0xFF,
}

/// Скомпилированная функция.
#[derive(Debug, Clone)]
pub struct CompiledFunction {
    /// Имя функции.
    pub name: String,
    /// Инструкции.
    pub code: Vec<Instruction>,
    /// Константный пул.
    pub constants: Vec<Value>,
    /// Количество локальных переменных.
    pub num_locals: u8,
    /// Имена параметров (порядок = порядок аргументов при вызове).
    pub params: Vec<String>,
}

/// Одна инструкция: opcode + 3 операнда.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instruction {
    pub op: Op,
    pub operand0: u8,
    pub operand1: u8,
    pub operand2: u8,
}

impl Instruction {
    pub fn new(op: Op) -> Self {
        Self {
            op,
            operand0: 0,
            operand1: 0,
            operand2: 0,
        }
    }

    pub fn with_operands(op: Op, o0: u8, o1: u8, o2: u8) -> Self {
        Self {
            op,
            operand0: o0,
            operand1: o1,
            operand2: o2,
        }
    }
}

/// Эмitter байткода.
#[derive(Debug, Default)]
pub struct Emitter {
    /// Инструкции.
    instructions: Vec<Instruction>,
    /// Константный пул.
    constants: Vec<Value>,
}

impl Emitter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Добавить инструкцию.
    pub fn emit(&mut self, instr: Instruction) -> usize {
        self.instructions.push(instr);
        self.instructions.len() - 1
    }

    /// Emit PushConst с добавлением константы в пул.
    pub fn emit_push_const(&mut self, value: Value) -> usize {
        self.constants.push(value);
        let idx = (self.constants.len() - 1) as u8;
        self.emit(Instruction::with_operands(Op::PushConst, idx, 0, 0))
    }

    /// Emit PushInt: int идёт в константный пул (операнды — только u8,
    /// i32 в них не помещается; ранее значение просто терялось).
    pub fn emit_push_int(&mut self, n: i32) -> usize {
        self.emit_push_const(Value::Int(n))
    }

    /// Emit PushFloat (аналогично: через пул).
    pub fn emit_push_float(&mut self, f: f32) -> usize {
        self.emit_push_const(Value::Float(f))
    }

    /// Emit PushStr через константный пул.
    pub fn emit_push_str(&mut self, s: &str) -> usize {
        self.emit_push_const(Value::Str(s.to_string()))
    }

    /// Добавить константу в пул БЕЗ эмиссии PushConst (для операндов:
    /// имена функций/полей в Call/LoadMember и т.п.). Возвращает индекс.
    pub fn push_constant(&mut self, value: Value) -> u8 {
        self.constants.push(value);
        (self.constants.len() - 1) as u8
    }

    /// Получить инструкции.
    pub fn instructions(&self) -> Vec<Instruction> {
        self.instructions.clone()
    }

    /// Получить константы.
    pub fn constants(&self) -> Vec<Value> {
        self.constants.clone()
    }

    /// Получить текущий IP (для backward jumps).
    pub fn current_ip(&self) -> usize {
        self.instructions.len()
    }

    /// Emit JumpIfFalse.
    pub fn emit_jump_if_false(&mut self, target: usize) -> usize {
        self.emit(Instruction::with_operands(
            Op::JumpIfFalse,
            target as u8,
            0,
            0,
        ))
    }

    /// Emit Jump.
    pub fn emit_jump(&mut self, target: usize) -> usize {
        self.emit(Instruction::with_operands(Op::Jump, target as u8, 0, 0))
    }

    /// Patch jump instruction at index to point to new target.
    pub fn patch_jump(&mut self, idx: usize, target: usize) {
        self.instructions[idx].operand0 = target as u8;
    }

    /// Завершить эмит и вернуть инструкции + константы.
    pub fn finish(self) -> (Vec<Instruction>, Vec<Value>) {
        (self.instructions, self.constants)
    }

    /// Завершить эмит и вернуть только инструкции.
    pub fn finish_code(self) -> Vec<Instruction> {
        self.instructions
    }
}
