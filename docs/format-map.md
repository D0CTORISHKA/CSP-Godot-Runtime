# Карта форматов Corsairs Ship Pack / Storm Engine

Дата первого анализа: 2026-12-20. Игра: `E:\Games\Corsairs Ship Pack` (v2.4.8.22).
Референсы: `refs/storm-engine` (исходники движка, GPLv3), `refs/seadogs-file-formats`
(шаблоны 010 Editor + плагины), `refs/sd-teho-public` (скрипты Sea Dogs: TEHO).

## Подтверждено (сверено с реальными файлами)

| Формат | Что это | Layout | Статус |
|---|---|---|---|
| `.tx` | контейнер текстур | header 24B: `i32 flags, i32 width, i32 height, i32 nmips, u32 format, i32 mip_size`; опц. палитра 256×4B (flags&1); затем `nmips` уровней `(w>>i)×(h>>i)` | ✅ арифметика размеров сходится побайтово (063pierres.tga.tx: 174104 = 24 + DXT1 512²+256²+128²+64²); формат по `renderer/src/texture.h`: 21=A8R8G8B8, 22=X8R8G8B8, 23=R5G6B5, 25=A1R5G5B5, 26=A4R4G4B4, 41=P8, 50=L8, 60=V8U8, 61=L6V5U5, '1TXD'..'5TXD'=DXT1-5 |
| `.an` | скелетная анимация | `u32 frame_count, u32 bone_count, f32 speed, i32 parents[bc], f32[3] bone_pos[bc], f32[3] frame_pos[fc], f32[4] rot[bc][fc]` (quat xyzw, bone-major) | ✅ amazon.an = 181944B = 12 + 15·4 + 15·12 + 721·12 + 15·721·16 — точно |
| `.ani` | INI-текст, ссылается на `.an` | `animation = X.an`, секции `[idle]` с `loop = true` и т.п. | ✅ текст, парсится как INI |
| `.atg` | текст: LOCATOR-дамп (материалы/локаторы) | `LOCATOR` + матрицы float'ами + блоки материалов + строки ошибок экспорта | ✅ текст, contains exporter errors; парзер lenient |
| `engine.ini`, `options` | конфиги | INI-подобный `key = value`, секции `[...]`, комментарии `;` | ✅ прочитан |
| `.gm` | 3D-модели (RDF) | `RDF_HEAD` 72 B (`i32 version, flags, name_size, names, ntextures, nmaterials, nlights, nlabels, nobjects, ntriangles, nvrtbuffs` + `CVECTOR bbox_size, bbox_center` + `f32 radius`), затем подряд: `globname[name_size]`, `i32 names[]`, `i32 tname[]`, materials×56 B, lights×80 B, labels×108 B, objects×104 B, triangles×6 B (3×u16), **все** vbuff-дескрипторы×8 B (type,size) **плотной группой**, затем блоки vertex-данных (stride = `36 + (type&3)*8 + (type>>2)*8`), при flags&2 — BSP (head 12 B, nodes×24 B, verts×12 B, tris×9 B) | ✅ 2026-12-22: **8659/8659** актуальных файлов byte-exact (v1.05 ×8178 + v1.06 ×481); баг чередующихся дескрипторов исправлен; шаблон `GM.bt` описывает *другую* игру — не использовать |
| `.COL` / `.col` | vertex-цвета моделей (sidecar) | сырой массив LE u32 (D3DCOLOR: B,G,R,A в памяти), по одному на вершину; применяется движком **только** когда count == total vertices соответствующего `.gm` (иначе игнорируется) | ✅ 2026-12-22: 14944 файла парсятся, 14920 (99.84%) совпадают с sibling `.gm`; 24 устаревших sidecar-файла (движок их тоже игнорирует) |
| `Program/*.c` | **скриптовая логика игры** | C-подобный язык движка: `#include`, `#define`, динамические атрибуты (`aref`, `makearef`, `CheckAttribute`), `SendMessage(entity, "sig", MSG_*, &args)` | ✅ 1434 файлов; main = `Program/seadogs.c`; VM: `libs/core/compiler.cpp` (8k строк) + `plf_stack.h` + `s_functab/s_vartab/s_deftab` |

### Версии `.gm` (поле `version` в RDF_HEAD)

| Version | Файлов | Статус |
|---|---|---|
| `0x312E3035` ('1.05') | 8178 | ✅ поддерживается, byte-exact |
| `0x312E3036` ('1.06') | 481 | ✅ поддерживается (layout идентичен 1.05), byte-exact |
| `0x312E3032` ('1.02') | 3 (sky.gm, big_sky.gm, small_sky.gm) | ⛔ легаси: layout отличается (-948 B к accounting); мёртвые dev-остатки, нигде не референсятся; движок рисует скайбоксы текстурами (SKY_NUM_TEXTURES), не моделью |
| `0x312E3031` ('1.01') | 2 (sphere.gm, light.gm) | ⛔ легаси: не парсится текущим layout; мёртвые dev-остатки в корне MODELS |

## Первичный осмотр (layout не подтверждён побайтово)

| Формат | Кол-во | Что это | Заметки |
|---|---|---|---|
| `.ogg/.wav/.mp3` | ~5260 | звук | FMOD (`fmod.dll`); пути в `engine.ini [sound]` |
| `.ptc` | 399 | patch clusters (трава/растительность?) | ASCII-хедер `"PTC        1.01        ETH"` |
| `.grs` | 172 | трава (grass) | ASCII-хедер `"Grss1.00"` |
| `.xps` | 68 | particle systems | ASCII-хедер `"PSYSv3.5"` |
| `.vso/.pso` | 15 | **скомпилированные DirectX шейдеры** | для Vulkan потребуют замены на Godot-шейдеры/материалы |
| `.zap` | 32 | маски пены/брызг вокруг островов (foam) | бинарь; шаблон ZAP.bt |
| `.dat` (hic.dat, star.dat) | 3 | похожи на массивы float (heightmap? звёзды?) | требует изучения |
| `.tf`, `.tx` (в других играх) | — | текстуры старых игр серии | шаблоны TF.bt/TX.bt |
| `.dff/.clf`, `.idf`, `.sc`, `.def`, `.dlm`, `.ani` | — | форматы Sea Dogs 1/2/AoS2 | шаблоны есть, в CSP не встречаются |

## Структура игры

```
E:\Games\Corsairs Ship Pack\
├── engine.exe, launcher.exe, engine.ini, options
├── Program\          # 1434 .c скрипта + подпапки (quests, ships, sea_ai, ...)
├── RESOURCE\
│   ├── MODELS\       # .gm (Ships, Characters, Islands, Locations, ...)
│   ├── Textures\     # 9208 .tx
│   ├── animation\    # .ani + .an
│   ├── Particles\    # .xps
│   ├── Sounds\       # ogg/wav
│   ├── Sea\, foam\, techniques\, INI\, VIDEOS\, shared\
│   └── hic.dat, star.dat
├── OptionalMods\     # ZIP-моды сообщества
└── backup_prev_path\
```

Моды CSP = ZIP с папками `Program` и/или `RESOURCE`, распаковываются в корень
игры с заменой файлов → наш рантайм должен читать ту же структуру как есть.

## Открытые вопросы

1. ~~Лицензия~~ ✅ РЕШЕНО 2026-12-20: **GPLv3**, репозиторий публичный.
2. ~~`.vso/.pso`~~ ✅ РЕШЕНО 2026-12-20: **транслировать D3D9→SPIR-V**
   (референс: https://github.com/doitsujin/DXVK).
3. ~~Semantics скриптового языка~~ ✅ РАЗВЕДЕНО 2026-12-22: кэш байткода →
   `fs::GetStashPath()/Cache/` + файл `state` (uint64-fingerprint от пути Program);
   формат — сырой memcpy POD-слепот структур компилятора (не версионируется, не переносим);
   `[script] cache_mode`: 0=off (в игре), 1=on+runtime check, 2=on once. Полная грамматика/
   семантика языка — в `docs/vm/language.md`, решения по нашей ВМ — `docs/vm/decisions.md`.
4. ~~`.col` формат~~ ✅ РЕШЕНО 2026-12-22: сырой массив u32-цветов
   (вершинных), применяется только при count == total vertices `.gm`;
   см. таблицу подтверждённых форматов.
5. ~~Godot-версия~~ ✅ РЕШЕНО 2026-12-20: **Godot 4.5 stable** (установить
   на этапе GDExtension).

## Эмпирические уточнения `.tx` (2026-12-20/21, побайтово против реальных файлов)

- Поле `format` на диске — ASCII `"DXT1".."DXT5"` (u32 LE `0x31545844..0x35545844`);
  это в точности C multi-char константы `'1TXD'..'5TXD'` из `texture.h`.
- Размер пикселя: A8R8G8B8/X8R8G8B8 = **4B**, R5G6B5/A1R5G5B5/A4R4G4B4/
  V8U8/L6V5U5 = **2B**, P8/L8 = 1B. DXT1 = 8B на 4×4 блок, DXT3/5 = 16B.
- Контроль: `Ammo/4003140.tga.tx` (256², A8R8G8B8, nmips=9) = 349548 =
  24 + 4·(256²+128²+…+1²) — точно. `1sandShore1.tga.tx` (512², DXT5,
  nmips=8) = 349544 = 24 + 16·(128²+64²+…+4²/16) — точно.
- Встречаются nmips до 9 и больше (полные цепочки до 1×1).