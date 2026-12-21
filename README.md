# CSP-Godot-Runtime

Слой совместимости для запуска модов **Corsairs Ship Pack** (игра на движке
[Storm Engine](https://github.com/storm-devs/storm-engine), серия «Корсары»)
в **Godot 4** (рендерер Vulkan, интеграция через Rust).

Идея: Godot выступает плеером/рантаймом — читает оригинальные ассеты игры
напрямую из папки игры (без переупаковки), исполняет скриптовую логику Storm
Engine и транслирует вызовы в ноды Godot.

## Статус (2026-12-21)

### Готово и протестировано (17 интеграционных тестов, все зелёные)
- `crates/csp-formats` — криейт ридеров форматов (чистый Rust, 0 зависимостей):
  - **`tx.rs`** — контейнер текстур `.tx`: DXT1/3/5 + raw D3D-форматы
    (A8R8G8B8, X8R8G8B8, R5G6B5, A1R5G5B5, A4R4G4B4, P8, L8, V8U8, L6V5U5)
    → RGBA8; палитра, кубмапы (6 граней), mip-цепочки. **Все 9208 `.tx` игры
    парсятся.** Эмпирически: DXT-коды на диске = ASCII `"DXT1".."DXT5"`;
    у ~1844 портретов есть trailing-футер (+94 B) — толерируется.
  - **`an.rs`** — скелетные анимации `.an` (layout сверен с `an_file.h`
    движка и побайтово с `amazon.an`: 721 кадр, 15 костей).
  - **`ini.rs` / `ani.rs`** — generic INI (engine.ini, options) и дескрипторы
    анимаций `.ani` (case-insensitive lookup, дубли ключей через `get_all`).
  - **`atg.rs`** — ленивый парсер `.atg` (LOCATOR-ы, матрицы, материалы).
- Интеграционные тесты читают реальную игру: env `CSP_GAME_DIR`
  (по умолчанию `E:/Games/Corsairs Ship Pack`), graceful skip без игры.

### Решения проекта (2026-12-20/21)
- **Лицензия: GPL-3.0-only** (движок-референс GPLv3; планируем портить семантику
  его скриптовой ВМ).
- **Godot 4.5 stable** — целевая версия для gdext.
- **`.vso/.pso` (D3D9-шейдеры) → транслировать в SPIR-V** (референс:
  [DXVK](https://github.com/doitsujin/DXVK)).
- Репозиторий **публичный**.
- DXT1 mode A (c0>c1): палитра `[C0, C1, avg, avg]` — визуальная проверка
  отложена до первого рендера.

### Изучено (форматы)
- Игровая логика — 1434 `.c` скрипта в `Program/` (C-подобный язык движка;
  компилятор `libs/core/compiler.cpp` ~8k строк + стековая ВМ `plf_stack.h`).
- Полная карта форматов — `docs/format-map.md`.

## Следующие шаги (план)
1. `.gm` (8664 3D-модели) — по `GM.bt`, `libs/model`, `libs/geometry`,
   `tools/gm-to-obj`. *(в работе)*
2. `.col` (14944 коллизий) — по `libs/collide`.
3. ВМ скриптов (самый большой этап) — семантика из `libs/core/*`.
4. GDExtension на Rust (gdext) для Godot 4.5 + Vulkan.
5. Рендер: `.gm`→MeshInstance, `.tx`→ImageTexture, `.vso/.pso`→SPIR-V.

## Структура

```
crates/csp-formats/   # ридеры форматов ассетов (чистый Rust, без зависимостей)
docs/                 # карта форматов и наблюдения
refs/                 # референсные репозитории (git-ignored, не часть сборки)
```

## Сборка и тесты

```bash
cargo test --release -p csp-formats   # интеграционные тесты читают игру из
                                       # CSP_GAME_DIR (default E:/Games/Corsairs Ship Pack)
```

Полный обход 9208 текстур в debug-сборке занимает ~12 мин; `--release` ~1.5 мин.

## Лицензия

GPL-3.0-only — see [LICENSE](LICENSE). Референс Storm Engine также GPLv3.