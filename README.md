# CSP-Godot-Runtime

Слой совместимости модов **Corsairs Ship Pack** (Storm Engine) для **Godot 4.8** — чистый Rust, интеграция через GDExtension.

## Ключевые решения

1. **Чтение оригинальных ассетов напрямую — без переупаковки.** Файлы игры (`E:\Games\Corsairs Ship Pack`) читаются как есть: ридеры форматов (TX/DXT, GM/RDF, AN/ANI, ATG, INI) работают поверх оригинальных данных, ничего не переписывается и не конвертируется в промежуточные форматы. Проект — чисто слой совместимости поверх дистрибутива игры.

2. **Логика игры = нода Godot.** Игровая логика Storm Engine — 1389 `.c` скриптов (35.4 МБ, C-подобный язык) в `Program/` — исполняется нашей VM (`csp-vm`: lexer → parser → AST → bytecode → tree-walking интерпретатор) и связывается с Godot через GDExtension: вызовы нод, сцены и узлы Godot используются как рантайм для логики модов.

3. **Трансляция шейдеров D3D9 → SPIR-V.** Вулкан-рендер Godot работает со SPIR-V, поэтому шейдеры игры (.vso/.pso, HLSL-подобный D3D9) транслируются в SPIR-V. Референс трансляции — [DXVK](https://github.com/doitsujin/DXVK) (D3D9 → Vulkan/SPIR-V).

4. **Godot 4.8 (stable).** Интеграция через GDExtension (Rust + gdext), рендер через Vulkan.

5. **Лицензия GPLv3** — наследуется от Storm Engine (GPLv3).

## Архитектура

- **Ч5 — VM** (parser, lexer, bytecode, VM): ✅ **завершена**
  - Парсер C-подобного синтаксиса Storm → AST
  - Компилятор AST → bytecode
  - Tree-walking интерпретатор
  - 113 тестов проходят
  
- **Ч6 — рендер и ридеры форматов**: ✅ **завершена**
  - TX/DXT текстуры: 9208 файлов из игры парсятся
  - GM/RDF геометрия: vertex buffers, BSP, материалы
  - AN/ANI анимации: скелеты, кадры
  - ATG локаторы и материалы
  - 25 тестов форматов

- **Ч7 — интеграция GDExtension**: ⏳ **следующий этап**
  - Мост Storm ↔ Godot: VM вызывает ноды Godot
  - Рендер: текстуры/геометрия → Godot meshes
  - Скрипты: VM исполняет логику модов
  - Интеграционные тесты на реальной игре

## Команда

- `cargo test -p csp-vm` — 113 тестов VM (parser, lexer, VM, bytecode)
- `cargo test -p csp-formats` — 25 тестов форматов (TX, GM, AN, ATG)
- `cargo test --all` — полный тест-сьют
- `cargo run --example vm_exec_test` — исполнить реальный `.c` из игры
- `CSP_GAME_DIR="E:/Games/Corsairs Ship Pack" cargo test -p csp-formats` — интеграционные тесты на реальной игре

## Структура проекта

```
crates/
  csp-vm/         — VM: lexer, parser, AST, bytecode, VM
  csp-formats/    — ридеры форматов: TX, GM, AN, ATG, INI
  csp-godot/      — (пусто, будет GDExtension)
docs/
  format-map.md   — карта форматов Storm Engine
  vm-instruction-set.md — инструкция VM (Ч5.3)
```

## Статус Ч5 (VM)

- ✅ **Ч5.1** (parser): парсер C-подобного синтаксиса Storm → AST, 26 golden тестов
- ✅ **Ч5.2** (bytecode + VM): минимальный фреймворк (PushInt, Pop, Store, Load, Call, Return), 4 интеграционных теста
- ✅ **Ч5.5** (tree-walking VM): `vm.rs` (Value, Frame, Vm, call/return, binop/unop), 30 VM тестов
- ✅ **Ч5.6** (golden VM тесты): 6 тестов арифметики/переменных, 2 отложены для Ч6

## Статус Ч6 (форматы)

- ✅ **Ч6.1** (lexer unit): 15 тестов токенов и ключевых слов
- ✅ **Ч6.2** (parser golden): 22 теста AST структур
- ✅ **Ч6.3** (lexer edge cases): 38 тестов (unicode, preprocessor, comments)
- ✅ **Ч6.4** (VM control flow): exec тесты (if/else, while, for, return, var)
- ✅ **Ч6.5** (форматы): TX/DXT (9208 файлов), GM/RDF, AN/ANI, ATG — все протестированы на реальной игре

## Следующие шаги

1. **Ч7.1** — GDExtension мост (Rust → Godot)
2. **Ч7.2** — рендер интеграция (текстуры/геометрия → Godot)
3. **Ч7.3** — VM ↔ Godot скрипты (вызовы нод из VM)
4. **Ч7.4** — end-to-end тесты на реальных модах

## Ссылки

- [Storm Engine](https://github.com/storm-devs/storm-engine) — исходный движок игры
- [Godot 4](https://godotengine.org) — рантайм
- [docs/format-map.md](docs/format-map.md) — детальные форматы файлов Storm