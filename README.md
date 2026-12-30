# CSP-Godot-Runtime

Слой совместимости модов **Corsairs Ship Pack** (Storm Engine) для **Godot 4.8** — чистый Rust, интеграция через GDExtension.

## Ключевые решения

### 1. Чтение оригинальных ассетов напрямую — без переупаковки

Файлы игры (`E:\Games\Corsairs Ship Pack`) читаются как есть: ридеры форматов (TX/DXT, GM/RDF, AN/ANI, ATG, INI) работают поверх оригинальных данных, ничего не переписывается и не конвертируется в промежуточные форматы. Проект — чисто слой совместимости поверх дистрибутива игры.

**Преимущества:**
- Не ломаем оригинальные файлы игры
- Можно обновлять/переустанавливать игру без потери прогресса
- Нет промежуточного кэша ассетов (кроме кэша шейдеров)
- Минимальное дисковое пространство

### 2. Игровая логика = нода Godot

Игровая логика Storm Engine — 1389 `.c` скриптов (35.4 МБ, C-подобный язык) в `Program/` — исполняется нашей VM (`csp-vm`: lexer → parser → AST → bytecode → нативный код) и связывается с Godot через GDExtension: вызовы нод, сцены и узлы Godot используются как рантайм для логики модов.

**Статус парсинга (2026-12-30, полный прогон по `E:\Games\Corsairs Ship Pack\Program`):** **1407/1407 файлов (100%)** — все 1389 `.c` и 18 заголовков `.h` разбираются парсером без падений (`cargo test --release -p csp-vm --test parse_all_test -- --ignored`, 0.92 с). Закрыты все ~10 классов инцидентов с 2026-12-29: array-size как произвольное выражение, comma-выражения (init `for`), switch-`else` как default-ветка, member-доступ к ключевым словам через `.`, незакрытый блок на `EndOfProgramm` (Storm-расширение), присваивание в скобках `if (a = b)` и др. Врата Ч5/Ч6 сняты.

### 3. Трансляция шейдеров D3D9 → SPIR-V

Вулкан-рендер Godot работает со SPIR-V, поэтому шейдеры игры (.vso/.pso, HLSL-подобный D3D9) транслируются в SPIR-V. 

**Референс трансляции:** [DXVK](https://github.com/doitsujin/DXVK) (D3D9 → Vulkan/SPIR-V)  
**Компилятор:** официальный [vkd3d Wine](https://gitlab.winehq.org/wine/vkd3d) (единственный разрешённый источник vkd3d в проекте)  
**Детали:** см. [docs/форматы_шейдеров.md](docs/форматы_шейдеров.md)

**Кэш шейдеров:** диск-персистентный в `data/shader-cache/`, компилируются только новые шейдеры (по хэшу оригинального шейдера).

### 4. Godot 4.8 (stable)

Интеграция через GDExtension (Rust + gdext), рендер через Vulkan.

### 5. Лицензия GPLv3

Наследуется от Storm Engine (GPLv3).

### 6. JIT — Cranelift (решение 2026-12-28)

Принят **Cranelift 0.139** (крейт `csp-jit`): x86_64 native JIT подтверждён спайком — арифметика и ветвление компилируются и исполняются, **1000 компиляций функций за 0.28 с** (скорость достаточна для per-function AOT-компиляции bytecode). Зафиксированный факт ABI: вызов через `extern "C"`, не sysv64.

### 7. Вся пользовательская БД — в папке `data/` рядом с бинарником билда

Игра не плодит каталоги по системе, как Storm Engine (`%APPDATA%`, `Documents` и т.п.): кэш шейдеров, сохранения, настройки, моды и плагины живут в отдельных подпапках единого `data/` внутри папки билда проекта.

### 8. Кэш шейдеров — диск-персистентный, в `data/shader-cache/`

Компиляция D3D9→SPIR-V дорогая, поэтому при каждом запуске кэш **считывается**, а компилируются только ещё не виданные шейдеры (по хэшу оригинального шейдера); результат дозаписывается в кэш. Повторный запуск — без перекомпиляции.

### 9. Плагины ≠ моды

Две разные расширения:
- **Плагины** (`data/plugins/`) — обращаются к самому CSP-Runtime-Godot и модифицируют его (GDExtension-механизм, API рантайма).
- **Моды** (`data/mods/`) — встраиваются на этапе самого Godot (сцены/скрипты) и расширяют игру, не зная internals рантайма.

## Архитектура

- **Ч5 — VM** (lexer, preproc, parser, AST, VM): ✅ **парсинг корпуса завершён** (2026-12-30)
  - lexer → preproc → parser → AST (`crates/csp-vm/src/{lexer,preproc,parser,ast}.rs`): C-подобный синтаксис Storm Engine, включая `#define` и Storm-расширения — присваивание в скобках условия (`if (a = b)`), незакрытый блок на `EndOfProgramm`, member-доступ к ключевым словам через `.` (`x.goto`), comma-выражения в init `for` (`Expr::Seq`), switch-`else` как default-ветка, array-size как произвольное выражение
  - **1407/1407 файлов (100%)** корпуса `E:\Games\Corsairs Ship Pack\Program` разбираются без падений: 1389 `.c` + 18 `.h`, 0.92 с (`cargo test --release -p csp-vm --test parse_all_test -- --ignored`)
  - Tree-walking интерпретатор (`vm.rs`, `vm_interp.rs`): if/else, while, for, return, var, функции, switch/default
  - Представление bytecode (`bytecode.rs`) и IR (`ir.rs`) — вход для Ч6
  - Врата Ч5/Ч6 сняты: парсинг закрыт полностью, фронт ушёл в семантику/исполнение по корпусу

- **Ч6 — код-генерация и форматы**: 🔄 **в работе**
  - ✅ **Bytecode codegen (AST → bytecode)**: `csp-vm/src/codegen.rs` — ExprCompiler (Literal, Ident, Call, Binary, Unary, Index, Member, MemberDyn, DynCall, логика), StmtCompiler (Expr, Assign, If, While, For, VarDecl) с jump patching
  - ✅ Тесты: `codegen_interp_test` 4/4, `ch6_smoke` 8/8, `ch6_vm_exec` 9 (+2 ignored), `instruction_parser_test` 28
  - ⏳ Codegen ещё не покрывает: Switch/Case/Default, Break/Continue, FuncDef/Return, Label, EventHandler, ExternDecl, AssignAddr — все `unimplemented!()` в `codegen.rs`
  - ✅ **Cranelift 0.139 JIT** (`csp-jit`): x86_64 native, ABI `extern "C"`, 4 теста (арифметика, ветвление, скорость компиляции)
  - ⏳ Связка codegen → JIT → native и load/store resolution (local vs global) — следующий шаг Ч6
  - ✅ **Форматы** (`csp-formats`, читают оригинальные файлы напрямую): TX/DXT текстуры (9208 файлов), GM/RDF геометрия (8659 файлов, byte-exact), AN/ANI анимации, ATG локаторы/материалы, COL vertex-color sidecar (14944 файла), INI
  - ⏳ Не реализованы: `.ptc`, `.grs`, `.xps`, `.zap`, `.dat`, `.tf`

- **Ч7 — интеграция GDExtension**: ⏳ **следующий этап** (крейт `csp-godot` ещё не создан)
  - Мост Storm ↔ Godot: VM вызывает ноды Godot
  - Рендер: текстуры/геометрия → Godot meshes
  - Скрипты: VM исполняет логику модов
  - Интеграционные тесты на реальной игре

- **Ч20 — шейдеры (аудит Ч18 завершён)**: 🔄 реализация
  - **Стратегия (принцип «слой совместимости»)**: читаем оригинальные шейдеры игры напрямую, не переупаковываем файлы игры. `.fx` (213 шт, текстовый HLSL техник D3D9) и `.vso`/`.pso` (6701+18108, legacy bytecode `01 01 ff ff`) → **SPIR-V** — исполняется Godot-рендерером нативно.
  - **Компилятор шейдеров**: **официальный vkd3d Wine** (https://gitlab.winehq.org/wine/vkd3d, master `3d46308`, 2026-12-10) — единственный разрешённый источник vkd3d в проекте. Подтверждено в этой сборке: `VKD3D_SHADER_SOURCE_D3D_BYTECODE` («Direct3D shader model 1, 2, and 3», include/vkd3d_shader.h:1639) → `SPIRV_BINARY`/`SPIRV_TEXT` (:3151), SM1–3 lowering — libs/vkd3d-shader/d3dbc.c.
  - **Точка входа игры в рендер**: `RESOURCE/DX9Device.cpp` (`CDevice::init_shaders`, `compile_shaders`, `CreateEffect`); привязка `.pso`↔`.fx` через `ResourceManager::create_shaders()` (RESOURCE/ResourceMgr.cpp:2361).

## Команда

- `cargo test --workspace` — полный тест-сьют (149 тестов, все зелёные, 2026-12-29)
- `cargo test -p csp-vm` — тесты VM (parser, lexer, VM, bytecode)
- `cargo test -p csp-formats` — тесты форматов (TX, GM, AN, ATG)
- `cargo test -p csp-bytecode` — парсер .dat + JIT (Cranelift)
- `cargo run --example vm_exec_test` — исполнить реальный `.c` из игры
- `CSP_GAME_DIR="E:/Games/Corsairs Ship Pack" cargo test -p csp-formats` — интеграционные тесты на реальной игре

## Структура проекта

```
crates/
  csp-vm/         — VM: lexer, parser, AST, bytecode, VM
  csp-bytecode/   — парсер .dat → bytecode (формат скриптов игры)
  csp-jit/    — Cranelift 0.139 JIT-бэкенд (x86_64 native)
  csp-formats/    — ридеры форматов: TX, GM, AN, ATG, INI
  csp-godot/      — (пусто, будет GDExtension)
docs/
  format-map.md         — карта форматов Storm Engine
  форматы_шейдеров.md  — аудит шейдеров и стратегия D3D9→SPIR-V
  vm/decisions.md       — решения по ВМ (D1–D5: стек-машина, семантическая совместимость, VData)
  vm/language.md        — разведка языка Storm (фазы, приоритеты, s_functab)
  status-2026-12-28.md — статус проекта
  status-2026-12-29.md — статус проекта (актуальный: sweep 1164/1407, классы остатка)
```

### Runtime-каталоги (создаются рядом с бинарником билда, игра не трогает систему)

```
data/
  shader-cache/   — кэш скомпилированных SPIR-V (по хэшу шейдера игры).
                    Запуск: читаем кэш → компилируем только новые → дозаписываем.
  saves/          — сохранения игр (одна папка на игру/мод), а не разброс по %APPDATA%
  settings/       — конфиги и настройки (ini/json), общие для рантайма
  mods/           — моды: встраиваются на этапе Godot (пак-структура .tscn/.gd/скрипты VM)
  plugins/        — плагины: динамические расширения, обращаются и модифицируют
                    сам CSP-Runtime-Godot (API рантайма)
```

## Следующие шаги

1. **Ч5 (parser)** — закрыть оставшиеся классы синтаксиса Storm Engine (array-size EXPR, LParen в declaration-контексте, instruction-level RParen/LBrace/Else/Eq) → 100% парсинга 1407 файлов
2. **Ч6 (codegen)** — Switch/Case/Break/Continue, FuncDef/Return, Label/EventHandler, load/store resolution (local vs global scope)
3. **Ч6 (JIT)** — связка bytecode codegen → Cranelift → native код, верификация на золотых тестах интерпретатора
4. **Ч7** — GDExtension мост: VM ↔ Godot (вызовы нод, рендер, end-to-end тесты на реальной игре)

## Ссылки

- [Storm Engine](https://github.com/storm-devs/storm-engine) — исходный движок игры
- [Godot 4](https://godotengine.org) — рантайм
- [vkd3d](https://gitlab.winehq.org/wine/vkd3d) — официальный компилятор D3D→SPIR-V
- [docs/format-map.md](docs/format-map.md) — детальные форматы файлов Storm
- [docs/vm/decisions.md](docs/vm/decisions.md) — архитектура ВМ