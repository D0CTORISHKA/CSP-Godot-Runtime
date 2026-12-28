
## Реализация (2026-12-28)

### AST

```rust
pub enum Stmt {
    For {
        var: String,                    // имя переменной (упрощённая форма) или пустая строка (C-style)
        init: Box<Expr>,                 // инициализация
        condition: Option<Box<Expr>>,    // условие (C-style: Some, упрощённая: None)
        post: Option<Box<Expr>>,         // пост-инкремент (C-style: Some, упрощённая: None)
        body: Vec<Stmt>,
    },
    // ...
}
```

### Парсер

- **C-style**: `for (i=0; i<n; i++)` → `Stmt::For { var: "", init: Expr::Assign, condition: Some(Expr::Lt), post: Some(Expr::PostInc), body }`
- **Упрощённая**: `for (i=0)` → `Stmt::For { var: "i", init: Expr::Int, condition: None, post: None, body }`

### VM выполнение

Для C-style формы:
1. Evaluates `init` expression и объявляет переменную
2. В цикле: evaluates `condition` перед каждой итерацией
3. После тела цикла: evaluates `post` expression
4. Safety guard: максимум 10000 итераций

Для упрощённой формы:
1. Объявляет переменную с `init` значением
2. Проверяет truthy() переменной перед каждой итерацией
3. Инкрементирует переменную после каждой итерации

### Тесты

- `test_for_loop_c_style()` — полный C-style цикл со счётчиком
- `test_for_loop_simplified()` — упрощённая форма (упрощённая семантика Storm)

Все тесты проходят: ✅ 30 lib tests, 5 vm_golden tests

---

**Сессия**: 2026-12-28  
**Статус**: ✅ Реализовано  
**Коммит**: feat: implement C-style for-loop parsing
