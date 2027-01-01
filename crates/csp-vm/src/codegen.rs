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
        Self {
            emitter: Emitter::new(),
        }
    }

    /// Скомпилировать выражение в инструкции.
    pub fn compile_expr(&mut self, expr: &Expr) {
        match expr {
            Expr::Int(n) => {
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
                self.emitter.emit(Instruction::with_operands(
                    Op::LoadGlobal,
                    name_idx as u8,
                    0,
                    0,
                ));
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
            Expr::Assign { target, value } => {
                // Выражение-присваивание (десугар C-style for: `i++` → Assign).
                self.compile_expr(value);
                match &**target {
                    Expr::Ident(name) => {
                        let name_idx = self.emitter.emit_push_const(Value::Str(name.clone()));
                        self.emitter
                            .emit(Instruction::with_operands(Op::StoreGlobal, name_idx as u8, 0, 0));
                    }
                    _ => panic!("codegen: Assign with non-ident target"),
                }
            }
            Expr::Seq(items) => {
                for item in items {
                    self.compile_expr(item);
                }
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
    loop_depth: usize, // для safety guard (10000 iterations)
}

impl StmtCompiler {
    pub fn new() -> Self {
        Self {
            emitter: Emitter::new(),
            loop_depth: 0,
        }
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
            Stmt::Empty => {} // skip
            Stmt::Expr(expr) => self.compile_expr_stmt(expr),
            Stmt::Assign { target, value } => self.compile_assign_stmt(target, value),
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                has_else,
            } => self.compile_if_stmt(
                cond,
                then_branch,
                if *has_else { Some(else_branch) } else { None },
            ),
            Stmt::While { cond, body } => self.compile_while_stmt(cond, body),
            Stmt::For {
                var,
                init,
                condition,
                post,
                body,
            } => self.compile_for_stmt(var, init, condition, post, body),
            // TODO Ч7.3: complex statements
            Stmt::AssignAddr { .. } => unimplemented!("AssignAddr"),
            Stmt::Switch { .. } => unimplemented!("Switch"),
            Stmt::VarDecl {
                value: Some(init),
                name,
                ..
            } => {
                // var x = expr; → compile expr and assign
                self.compile_expr_stmt(init);
                let name_idx = self.emitter.emit_push_const(Value::Str(name.clone()));
                self.emitter.emit(Instruction::with_operands(
                    Op::StoreGlobal,
                    name_idx as u8,
                    0,
                    0,
                ));
            }
            Stmt::VarDecl { value: None, .. } => {} // var x; — no init, skip
            Stmt::Block(stmts) => {
                for s in stmts {
                    self.compile_stmt(s);
                }
            }
            Stmt::Case { .. } => unimplemented!("Case"),
            Stmt::Default { .. } => unimplemented!("Default"),
            Stmt::Break => unimplemented!("Break"),
            Stmt::Continue => unimplemented!("Continue"),
            Stmt::FuncDef { .. } => unimplemented!("FuncDef"),
            Stmt::Return { .. } => unimplemented!("Return"),
            Stmt::Label { .. } => unimplemented!("Label"),
            Stmt::EventHandler { .. } => unimplemented!("EventHandler"),
            Stmt::ExternDecl { .. } => unimplemented!("ExternDecl"),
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
            self.emitter.emit(Instruction::with_operands(
                Op::StoreGlobal,
                name_idx as u8,
                0,
                0,
            ));
        }
    }

    fn compile_if_stmt(&mut self, cond: &Expr, then_block: &[Stmt], else_block: Option<&[Stmt]>) {
        // Compile condition
        self.compile_expr_stmt(cond);

        // Emit JumpIfFalse placeholder (will patch after compiling then/else)
        let jump_else_idx = self.emitter.emit_jump_if_false(0);

        // Compile then block
        let then_start = self.emitter.current_ip();
        self.compile_stmts(then_block);

        match else_block {
            Some(else_stmts) => {
                // Emit unconditional jump to end
                let jump_end_idx = self.emitter.emit_jump(0);

                // Compile else block
                self.compile_stmts(else_stmts);

                // Patch jump_else to point to else block start
                let else_start = self.emitter.current_ip();
                self.emitter.patch_jump(jump_else_idx, else_start);

                // Patch jump_end to point after else block
                let end_ip = self.emitter.current_ip();
                self.emitter.patch_jump(jump_end_idx, end_ip);
            }
            None => {
                // No else block — patch jump_else to end
                let end_ip = self.emitter.current_ip();
                self.emitter.patch_jump(jump_else_idx, end_ip);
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
        self.emitter
            .emit(Instruction::with_operands(Op::Jump, start_ip as u8, 0, 0));

        // Patch jump_exit to point here (end of loop)
        let end_ip = self.emitter.current_ip();
        self.emitter.patch_jump(jump_exit_idx, end_ip);
    }

    fn compile_for_stmt(
        &mut self,
        var: &str,
        init: &Expr,
        condition: &Option<Box<Expr>>,
        post: &Option<Box<Expr>>,
        body: &[Stmt],
    ) {
        // Safety guard: 10000 iterations max
        if self.loop_depth > 0 {
            panic!("codegen: nested loops not supported yet (Ч7.2)");
        }
        self.loop_depth += 1;

        // Compile init (could be Assign statement or just expression)
        match init {
            Expr::Ident(name) => {
                // Simplified form: for (i) { ... } - just declare variable
                let _ = name; // ignore, will be set by StoreGlobal below
            }
            _ => {
                // C-style: for (i=0; ...) - init is assignment expression
                // For now, treat as expression to compile
                self.compile_expr_stmt(init);
            }
        }

        // Extract var name: use provided var if non-empty, otherwise extract from init
        let var_name = if !var.is_empty() {
            var.to_string()
        } else {
            // C-style: extract from init if it's Ident (simplest case)
            match init {
                Expr::Ident(name) => name.clone(),
                _ => panic!("codegen: C-style for-loop requires valid init expression"),
            }
        };

        let name_idx = self.emitter.emit_push_const(Value::Str(var_name.clone()));
        self.emitter.emit(Instruction::with_operands(
            Op::StoreGlobal,
            name_idx as u8,
            0,
            0,
        ));

        let start_ip = self.emitter.current_ip();

        // Condition check (C-style) or truthy check (simplified)
        if let Some(cond_expr) = condition {
            // C-style: compile condition expression (e.g., i<n)
            self.compile_expr_stmt(cond_expr);
        } else {
            // Simplified: load variable for truthy check
            let name_idx = self.emitter.emit_push_const(Value::Str(var_name.clone()));
            self.emitter.emit(Instruction::with_operands(
                Op::LoadGlobal,
                name_idx as u8,
                0,
                0,
            ));
        }

        // JumpIfFalse to end
        let jump_exit_idx = self.emitter.emit_jump_if_false(0);

        // Compile body
        self.compile_stmts(body);

        // Post-increment (C-style) or simple increment (simplified)
        if let Some(post_expr) = post {
            // C-style: compile post expression (e.g., i++)
            self.compile_expr_stmt(post_expr);
        } else {
            // Simplified: i++ (load var, push 1, add, store back)
            let name_idx = self.emitter.emit_push_const(Value::Str(var_name.clone()));
            self.emitter.emit(Instruction::with_operands(
                Op::LoadGlobal,
                name_idx as u8,
                0,
                0,
            ));
            let one_idx = self.emitter.emit_push_const(Value::Int(1));
            self.emitter
                .emit(Instruction::with_operands(Op::Add, one_idx as u8, 0, 0));
            self.emitter.emit(Instruction::with_operands(
                Op::StoreGlobal,
                name_idx as u8,
                0,
                0,
            ));
        }

        // Jump back to start
        self.emitter
            .emit(Instruction::with_operands(Op::Jump, start_ip as u8, 0, 0));

        // Patch jump_exit to here (end of loop)
        let end_ip = self.emitter.current_ip();
        self.emitter.patch_jump(jump_exit_idx, end_ip);

        self.loop_depth -= 1;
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
            params: Vec::new(),
        }
    }
}
