# Активная задача: Этап 2.2 — Реальный растровый пайплайн карты (`map/mirror_basin`)

**Цель:** Перевести движок с процедурной сетки 100×100 на загрузку реальной растровой карты `map/mirror_basin` через `VfsRoot` (`definitions.toml` + `provinces.png` + `heightmap.png` → `CsrGraph`), добавить плоскость воды и честные попиксельные границы на GPU, зафиксировать нюансы `wgpu 30.0.2` в `crates/render_client/AGENTS.md`.

## Чек-лист
- [x] Создать `crates/render_client/AGENTS.md` и добавить ADR-008 в `docs/DECISIONS.md`.
- [x] `crates/vfs_parser/src/map_data.rs`: `LoadedMap`, `ProvinceDef`, `MapEdge`, `load_map_from_vfs` (строго Zero-Panic, `BTreeMap`/`BTreeSet`, `image` с `png`).
- [x] `crates/core_sim`: `CsrGraph::from_edges` и `WorldState::from_map_data` (без поломки сетки 100×100).
- [x] `crates/sim_observer`: `--gen-starter-map <out_dir>` (`512×256`, `mirror_basin`, 5 держав, Зеркальное Море) + интеграция `load_map_from_vfs` в `--validate`.
- [x] Сгенерировать `game/map/mirror_basin/{definitions.toml, provinces.png, heightmap.png}`.
- [x] `crates/render_client` + `editor_ui`: загрузка реальной карты в `EngineSession`, меш из `heightmap`, плоскость воды, попиксельные границы по `R16Uint` и `owner_id`, адаптация камеры и `O(1)` picking.
- [x] Тесты в `vfs_parser`, `core_sim`, `render_client` + проверка `just verify`, `just validate`, `just validate-mod`, `cargo tree -d -p render_client`, `--no-default-features`, `cargo build -p render_client`, `sim_tick` бенчмарк и GPU smoke-тест.
- [x] Обновить `docs/STATUS.md` и `docs/tasks/active_task.md`.

## Критерии приёмки
1. `core_sim` без `image`, FS, `wgpu`, `f32`/`f64`, `HashMap`/`HashSet`, `.unwrap()`.
2. `vfs_parser` без `wgpu`/`winit`/`egui`, без `HashMap`/`HashSet` и `.unwrap()`.
3. `just verify`, `just validate`, `just validate-mod`, `cargo build -p render_client` зелёные; дублей мажорных версий `wgpu`/`naga`/`winit`/`egui` нет.
4. Бенчмарк `sim_tick` без статистически значимой деградации (Criterion: `p = 0.10 > 0.05`).
