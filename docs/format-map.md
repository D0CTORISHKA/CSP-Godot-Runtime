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
| `Program/*.c` | **скриптовая логика игры** | C-подобный язык движка: `#include`, `#define`, динамические атрибуты (`aref`, `makearef`, `CheckAttribute`), `SendMessage(entity, "sig", MSG_*, &args)` | ✅ 1434 файлов; main = `Program/seadogs.c`; VM: `libs/core/compiler.cpp` (8k строк) + `plf_stack.h` + `s_functab/s_vartab/s_deftab` |

## Первичный осмотр (layout не подтверждён побайтово)

| Формат | Кол-во | Что это | Заметки |
|---|---|---|---|
| `.gm` | 8664 | 3D-модели | ASCII-хедер `"50.1\0"`; шаблон `GM.bt`; ридеры: `libs/model`, `libs/geometry`, tools `gm-to-obj`, `blender-gm-import` |
| `.COL` | 14944 | коллизии (палубы и т.п.) | бинарь, без магии в первых байтах; `libs/collide` |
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

1. **Лицензия проекта**: референс движка GPLv3 → если портируем код, наш код
   тоже GPL. Если только форматы (по спецификациям) — можно любую. Решить до
   публичного релиза.
2. `.vso/.pso` — D3D шейдеры: транслировать в Godot-шейдеры или заменять
   материалами? (вопрос к пользователю, когда дойдём до рендера)
3. Semantics скриптового языка: как движок кэширует скомпилированные скрипты
   (`[script] cache_mode`), где хранятся байткод-кэши (Stash/Cache?).
4. `.col` формат — нужен разбор `libs/collide`.
5.Godot-версия для gdext (4.x — какую?) — спросить пользователя.