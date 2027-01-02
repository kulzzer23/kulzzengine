<div align="center">

# ⚔️ KulzzEngine

**Детерминированный 4X-стратегический движок на Rust с модульной архитектурой «Micro-Godot v2»**

[![Rust](https://img.shields.io/badge/Rust-stable-000000?style=for-the-badge&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![wgpu](https://img.shields.io/badge/wgpu-30.0.2-2B579A?style=for-the-badge&logo=webgpu&logoColor=white)](https://wgpu.rs/)
[![Math](https://img.shields.io/badge/Math-Fixed64_%7C_i128-B8860B?style=for-the-badge)](#инварианты-симуляции)
[![Releases](https://img.shields.io/github/v/release/OWNER/REPO?style=for-the-badge&label=Release&color=6E4C1E&include_prereleases)](https://github.com/OWNER/REPO/releases)
[![Status](https://img.shields.io/badge/Status-Active_Dev-3B6E4C?style=for-the-badge)](#дорожная-карта)

<!-- Когда появится лицензия, раскомментируй строку ниже:
[![License](https://img.shields.io/github/license/OWNER/REPO?style=for-the-badge)](LICENSE)
-->

[Особенности](#-ключевые-особенности) •
[Releases](#-releases) •
[Архитектура](#-архитектура) •
[Micro-Godot v2](#-модульность-micro-godot-v2) •
[Сборка](#-сборка-и-запуск) •
[Дорожная карта](#-дорожная-карта)

<!-- Когда снимешь красивый кадр 1280×720, раскомментируй:
<br />
<img src="docs/media/preview.png" alt="KulzzEngine Screenshot" width="900" />
-->

</div>

---

## 📖 О проекте

**KulzzEngine** — экспериментальный 4X-стратегический движок, написанный на **Rust** с прицелом на строгий детерминизм, высокую скорость симуляции и простую расширяемость игровых механик. Вместо разрастающегося монолита движок опирается на тонкий контракт модулей (**«Micro-Godot v2»**): новые системы пишутся в изолированном файле и автоматически подключаются к каталогу DSL, UI-вкладке «Модули», редактору и системе сохранений.

---

## 📦 Releases

Готовые сборки движка публикуются в разделе **[GitHub Releases](https://github.com/OWNER/REPO/releases)** — там можно забрать актуальный билд без локальной компиляции Rust.

| Режим | Назначение | Feature-флаг при сборке |
| :--- | :--- | :--- |
| **Player** | Чистый игровой клиент (`UiMode::Player`) без редактора | `--no-default-features` |
| **Editor** | Клиент со встроенным редактором (`editor_ui`) и авто-формами модулей | по умолчанию (`editor`) |

> [!TIP]
> Свежие бинарные сборки и список изменений конкретного выпуска всегда смотри на странице **[Latest Release](https://github.com/OWNER/REPO/releases/latest)**. Для корректного запуска держи исполняемый файл рядом с каталогом данных `game/` (если архив релиза распаковывается отдельно).

---

## ✨ Ключевые особенности

### 🧮 Инварианты симуляции
- **Чистое ядро `core_sim`:** ноль зависимостей от GPU, окна, сети и файловой системы.
- **Строгий детерминизм:** вся математика на `Fixed64` с промежуточными вычислениями в `i128` — без `f32`/`f64`, `HashMap`/`HashSet`, случайных сидов вне ядра и хардкода тегов стран.
- **Zero-Panic:** запрет `.unwrap()`, `.expect()` и `panic!()` вне тестов.
- **Прозрачная экономика:** любые изменения казны проходят строго через `EconLedger` (для модулей — `ReasonCode::ModuleEffect`).
- **Контроль целостности:** по-подсистемные хэши `SubsystemHashes` и по-модульный `ModuleHost::combined_hash()`.

### 🪖 Военное ядро
- Типы юнитов, тактики, армии и форты.
- Поиск пути **`HPA*` / `A*`** с учётом зон контроля (**ZoC**).
- Линии снабжения на базе **Flow-Field**.
- **3-фазные сухопутные бои**, механика осад и автотесты детерминизма (`military_tests.rs`).

### 🧩 Модульность «Micro-Godot v2»
- `WorldState` разделён на `WorldCore` (экономика, попы, механики, армия, очередь сигналов) и `ModuleHost`.
- Единый фасад **`crates/core_sim/src/sdk.rs`**: команды `ModuleCmd`, шина сигналов `GameSignal`, `ModifierSink`, схема конфигов `FieldSpec`, авто-панели `UiModulePanel` и логические объекты карты `ModuleMapObject`.
- Бинарные сейв-чанки по модулям (little-endian, magic `0x4d4f_4453`): неизвестные или устаревшие чанки сохраняются как «спящий груз» (`opaque_chunks`) с исходным `saved_id` и не теряются при пересохранении.
- Первый живой модуль: **`war_exhaustion`** (усталость от войны, мирный спад, прирост от боёв/захватов, действие «Военная пропаганда» через `EconLedger` и конфиг `game/common/modules/war_exhaustion.dsl`).

### 🎨 Рендер и UI
- **Изолированный `game_ui`:** 0 зависимостей от `resvg`, `wgpu`, `winit`, `egui*` и `notify`.
- Раскладка на **`taffy 0.17.0`**, текст через **`cosmic-text 0.19.0`**, SVG-иконки через **`resvg 0.51.0`**.
- Автоматическая вкладка **«Модули»** в фолианте (`layout/modules_tab.rs`), рисующая любую `UiModulePanel` в сланцево-бронзовой стилистике движка.
- **`editor_ui`:** авто-генерация форм редактирования параметров модулей по `FieldSpec` (сейчас — правки в памяти).

---

## 🏗 Архитектура

```mermaid
flowchart LR
    VFS["vfs_parser<br/>VFS • DSL • catalog/ • common/modules/"]
    CORE["core_sim<br/>Fixed64 • WorldCore • ModuleHost • sdk.rs"]
    UI["game_ui<br/>taffy • cosmic-text • layout/"]
    CLIENT["render_client<br/>wgpu • session/ • hot_reload"]
    EDITOR["editor_ui<br/>auto-forms по FieldSpec"]
    OBS["sim_observer<br/>--validate • checksums"]

    VFS -->|"CompiledCatalog / sim_bridge"| CORE
    CORE -->|"UiModulePanel / WorldRead"| CLIENT
    UI -->|"раскладка кадра"| CLIENT
    CLIENT -->|"UiAction::ModuleCmd → Command::Module"| CORE
    CLIENT -.->|"feature = editor"| EDITOR
    VFS --> OBS
    CORE --> OBS
```

| Крейт | Роль |
| :--- | :--- |
| `crates/core_sim` | Детерминированное ядро симуляции, военная система, `sdk.rs`, `ModuleHost`, модули и контрактные тесты |
| `crates/vfs_parser` | Виртуальная ФС, слои модов, компилятор каталога (`catalog/`), универсальный парсер `common/modules/<slug>.dsl`, `sim_bridge.rs` |
| `crates/game_ui` | Движок вёрстки и HUD (`layout/`: топ-бар, фолиант, карточка провинции, модалки, вкладка «Модули», оверлеи, тултипы) |
| `crates/render_client` | Клиент на `wgpu`, жизненный цикл сессии (`session/`), проброс `ModuleCmd`, Hot-Reload, режимы `Player` / `Editor` |
| `crates/editor_ui` | Встроенный редактор (под флагом `editor`) с авто-формами по `FieldSpec` |
| `crates/sim_observer` | Консольный валидатор: проверяет каталог, модули (`validate_all`) и выводит контрольные суммы |

---

## 🔌 Модульность «Micro-Godot v2»

Чтобы добавить новую игровую систему, обычно достаточно **3 шагов** — без правок `vfs_parser`, `game_ui`, `render_client`, `editor_ui` и `sim_observer`:

1. **Сгенерируй заготовку модуля:**
   ```bash
   python tools/new_module.py my_feature
   ```
2. **Подключи модуль** в `crates/core_sim/src/modules/mod.rs` (`register_all_modules`) и реализуй `SimModule` по контракту из [`docs/MODULE_CONTRACT.md`](docs/MODULE_CONTRACT.md) и шаблона `crates/core_sim/src/modules/_template.rs`.
3. **Запусти контрактные тесты:**
   ```bash
   cargo test -p core_sim --test module_contract_tests
   ```

<details>
<summary><b>⚙️ Подробнее о контракте, слотах модификаторов и сейвах</b></summary>

- **Межмодульное общение:** взаимные импорты модулей запрещены — связь идёт только через `GameSignal` (FIFO-очередь с бюджетом 128 сигналов за проход), `ModifierSink` и `dynamic_vars`.
- **Порядок выполнения:** топологическая сортировка Кана по `(depends_on, priority, slug)` с детектом циклов, неизвестных зависимостей и коллизий `ModuleId` (FNV-1a 32-bit).
- **`ModifierSlot`:** сейчас в расчётах активен `StabilityDrift`; слоты `TaxEfficiency`, `PopGrowth`, `LevyRatio`, `ArmyMorale` и `SupplyLimit` зарезервированы под подключение к формулам.
- **Конфиги `.dsl`:** универсальный загрузчик читает `game/common/modules/<slug>.dsl` и валидирует поля (`Bool`, `Int`, `Fixed`, `Text`, `Enum`, границы `min..=max`) без паники.
- **Бинарные сейвы:** `magic = 0x4d4f_4453` (`u32`), `version = 1` (`u16`), `count` (`u16`) + чанки `(slug_len, slug, saved_id, saved_ver, payload_len, payload)`. Неизвестные чанки и чанки с другим `saved_id` сохраняются атомарно в `opaque_chunks`.

</details>

---

## 🛠 Технологический стек

| Компонент | Версия / детали |
| :--- | :--- |
| Графика | `wgpu 30.0.2` |
| Вёрстка UI | `taffy 0.17.0` |
| Текст | `cosmic-text 0.19.0` |
| SVG | `resvg 0.51.0` |
| Хеширование | `xxhash-rust` (`Xxh3`) + FNV-1a 32-bit (`ModuleId`) |
| Сериализация | `serde` + собственный LE-кодек `BinWriter` / `BinReader` |

---

## 🚀 Сборка и запуск

```bash
# Сборка и запуск со встроенным редактором (default features)
cargo run -p render_client --release

# Сборка и проверка чистого игрового клиента (UiMode::Player)
cargo check -p render_client --no-default-features

# Валидация каталога, модулей и расчёт чексумм
cargo run -p sim_observer -- --validate

# Линтер и тесты по всему воркспейсу
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p core_sim
cargo test -p vfs_parser
cargo test -p game_ui
cargo test -p render_client --lib
cargo test -p editor_ui
```

<details>
<summary><b>📊 Актуальный срез чексумм и бенчмарк</b></summary>

Результат `cargo run -p sim_observer -- --validate` (после подключения мостов «Micro-Godot v2»):

```text
catalog_rev=0x600f2bcb3bcf3627
rules_hash=0x630d8bf821964e18
simulation_checksum=0x0b8a2ff9ae804bff
client_assets_checksum=0xd11ca54077eeae1f
```

Бенчмарк симуляции (замер до подключения мостов Шага 2B):
- `sim_3650_days_10k_provinces`: **~213.90 ms** по центру выборки.

</details>

---

## 🗺 Дорожная карта

- [x] Детерминированное ядро `core_sim` (`Fixed64`, `EconLedger`, `SubsystemHashes`)
- [x] Военное ядро (часть 1/2): армии, форты, `HPA*`/`A*` с ZoC, снабжение, 3-фазные бои, осады
- [x] Распил монолитов `catalog.rs`, `layout.rs` и `session.rs` на подмодули
- [x] Архитектура «Micro-Godot v2»: `WorldCore` + `ModuleHost`, `sdk.rs`, `war_exhaustion`, `MODULE_CONTRACT.md`, `tools/new_module.py`
- [x] Универсальные мосты в `vfs_parser`, `game_ui` (вкладка «Модули»), `render_client`, `editor_ui`, `sim_observer`
- [ ] `SceneAnchor`, сглаженные 3D-стрелки марша по рельефу (`army_arrows.wgsl`) и сланцево-бронзовые плашки армий
- [ ] Hot-Reload для `CatalogChanged::MODULES` и запись `.dsl`-правок из `editor_ui`
- [ ] 3D-миниатюры армий и юнитов
- [ ] Система ополчения (в духе EU5) как отдельный модуль поверх `MODULE_CONTRACT.md`
- [ ] Полноценные `.sav`-сейвы и мультиплеер

---

<div align="center">

<sub>Сделано на Rust для фанатов глубоких стратегий • <b>KulzzEngine</b></sub>

</div>
