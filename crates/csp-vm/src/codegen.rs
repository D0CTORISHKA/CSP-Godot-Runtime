//! Codegen: AST → bytecode (Ч7.3).
//!
//! Компилирует выражения и инструкции в стек-машинные последовательности.

use crate::ast::{BinOp, Expr, Stmt, UnOp};
use crate::bytecode::{CompiledFunction, Emitter, Instruction, Op};
use crate::vm::Value;

/// Компилятор выражений.
pub struct ExprCompiler {
    emitter: Emitter,
}

impl ExprCompiler {
    pub fn new() -> Self {
        Self { emitter: Emitter::new() }
    }

    /// Скомпилировать выражение в инструкции.
    pub fn compile_expr(&mut self, expr: &Expr) {
        match expr {
            Expr::Int(n) => {
                // TODO: emit PushInt with proper encoding (Ч7.2)
                self.emitter.emit_push_const(Value::Int(*n));
            }
            Expr::Float(f) => {
                self.emitter.emit_push_const(Value::Float(*f));
            }
            Expr::Str(s) => {
                self.emitter.emit_push_const(Value::Str(s.clone()));
            }
            Expr::Ident(name) => {
                // LoadGlobal (упрощённо; Ч7.3 full: resolve local vs global)
                let name_idx = self.emitter.emit_push_const(Value::Str(name.clone()));
                self.emitter.emit(Instruction::with_operands(Op::LoadGlobal, name_idx as u8, 0, 0));
            }
            Expr::Binary { op, lhs, rhs } => {
                self.compile_expr(lhs);
                self.compile_expr(rhs);
                self.emit_binop(*op);
            }
            Expr::Unary { op, operand } => {
                self.compile_expr(operand);
                self.emit_unop(*op);
            }
            _ => {
                // NotImplemented: Addr, Index, Member, Call
                panic!("codegen: expr not implemented");
            }
        }
    }

    fn emit_binop(&mut self, op: BinOp) {
        let opcode = match op {
            BinOp::Add => Op::Add,
            BinOp::Sub => Op::Sub,
            BinOp::Mul => Op::Mul,
            BinOp::Div => Op::Div,
            BinOp::BitAnd => Op::BitAnd,
            BinOp::BitAnd => Op::BitAnd,
            BinOp::BitOr => Op::BitOr,
            BinOp::BitOr => Op::BitOr,
            BinOp::Mod => Op::Mod,
            BinOp::Pow => Op::Pow,
            BinOp::Eq => Op::Eq,
            BinOp::Ne => Op::Ne,
            BinOp::Gt => Op::Gt,
            BinOp::Ge => Op::Ge,
            BinOp::Lt => Op::Lt,
            BinOp::Le => Op::Le,
            BinOp::And => Op::And,
            BinOp::Or => Op::Or,
        };
        self.emitter.emit(Instruction::new(opcode));
    }

    fn emit_unop(&mut self, op: UnOp) {
        let opcode = match op {
            UnOp::Not => Op::Not,
            UnOp::Minus => Op::Neg,
            UnOp::Plus => {
                // NO-OP in engine (L5 doesn't emit token)
                return;
            }
        };
        self.emitter.emit(Instruction::new(opcode));
    }

    /// Завершить и вернуть эмиттер.
    pub fn emitter(self) -> Emitter {
        self.emitter
    }
}

/// Компилятор statements (полная функция или блок).
pub struct StmtCompiler {
    emitter: Emitter,
}

impl StmtCompiler {
    pub fn new() -> Self {
        Self { emitter: Emitter::new() }
    }

    /// Скомпилировать список инструкций.
    pub fn compile_stmts(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            self.compile_stmt(stmt);
        }
        self.emitter.emit(Instruction::new(Op::Halt));
    }

    fn compile_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Expr(expr) => {
                self.compile_expr_stmt(expr);
            }
            Stmt::Assign { target, value } => {
                self.compile_assign_stmt(target, value);
            }
            Stmt::If { cond, then_branch, else_branch, has_else } => {
                self.compile_if_stmt(cond, then_branch, if *has_else { Some(else_branch) } else { None });
            }
            Stmt::While { cond, body } => {
                self.compile_while_stmt(cond, body);
            }
            Stmt::For { var, init, body } => {
                self.compile_for_stmt(var, init, body);
            }
            _ => {
                // TODO: Return, Switch, etc.
            }
        }
    }

    fn compile_expr_stmt(&mut self, expr: &Expr) {
        let mut expr_comp = ExprCompiler::new();
        expr_comp.compile_expr(expr);
        let emitter = expr_comp.emitter();
        for instr in emitter.finish_code() {
            self.emitter.emit(instr);
        }
    }

    fn compile_assign_stmt(&mut self, target: &Box<Expr>, value: &Expr) {
        self.compile_expr_stmt(value);
        if let Expr::Ident(name) = &**target {
            let name_idx = self.emitter.emit_push_const(Value::Str(name.clone()));
            self.emitter.emit(Instruction::with_operands(Op::StoreGlobal, name_idx as u8, 0, 0));
        }
    }

    fn compile_if_stmt(&mut self, cond: &Expr, then_block: &[Stmt], else_block: Option<&[Stmt]>) {
        // Compile condition
        self.compile_expr_stmt(cond);

        // Emit JumpIfFalse placeholder (will patch after compiling else/then)
        let jump_else_idx = self.emitter.emit_jump_if_false(0);

        // Compile then block
        self.compile_stmts(then_block);

        match else_block {
            Some(else_stmts) => {
                // Emit unconditional jump to end
                let jump_end_idx = self.emitter.emit_jump(0);

                // Compile else block
                self.compile_stmts(else_stmts);

                // Patch jump_else to point here
                // TODO: patch instruction at jump_else_idx
                let _ = jump_end_idx; // placeholder
            }
            None => {
                // No else block — just patch jump_else to end
                let _ = jump_else_idx;
            }
        }
    }

    fn compile_while_stmt(&mut self, cond: &Expr, body: &[Stmt]) {
        let start_ip = self.emitter.current_ip();

        // Compile condition
        self.compile_expr_stmt(cond);

        // Emit JumpIfFalse to end
        let jump_exit_idx = self.emitter.emit_jump_if_false(0);

        // Compile body
        self.compile_stmts(body);

        // Emit unconditional jump back to start
        self.emitter.emit(Instruction::with_operands(Op::Jump, start_ip as u8, 0, 0));

        // Patch jump_exit to point here (end of loop)
        // TODO: patch jump_exit_idx
        let _ = jump_exit_idx;
    }

    fn compile_for_stmt(&mut self, _var: &str, init: &Expr, body: &[Stmt]) {
        // TODO: For loop codegen (similar to While with counter)
        self.compile_expr_stmt(init);
        self.compile_stmts(body);
    }

    /// Компилировать функцию целиком.
    pub fn compile_function(&mut self, name: &str, body: &[Stmt]) -> CompiledFunction {
        self.compile_stmts(body);
        let code = self.emitter.instructions();
        let constants = self.emitter.constants();
        CompiledFunction {
            name: name.to_string(),
            code,
            constants,
            num_locals: 0,
        }
    }
}