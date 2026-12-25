//! `csp-vm` — Storm Engine script VM: executes the 1389 `.c` game scripts
//! (C-like language) inside the CSP-Godot-Runtime.
//!
//! This crate is structurally separated from `csp-formats` (asset readers):
//! formats = data, VM = behaviour. Ground truth sources, in order of authority:
//!   1. The actual game scripts in `E:\Games\Corsairs Ship Pack\Program\`
//!      (1389 `.c` files; main = `seadogs.c`) — validated by tests
//!   2. Engine source: `refs/storm-engine/src/libs/core/**` (~31k lines):
//!      compiler.cpp (8024) — bytecode compiler; token.cpp (1293) — lexer;
//!      expression.cpp (1645); data.cpp (2859) — value model;
//!      internal_functions.cpp (2723) — builtins; s_functab/s_vartab/
//!      s_deftab/s_eventtab — script tables; plf_stack.h (1514) is a
//!      THIRD-PARTY zlib stack container (plflib), NOT the VM itself.
//!   3. Save format: `save_load.h` (state serialization).
//!
//! Decomposition plan (stage 3): see README.md section "Этап 3" and
//! `C:\Users\doc\Desktop\QwenAgent\claude-context\plan-vm-stage3.md`.
//!
//! Planned modules (per phase):
//!   * `lexer`    — tokens (P0.1 / P2.2)
//!   * `preproc`  — #include/#define (P0.2 / P2.3)
//!   * `parser`   — AST (P0.4 / P2.4)
//!   * `values`   — VDATA model (P0.3 / D3)
//!   * `codegen`  — bytecode (P0.5 / P3.3)
//!   * `runtime`  — stack VM (P3.4)
//!   * `native`   — builtin bridge (P0.6 / P4.1)
//!   * `entities` — attribute/message layer (P4.2)

pub mod ast;
pub mod bytecode;
pub mod codegen;
pub mod lexer;
pub mod parser;
pub mod vm_interp;
pub mod preproc;
pub mod vm;

/// Error type for VM operations.
#[derive(Debug)]
pub enum Error {
    /// Something unexpected (message carries detail).
    Msg(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Msg(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
