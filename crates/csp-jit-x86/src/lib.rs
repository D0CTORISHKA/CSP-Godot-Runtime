//! # csp-jit-x86 — Cranelift JIT spike
//!
//! **Decision (2026-12-25):** LLVM/inkwell abandoned (MSVC/MinGW lib incompatibility).
//! Cranelift is the alternative: pure-Rust dependency, no C toolchain needed, fast compile.
//! This spike validates Cranelift JIT works on this machine before committing to it
//! as the codegen backend for CSP script VM.

use cranelift::prelude::*;
use cranelift::codegen::ir::UserFuncName;
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{default_libcall_names, Linkage, Module};

fn make_jit_module() -> JITModule {
    let mut flag_builder = settings::builder();
    flag_builder.set("is_pic", "false").unwrap();
    let isa = cranelift_native::builder()
        .expect("native target detection failed")
        .finish(settings::Flags::new(flag_builder))
        .expect("ISA build failed");
    JITModule::new(JITBuilder::with_isa(isa, default_libcall_names()))
}

/// JIT-compile `add(a: i32, b: i32) -> i32` via Cranelift and call it natively.
#[test]
fn cranelift_jit_add() {
    let mut module = make_jit_module();
    let mut ctx = module.make_context();
    let mut func_ctx = FunctionBuilderContext::new();

    let mut sig = module.make_signature();
    sig.params.push(AbiParam::new(types::I32));
    sig.params.push(AbiParam::new(types::I32));
    sig.returns.push(AbiParam::new(types::I32));

    let func_id = module.declare_function("add", Linkage::Export, &sig).unwrap();
    ctx.func.signature = sig;
    ctx.func.name = UserFuncName::user(0, func_id.as_u32());

    {
        let mut bcx: FunctionBuilder = FunctionBuilder::new(&mut ctx.func, &mut func_ctx);
        let block = bcx.create_block();
        bcx.switch_to_block(block);
        bcx.append_block_params_for_function_params(block);
        let a = bcx.block_params(block)[0];
        let b = bcx.block_params(block)[1];
        let sum = bcx.ins().iadd(a, b);
        bcx.ins().return_(&[sum]);
        bcx.seal_all_blocks();
        bcx.finalize(module.target_config());
    }
    module.define_function(func_id, &mut ctx).unwrap();
    module.clear_context(&mut ctx);
    module.finalize_definitions().unwrap();

    let ptr = module.get_finalized_function(func_id);
    let add_fn: unsafe extern "C" fn(i32, i32) -> i32 = unsafe { std::mem::transmute(ptr) };

    assert_eq!(unsafe { add_fn(2, 3) }, 5);
    assert_eq!(unsafe { add_fn(-100, 100) }, 0);
    assert_eq!(unsafe { add_fn(i32::MAX, 1) }, i32::MIN); // wrapping add, expected
}

/// Compile 1000 trivial functions in a loop — measures Cranelift compile throughput.
#[test]
fn cranelift_compile_speed() {
    let start = std::time::Instant::now();
    for i in 0..1000 {
        let mut module = make_jit_module();
        let mut ctx = module.make_context();
        let mut func_ctx = FunctionBuilderContext::new();

        let mut sig = module.make_signature();
        sig.params.push(AbiParam::new(types::I32));
        sig.returns.push(AbiParam::new(types::I32));

        let func_id = module
            .declare_function(&format!("fn_{i}"), Linkage::Local, &sig)
            .unwrap();
        ctx.func.signature = sig;
        ctx.func.name = UserFuncName::user(0, func_id.as_u32());

        {
            let mut bcx: FunctionBuilder = FunctionBuilder::new(&mut ctx.func, &mut func_ctx);
            let block = bcx.create_block();
            bcx.switch_to_block(block);
            bcx.append_block_params_for_function_params(block);
            let p = bcx.block_params(block)[0];
            let doubled = bcx.ins().iadd(p, p);
            bcx.ins().return_(&[doubled]);
            bcx.seal_all_blocks();
            bcx.finalize(module.target_config());
        }
        module.define_function(func_id, &mut ctx).unwrap();
        module.clear_context(&mut ctx);
        module.finalize_definitions().unwrap();

        let ptr = module.get_finalized_function(func_id);
        let f: unsafe extern "C" fn(i32) -> i32 = unsafe { std::mem::transmute(ptr) };
        assert_eq!(unsafe { f(21) }, 42);
    }
    let elapsed = start.elapsed();
    eprintln!("Cranelift: compiled+called 1000 functions in {:?}", elapsed);
    assert!(elapsed.as_secs() < 10, "Cranelift too slow: {:?}", elapsed);
}
#[test]
fn cranelift_abi_probe() {
    // Probe: does the JIT-ed function actually run our code?
    let mut module = make_jit_module();
    let mut ctx = module.make_context();
    let mut func_ctx = FunctionBuilderContext::new();

    let mut sig = module.make_signature();
    sig.params.push(AbiParam::new(types::I32));
    sig.returns.push(AbiParam::new(types::I32));
    let func_id = module.declare_function("probe", Linkage::Local, &sig).unwrap();
    ctx.func.signature = sig;
    ctx.func.name = UserFuncName::user(0, func_id.as_u32());

    {
        let mut bcx: FunctionBuilder = FunctionBuilder::new(&mut ctx.func, &mut func_ctx);
        let block = bcx.create_block();
        bcx.switch_to_block(block);
        bcx.append_block_params_for_function_params(block);
        let p = bcx.block_params(block)[0];
        let c = bcx.ins().iconst(types::I32, 21);
        let doubled = bcx.ins().iadd(p, p);
        let _ = c;
        bcx.ins().return_(&[doubled]);
        bcx.seal_all_blocks();
        bcx.finalize(module.target_config());
    }
    module.define_function(func_id, &mut ctx).unwrap();
    module.finalize_definitions().unwrap();

    let ptr = module.get_finalized_function(func_id);
    // Try different ABIs
    type FnPtr = unsafe extern "C" fn(i32) -> i32;
    let f: FnPtr = unsafe { std::mem::transmute(ptr) };
    eprintln!("C abi f(21) = {}", unsafe { f(21) });
    eprintln!("ptr = {:p}", ptr as *const u8);
}

/// Heavier function: 3 args, branch (like a bytecode dispatch), loop emulation.
#[test]
fn cranelift_complex_fn() {
    // fn complex(a: i32, b: i32, c: i32) -> i32 {
    //   let mut sum = a * 2 - b;
    //   if c > 0 { sum += c; } else { sum -= c; }
    //   sum
    // }
    let mut module = make_jit_module();
    let mut ctx = module.make_context();
    let mut func_ctx = FunctionBuilderContext::new();

    let mut sig = module.make_signature();
    sig.params.push(AbiParam::new(types::I32));
    sig.params.push(AbiParam::new(types::I32));
    sig.params.push(AbiParam::new(types::I32));
    sig.returns.push(AbiParam::new(types::I32));
    let func_id = module.declare_function("complex", Linkage::Local, &sig).unwrap();
    ctx.func.signature = sig;
    ctx.func.name = UserFuncName::user(0, func_id.as_u32());

    {
        let mut bcx: FunctionBuilder = FunctionBuilder::new(&mut ctx.func, &mut func_ctx);
        let entry = bcx.create_block();
        let then_bb = bcx.create_block();
        let else_bb = bcx.create_block();
        let exit = bcx.create_block();

        bcx.switch_to_block(entry);
        bcx.append_block_params_for_function_params(entry);
        let a = bcx.block_params(entry)[0];
        let b = bcx.block_params(entry)[1];
        let c = bcx.block_params(entry)[2];
        let two = bcx.ins().iconst(types::I32, 2);
        let a2 = bcx.ins().imul(a, two);
        let sum = bcx.ins().isub(a2, b);
        let zero = bcx.ins().iconst(types::I32, 0);
        let cond = bcx.ins().icmp(IntCC::SignedGreaterThanOrEqual, c, zero);
        bcx.ins().brif(cond, then_bb, &[], else_bb, &[]);

        bcx.switch_to_block(then_bb);
        let s1 = bcx.ins().iadd(sum, c);
        bcx.ins().return_(&[s1]);

        bcx.switch_to_block(else_bb);
        let s2 = bcx.ins().isub(sum, c);
        bcx.ins().return_(&[s2]);

        bcx.switch_to_block(exit);
        let _ = exit;
        bcx.ins().return_(&[zero]);
        bcx.seal_all_blocks();
        bcx.finalize(module.target_config());
    }
    module.define_function(func_id, &mut ctx).unwrap();
    module.finalize_definitions().unwrap();

    let ptr = module.get_finalized_function(func_id);
    let f: unsafe extern "C" fn(i32, i32, i32) -> i32 = unsafe { std::mem::transmute(ptr) };
    // (5, 3, 7): 5*2-3=7, c>=0 → +7 = 14
    assert_eq!(unsafe { f(5, 3, 7) }, 14);
    // (10, 4, -2): 20-4=16, c<0 → -(-2) = 18
    assert_eq!(unsafe { f(10, 4, -2) }, 18);
}
