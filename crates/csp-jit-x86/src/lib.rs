//! # csp-jit-x86 — JIT codegen for CSP scripts
//!
//! **Decision (2026-12-25):** LLVM/inkwell approach abandoned due to MSVC/MinGW
//! library format incompatibility on Windows. llvm-sys 201 expects MSVC `.lib`
//! files for Windows API (psapi, kernel32), but MSYS2 provides MinGW `.dll.a`
//! format. Both mingw64 and clang64 environments fail with the same error.
//!
//! **Alternative:** Pure Rust x86-64 machine code emission (see csp-vm::byte_vm::jit).
//! This crate is now a placeholder; use the csp-vm interpreter directly.

// Placeholder module — LLVM JIT not available due to toolchain incompatibility.