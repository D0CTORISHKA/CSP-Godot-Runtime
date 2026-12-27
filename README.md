# CSP-Godot-Runtime

Слой совместимости модов **Corsairs Ship Pack** (Storm Engine) для **Godot 4.8** — чистый Rust, интеграция через GDExtension.

## Ключевые решения

1. **Чтение оригинальных ассетов напрямую — без переупаковки.** Файлы игры (`E:\Games\Corsairs Ship Pack`) читаются как есть: ридеры форматов (TX/DXT, GM/RDF, AN/ANI, ATG, INI) работают поверх оригинальных данных, ничего не переписывается и не конвертируется в промежуточные форматы. Проект — чисто слой совместимости поверх дистрибутива игры.

2. **Логика игры = нода Godot.** Игровая логика Storm Engine — 1389 `.c` скриптов (35.4 МБ, C-подобный язык) в `Program/` — исполняется нашей VM (`csp-vm`: lexer → parser → AST → bytecode → нативный код) и связывается с Godot через GDExtension: вызовы нод, сцены и узлы Godot используются как рантайм для логики модов.

3. **Трансляция шейдеров D3D9 → SPIR-V.** Вулкан-рендер Godot работает со SPIR-V, поэтому шейдеры игры (.vso/.pso, HLSL-подобный D3D9) транслируются в SPIR-V. Референс трансляции — [DXVK](https://github.com/doitsujin/DXVK) (D3D9 → Vulkan/SPIR-V); основной компилятор — официальный vkd3d Wine (см. [docs/форматы_шейдеров.md](docs/форматы_шейдеров.md)).

4. **Godot 4.8 (stable).** Интеграция через GDExtension (Rust + gdext), рендер через Vulkan.

5. **Лицензия GPLv3** — наследуется от Storm Engine (GPLv3).

6. **JIT — Cranelift (решение 2026-12-28).** Принят **Cranelift 0.139** (крейт `csp-jit-x86`): x86_64 native JIT подтверждён спайком — арифметика и ветвление компилируются и исполняются, **1000 компиляций функций за 0.28 с** (скорость достаточна для per-function AOT-компиляции bytecode). Зафиксированный факт ABI: вызов через `extern "C"`, не sysv64.

7. **Вся пользовательская БД — в папке `data/` рядом с бинарником билда.** Игра не плодит каталоги по системе, как Storm Engine (`%APPDATA%`, `Documents` и т.п.): кэш шейдеров, сохранения, настройки, моды и плагины живут в отдельных подпапках единого `data/` внутри папки билда проекта.

8. **Кэш шейдеров — диск-персистентный, в `data/shader-cache/`.** Компиляция D3D9→SPIR-V дорогая, поэтому при каждом запуске кэш **считывается**, а компилируются только ещё не виданные шейдеры (по хэшу оригинального шейдера); результат дозаписывается в кэш. Повторный запуск — без перекомпиляции.

9. **Плагины ≠ моды.** Две разные расширения:
   - **Плагины** (`data/plugins/`) — обращаются к самому CSP-Runtime-Godot и модифицируют его (GDExtension-механизм, API рантайма).
   - **Моды** (`data/mods/`) — встраиваются на этапе самого Godot (сцены/скрипты) и расширяют игру, не зная internals рантайма.

## Архитектура

- **Ч5 — VM** (parser, lexer, bytecode, VM): ✅ **завершена**
  - Парсер C-подобного синтаксиса Storm → AST
  - Компилятор AST → bytecode
  - Tree-walking интерпретатор
  - 113 тестов проходят

- **Ч6 — код-генерация и форматы**: ✅ **завершена**
  - **Парсер .dat → bytecode**: формат разобран по байтам (таблица опкодов, 43-байтные записи функций, имена/локалы/код) — `csp-bytecode::parser`, 12 тестов
  - **Cranelift 0.139 JIT** (`csp-jit-x86`): 4 теста (арифметика, ветвление, скорость компиляции)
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

- **Ч20 — шейдеры (аудит Ч18 завершён)**: 🔄 реализация
  - **Стратегия (принцип «слой совместимости»)**: читаем оригинальные шейдеры игры напрямую, не переупаковываем файлы игры. `.fx` (213 шт, текстовый HLSL техник D3D9) и `.vso`/`.pso` (6701+18108, legacy bytecode `01 01 ff ff`) → **SPIR-V** — исполняется Godot-рендерером нативно.
  - **Компилятор шейдеров**: **официальный vkd3d Wine** (https://gitlab.winehq.org/wine/vkd3d, master `3d46308`, 2026-12-10) — единственный разрешённый источник vkd3d в проекте. Подтверждено в этой сборке: `VKD3D_SHADER_SOURCE_D3D_BYTECODE` («Direct3D shader model 1, 2, and 3», include/vkd3d_shader.h:1639) → `SPIRV_BINARY`/`SPIRV_TEXT` (:3151), SM1–3 lowering — libs/vkd3d-shader/d3dbc.c.
  - **Точка входа игры в рендер**: `RESOURCE/DX9Device.cpp` (`CDevice::init_shaders`, `compile_shaders`, `CreateEffect`); привязка `.pso`↔`.fx` через `ResourceManager::create_shaders()` (RESOURCE/ResourceMgr.cpp:2361).

## Команда

- `cargo test --workspace` — полный тест-сьют (146 тестов, все зелёные)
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
  csp-jit-x86/    — Cranelift 0.139 JIT-бэкенд (x86_64 native)
  csp-formats/    — ридеры форматов: TX, GM, AN, ATG, INI
  csp-godot/      — (пусто, будет GDExtension)
docs/
  format-map.md         — карта форматов Storm Engine
  форматы_шейдеров.md  — аудит шейдеров и стратегия D3D9→SPIR-V
  vm/decisions.md       — решения по ВМ (D1–D5: стек-машина, семантическая совместимость, VData)
  vm/language.md        — разведка языка Storm (фазы, приоритеты, s_functab)
  status-2026-12-28.md — статус проекта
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

1. **Ч6.3** — JIT-компиляция bytecode → нативный код (Cranelift), верификация на золотых тестах интерпретатора
2. **Ч7.1** — GDExtension мост (Rust → Godot)
3. **Ч7.2** — рендер интеграция (текстуры/геометрия → Godot)
4. **Ч7.3** — VM ↔ Godot скрипты (вызовы нод из VM)
5. **Ч7.4** — end-to-end тесты на реальных модах

## Ссылки

- [Storm Engine](https://github.com/storm-devs/storm-engine) — исходный движок игры
- [Godot 4](https://godotengine.org) — рантайм
- [vkd3d](https://gitlab.winehq.org/wine/vkd3d) — официальный компилятор D3D→SPIR-V
- [docs/format-map.md](docs/format-map.md) — детальные форматы файлов Storm
- [docs/vm/decisions.md](docs/vm/decisions.md) — архитектура ВМ