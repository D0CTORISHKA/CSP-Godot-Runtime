# Отчёт: заглушки в VM (csp-vm) — 2026-12-28

## Что реализовано в vm.rs (tree-walking интерпретатор)

| Фича | Статус | Notes |
|------|--------|-------|
| Expr: Int/Float/Str/Ident/Binary/Unary | ✅ реализовано | eval_expr, eval_binary, eval_unary |
| Expr::Index (чтение arr[i]) | ✅ реализовано | Frame.arrays HashMap<String, Vec<Value>> |
| Stmt::Assign (ident + arr[i]=v) | ✅ реализовано | assign() обрабатывает Ident и Index |
| Stmt::VarDecl | ✅ реализовано | frame.set() |
| Stmt::If/While/For/Switch | ✅ реализовано | exec_stmt, control flow через ControlFlow enum |
| Stmt::Break/Continue/Return | ✅ реализовано | ControlFlow::Break/Continue, Value::Return |
| Expr::Call (вызов функции) | ⚠️ заглушка | call_function() → Ok(Null), нужен FuncTab (Ч5/Ч6) |
| Expr::Addr (&var) | ❌ заглушка | Err(NotImplemented), SETREF/SETREF_BXINDEX |
| Expr::Member (obj.attr) | ⚠️ заглушка | Ok(Null), нужны объекты/атрибуты |
| Expr::MemberDyn (obj.(var)) | ⚠️ заглушка | Ok(Null), резолв в рантайме |
| Expr::DynCall (call strvar()) | ❌ заглушка | Err(NotImplemented) |
| Stmt::EventHandler (#event_handler) | ❌ заглушка | Err(NotImplemented) |
| Stmt::AssignAddr (&var = v) | ❌ заглушка | Err(NotImplemented) |
| Stmt::FuncDef (определение функции) | ⚠️ no-op | Ok(Null), регистрация в FuncTab |
| Stmt::ExternDecl | ⚠️ no-op | Ok(Null), прототип — не исполняется |
| Stmt::Label | ⚠️ no-op | Ok(Null), метка — резолв в Ч6 |

## Игнорируемые тесты (parser bugs, не VM)

| Тест | Баг в парсере | Симптом |
|------|--------------|---------|
| exec_for_loop | parser.rs ~768: `for var = expr` ожидает Semi, а не RBrace | "ожидался Semi, получен RBrace" |
| exec_if_else | parser.rs: `if then else` keywords не распознаются | "Error parsing (unexpected Else)" |
| exec_switch | parser.rs: `case N:` парсится как Label, не stmt | "ожидался Semi, получен Label" |

## Следующие шаги (приоритет)

1. **FuncTab + call_function** — вызов пользовательских функций. Нужен реестр функций (имя → AST), Ч5/Ч6 резолв.
2. **Expr::Member/MemberDyn** — доступ к атрибутам объектов. Нужна object storage (HashMap<name, Value> per object).
3. **Parser fixes** — 3 синтаксиса (for-init, if/then/else, switch/case) нужно починить в parser.rs.
4. **Stmt::EventHandler** — регистрация обработчиков событий (#event_handler).
5. **Expr::Addr / Stmt::AssignAddr** — адресная арифметика (&var, &var = v).

## Архитектура VM

```
Vm {
    frame: Frame {
        locals: HashMap<String, Value>,      // локальные переменные
        globals: HashMap<String, Value>,      // глобальные переменные
        arrays: HashMap<String, Vec<Value>>,  // массивы (НОВОЕ)
        stack: Vec<String>,                   // стек вызовов (отладка)
    },
    control: ControlFlow,  // Normal | Break | Continue
}
```

exec_stmt() — tree-walking, обходит Stmt variants.
eval_expr() — обходит Expr variants.
eval_binary()/eval_unary() — арифметика.