# Язык скриптов Storm Engine — результаты разведки (Фаза 0, P0.1–P0.7)

Дата: 2026-12-22. Референс: `refs/storm-engine/src/libs/core/` (31 144 строк).
Игровые скрипты: `E:\Games\Corsairs Ship Pack\Program` — 1389 `.c`, 35.4 МБ, avg 25 КБ (сверено тестом Ч2).
Вход: `engine.ini` → `[run] seadogs.c`, `[script] program_directory = PROGRAM`.

## 1. Поверхность языка (P0.1 — token.cpp/h)

Лексер — одиночный класс TOKEN, посимвольный, UTF-8 aware (u8_inc).

**Типы объявлений** (ключевые слова, регистронезависимые — iEquals):
`int`, `bool` (alias int!), `float`, `string`, `object`, `ref`, `aref`, `ptr`, `void`.

**Ключевые слова управления:** `for`, `if`, `else`, `while`, `switch`, `case`, `break`,
`continue`, `goto`, `return`, `:` (метка), `native`, `extern`, `call` (динамический вызов).

**Операторы:** `= == != > >= < <= + - * / ^ % ++ -- += -= *= /= && || & !` + скобки `()[]{}` `,` `;` `.`

**Литералы:**
- Числа: ТОЛЬКО десятичные (`IsNumber`: 0-9). Hex-литералов в языке НЕТ (все `0x…` в скриптах —
  внутри строк/комментариев). Float: цифры + одна точка, суффикс `f` (StopArgument special case).
- Строки: `"..."` до ПЕРВОЙ закрывающей кавычки. **Экранирования НЕТ** — строка не может содержать `"`.
  Скрипты используют `"\1"`-подобные маркеры — они доходят до рантайма как literal-байты `\`+`1`.
- `true`/`false` → TRUE_CONST/FALSE_CONST (int 1/0).
- Многосимвольные константы `'c'` — НЕТ.

**Комментарии:** только `/* */`. `//` и `#ifndef`/`#endif` → LINE_COMMENT → COMMENT (вырезаются):
**условной компиляции в языке НЕТ**.

**Директивы:** `#include "file"`, `#define name value`, `#event_handler("Event","func")`,
`#libriary "name"` (9 использований), `#hold` (мёртв — psnip_trap), `#file` (debug).

**Хитрости лексера:** StopArgument зашивает двухсимвольные операторы в самом скане; хэш-таблица
keywords — 256 корзин, hash от первых 4 символовLowercase; lookahead=1 через ProgramSteps (16 слотов).

## 2. Препроцессор и сборка (P0.2 — compiler.cpp Compile())

Двухпроходная компиляция сегмента (= одного входного .c):

**Проход 1 (регистрация):** скан всех токенов:
- `#include` → LoadFile + AppendProgram — все файлы склеиваются в ОДИН буфер pData
  (разделители между файлами: `\r\n` или `;` — чтобы токены не склеивались). Рекурсия:
  #include внутри включаемого файла тоже работает (Files_list — уникализация имён).
- `#define name value` → DefTab (имя → deftype=тип токена + 4 байта: int32 / float / указатель
  на строку). Подстановка: в размерах массивов `int a[SIZE]` (FindDef) и в выражениях
  (DetectUnknown → DEFINE_VAL). Только скалярные значения.
- Объявления функций → FuncTab; глобальные переменные → VarTab (+ инициализация литералами,
  в т.ч. списки для массивов). Дубли функций/переменных = фатальная ошибка компиляции.
- `extern func(args);` / `native func(args);` → объявление аргументов внешней функции
  (IMPORTED_SEGMENT_ID, imported_func — C++ колбэк).

**Проход 2 (кодоген):** CompileBlock → токен-поток Segment.pCode.

**Сегмент** = один входной файл; в игре фактический вход — `seadogs.c` (2589 строк, 49 #include,
в т.ч. `storm-engine\layers.h`, `events.h`, `_mod_on_off.h` — движковые заголовки подключены КАК скрипты).
Остальные 1300+ файлов подключаются через них (DIALOGS 4.2 МБ/862 файла — самый большой модуль).

**Кэш байткода — ОТКРЫТЫЙ ВОПРОС #3 format-map ЗАКРЫТ:**
`[script] cache_mode` (0=off [в игре], 1=on+runtime check, 2=on, check once). Кэш лежит в
`fs::GetStashPath()/Cache/` + файл `state` (uint64 fingerprint = хэш пути ProgramDirectory).
Формат (SaveSegmentToCache → Save{Defines,Variables,Functions,ScriptLibraries,EventHandlers,ByteCode}ToCache):
сырой побайтовый слепок POD-структур компилятора (BufferWriter/BufferReader, memcpy без версионирования).
**Не переносим между версиями движка.** `[script] codefiles=1` → дамп токен-потока `<name>.b` рядом
— готовый материал для дифференциальных тестов our VM.

## 3. Модель значений (P0.3 — data.h/v_data.h)

`DATA` — тегированный объект (не enum!): `Data_type` (S_TOKEN_TYPE) + поля lValue(int32),
fValue(float), sValue(std::string), pValue(uintptr), bArray+ArrayPTR(vector<DATA>), pReference(DATA*),
object_id(entid_t), AttributesClass(ATTRIBUTES*), nGlobalVarTableIndex.
- int32 — основное числовое представление («int» в скриптах); float — отдельный тип; bool = int.
- Массивы: elements>1; индексация через BX (STACK_WRITE_BXINDEX / SETREF_BXINDEX).
- `ref` — ссылка на DATA*; `aref` — ссылка на ATTRIBUTES* (dynamic attributes — first-class).
- Приведение: Convert(type) — динамическое, в рантайме.
- Регистры рантайма: rAX, rBX (операнды выражений), ExpressionResult, rAP (указатель ATTRIBUTES
  для цепочки точек).

## 4. Грамматика (P0.4 — expression.cpp, compiler.cpp CompileBlock)

**Приоритеты выражений** (CompileExpression_L0..L7; L0 — низший):
| Уровень | Операторы | Примечание |
|---|---|---|
| L0 | `&&` `\|\|` | короткое замыкание: JUMP_Z/JUMP_NZ + OP_BOOL_CONVERT |
| L1 | `== != < > <= >=` | |
| L2 | `+ -` | |
| L3 | `* / %` | |
| L4 | `^` | степень; ОДИНАРНОЕ вхождение (if, не while) → неассоциативно (в C правоассоциативно!) |
| L5 | унарные `+ - !` | OP_SMINUS / OP_BOOL_NEG |
| L6 | `( ... )` | внутри → L1 (не L0!) |
| L7 | атомы | NUMBER/FLOAT/STRING/true/false, переменные, вызовы |

Вход CompileExpression обрабатывает ведущий `&var` (address-of → SETREF / SETREF_BXINDEX).
Индекс `var[expr]`: индекс компилируется на L2.

**Доступ к атрибутам:** `obj.attr`, `obj.(varname)` (динамическое имя из строковой переменной!),
`obj[expr].attr`, цепочки через `.`. Инструкции: MOVEAP / MOVEAP_BXINDEX / ADVANCE_AP +
ACCESS_WORD_CODE(u32 — код строки через SCodec) или VARIABLE/LOCAL_VARIABLE; итог: STACK_WRITE + AP_VALUE.

**Вызовы:** `func(args)` → CALL_FUNCTION(u32 func_code) + ARGS_NUM(u32) — аргументы лежат в SStack
до вызова. Динамический `call strvar(args)` → CALL + имя переменной.

**Инструкции (CompileBlock):** if/else, while, for, switch/case, goto+метки (LabelTable +
LabelUpdateTable — patch-таблица), return/return void, break/continue, блоки `{}`,
выражение-как-инструкция (UNKNOWN → CompileUnknown → lvalue assignment или вызов), `#event_handler`.

## 5. Байткод (P0.5 — КЛЮЧЕВОЙ ИНСАЙТ)

**«Байткод» = ТОКЕН-ПОТОК.** Скомпилированный сегмент (Segment.pCode) — последовательность записей
CompileToken: `[type:1B][len:1B, либо 0xFF+u32 если ≥0xFF][payload-блоки подряд]`.
Рантайм BC_Execute (compiler.cpp 3832–5808) — интерпретатор с большим switch по типу токена;
выражения исполняются BC_ProcessExpression_L0..L7 (зеркало компиляции).
**Это НЕ классическая стек-машина с опкодами** — «инструкции» это те же токены языка +
служебные (STACK_ALLOC/PUSH/POP/READ/WRITE, AX/BX/AP/AP_VALUE, MOVE/MOVEAP/ADVANCE_AP,
JUMP/JUMP_Z/JUMP_NZ с u32 offset, CALL_FUNCTION, ARGS_NUM, VARIABLE/LOCAL_VARIABLE с u32 var_code).

**FuncInfo:** name, local_vars[], segment_id, offset (позиция в токен-потоке сегмента;
INVALID_FUNC_OFFSET= unloaded/внешняя), stack_offset, arguments, return_type, imported_func,
extern_arguments, usage_time, number_of_calls.

**Соглашение о вызовах (BC_CallFunction):** аргументы уже вычислены и лежат в SStack;
check_sp = DataNum − arguments; после вызова — проверка баланса стека (SetError, НЕ фатально);
сохранение/восстановление (pRun_fi, InstructionPointer, ip, pRunCodeBase) — рекурсия через C++ стек.
INTERNAL_SEGMENT_ID=0xFFFFFFFF → BC_CallIntFunction (C++ по коду n);
IMPORTED_SEGMENT_ID=0xFFFFFFFE → imported_func(&SStack).
S_STACK = vector<DATA*> ( Push/Pop/Read/InvalidateFrom).

## 6. Нативный API (P0.6 — internal_functions.cpp, таблицы)

IntFuncTable — плоский varargs-массив троек `(argsNum, name, returnType)`, ~100 функций.
Регистрация: InitInternalFunctions → FuncTab.AddFunc(segment_id=INTERNAL_SEGMENT_ID, offset=n).

**Частотность вызовов в реальных 1389 скриптах** (grep, word-boundary):
sti 18338, CheckAttribute 12015, and 10418, DeleteAttribute 6363, Rand 4973, MakeInt 3368,
stf 3064, SendMessage 2068, argb 1966, GetEventData 1124, SetEventHandler 1122, DelEventHandler 1095,
or 812, Trace 722, GetAttributesNum 613, GetAttributeN 564, MakeFloat 551, UnloadSegment 432,
IsEntity 405, findSubStr 393, strcut 347, GetAttributeName 340, PostEvent 280, Event 275,
CopyAttributes 192, Stop 191, strlen 170, LayerAddObject 169, CreateEntity 163, LoadSegment 153,
DeleteClass 133, sin 104, GetAttributeValue 92, frnd 82.
**→ Минимальное ядро (~25 функций: sti/stf/fts, CheckAttribute/DeleteAttribute, GetAttributeN/Name/Value,
argb, Rand/MakeInt/MakeFloat, SendMessage/GetEventData/SetEventHandler/DelEventHandler, and/or/shl/shr,
Trace, IsEntity, CreateEntity, LoadSegment/UnloadSegment, strlen/strcut/findSubStr) покрывает >95% вызовов.**

Синтаксис использования в скриптах: #include 545, #define 1149, #event_handler 213,
goto 1576, makearef 2453, makeref 1857, native 106, extern 77, call 284.

**Модель сущностей:** entid_t (uint32); ATTRIBUTES — динамическое дерево имён→значений с children;
MESSAGE (message.h) — класс/имя/параметры события; #event_handler регистрирует обработчик в EventTab;
PostEvent — отложенное событие (S_EVENTMSG с таймингом, ProcessFrame обрабатывает очередь).
Сохранения: SaveState/LoadState (fstream-слепки) + SaveVariable/LoadVariable (save_load.h — формат
сейвов оригинала; решение D5).

## 7. Инвентарь скриптов (P0.7)

- **1389 .c, 35.4 МБ, avg 25 КБ (сверено тестом Ч2; в P0.7 ошибочно было 70.9 МБ — удвоение)** Крупнейшие: Quests/quests_reaction.c 748 КБ, Ships/Ships_init.c 392 КБ,
  Quests/reaction_functions/blackorchid.c 380 КБ, SEA_AI/AIShip.c 356 КБ, ITEMS/initItems.c 339 КБ.
- По модулям (МБ/файлов): DIALOGS 4.2/862, INTERFACE 3.4/102, Quests 2.5/31, Locations 2.4/47,
  scripts 2.0/101, characters 1.4/57, loc_ai 0.9/49, SEA_AI 0.8/31, Addons 0.7/12,
  battle_interface 0.6/18, ITEMS 0.5/4, Ships 0.4/5, Weather 0.3/19, WorldMap 0.2/7, STORE 0.15/4,
  islands 0.1/3, Controls 0.09/6, encounters 0.04/4, colonies 0.03/2, nations 0.02/2, CANNONS 0.01/2.
- Вход: seadogs.c (49 #include) → Main() → BC_Execute.
- Для запуска модов: DIALOGS содержит локализованные дубли (english/russian) — выбираются по
  языку игры; questbook/lugger пустые.

## 8. Реализация: лексер → препроцессор → парсер (Ч2–Ч5)

`crates/csp-vm` (0 warnings, clippy pedantic).

| Часть | Состояние | Файлы | Тесты |
|---|---|---|---|
| Ч2 лексер | ✅ 2026-12-22 | `src/lexer.rs` | 18 unit (lexer+preproc) + 1 интеграционный |
| Ч3 препроцессор | ✅ 2026-12-22 | `src/preproc.rs` | (входит в 18) |
| Ч4 выражения | ✅ 2026-12-23 | `src/ast.rs`, `src/parser.rs` | 29 (`tests/parser_test.rs`) |
| Ч5 инструкции | ✅ 2026-12-30: **1407/1407** файлов корпуса (1389 `.c` + 18 `.h`) парсятся | `src/parser.rs`, `src/lexer.rs`, `src/ast.rs` | 28 (`tests/instruction_parser_test.rs`) + 29 (`tests/parser_test.rs`) + корпусной `tests/parse_all_test.rs` (ignored, прогон вручную: 1389/1389, 0.92 с) |

**Тесты csp-vm: 99 зелёных** (`cargo test --release -p csp-vm`): lib 18, `instruction_parser_test` 28,
`parser_test` 29, `ch6_vm_exec` 9 (+ 2 ignored), `ch6_smoke` 8, `codegen_interp_test` 4, прочие 3 (+ 1 ignored: `parse_all_test`).

**Корпусная диагностика Ч5.1** (`parse_all_test`, E:\Games\Corsairs Ship Pack\Program):
1389 файлов → **16 ok / 1373 fail**, 0 warnings. Топ-классы инцидентов:
`ожидался Semi, получен Eq` ×504 (Achievements.c), `unexpected Define` ×132 (Arena.c),
`ожидался идентификатор` ×42 (Cannons.c), `No matching ')'` ×41 (GenerateQuests.c).

**Врата Ч2 (интеграционный `lex_all_test.rs`):** все **1389** `.c` из `E:\Games\Corsairs
Ship Pack\Program` → 5 545 807 токенов, 0 Invalid.

**Ч5 — сделано:** токен `Tok::Declaration` для `#declaration`, `Token.directive_name:
Option<String>` (вместо `HashDirective(String)`), разбор программы/блоков, объявления
`func`/`var`, `extern`/`native` сигнатуры, `#event_handler`.

**Воспроизведено ограничение Storm one-to-one** (`expected '('`, `expected ';'`,
`expected declaration/statement`) — парсер ведёт себя как референс, не «чище» его.

**Ч5.2 сделано 2026-12-25:** `Stmt::Assign { target, value }` — присваивание как
инструкция (движок после выражения-инструкции видит OP_EQUAL → SET/SET_STRING по форме
target; валидация lvalue отложена на кодогенерацию); `func`/`var` убраны из
зарезервированных слов лексера — стали контекстными, парсер решает через typed-head
дисамBIGуацию.

**План Ч5.3+:** Ч5.3 VM-фрейм (locals, стек, аргументы — первый исполняемый код) →
Ч6: `FuncTab`/`VarTab` (тип-резолв, `check_type`), снятие `#[ignore]` с `parse_all_test`
→ 1389/1389 (врата Фазы 2) → Ч7: IR + кодоген.

**Достигнуто 2026-12-30:** врата 1407/1407 закрыты. Последние классы инцидентов:
присваивание в скобках условия (`if (a = b)` — `parse_condition` разбирает `=` как
присваивание, как делает Storm; регрессионные тесты `paren_assign_*`), незакрытый блок
функции на `EndOfProgramm` (Storm-расширение: `parse_block`/`parse_function_body`
закрывают блок при встрече конца программы; тест `unclosed_function_body_at_eof`).
До этого в этой же сессии: array-size как произвольное выражение (`array: Option<Box<Expr>>`),
comma-выражения в init `for` (`Expr::Seq`), switch-`else` как default-ветка (`Stmt::Default`,
исполняется в `vm.rs`), member-доступ к ключевым словам через `.` (`parse_primary`:
`Tok::If/Else/…` после точки — поле).

## Выводы для csp-vm

1. Язык проще C: нет hex/char/escape/unsigned-суффиксов; регистронезависимые keywords;
   нет условной компиляции. Лексер + парсер напируются с нуля за Фазу 2 без сюрпризов.
2. «Байткод» движка — токен-поток, не опкоды. Наш Д2-выбор (свой байткод) подтверждён:
   1:1 с токен-потоком не нужен; семантически-совместимый стек-байткод будет быстрее и чище.
3. Динамические атрибуты (aref/CheckAttribute/makearef) — центральная абстракция игры
   (12k+ CheckAttribute). Маппинг на ноды Godot (D4) — ключевая интеграция.
4. Точка входа Main() + #event_handler — полная модель запуска модов известна.
5. `[script] codefiles=1` в engine.ini даёт .b дампы токен-потоков — готовый корпус для
   дифференциальных тестов (Фаза 5 / P5.1).