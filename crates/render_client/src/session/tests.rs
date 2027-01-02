use super::*;
use std::path::PathBuf;
use std::time::Duration;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn module_ui_action_reaches_module_command() {
    let mut session = EngineSession::load_from_project_dir(&workspace_root())
        .expect("workspace project.toml should load");
    session.world.core.day = 31;
    session.world.core.country_treasuries[1] = core_sim::Fixed64::from_int(100);
    let read = core_sim::sdk::WorldRead::from_core(&session.world.core);
    let panels = session
        .world
        .modules
        .export_all_panels(core_sim::CountryId(session.player_country_id), &read);
    let panel = panels
        .iter()
        .find(|panel| panel.slug == "war_exhaustion")
        .expect("war panel");
    let cmd = panel
        .items
        .iter()
        .find_map(|item| match item {
            core_sim::sdk::UiModuleItem::Button { cmd, .. } => Some(*cmd),
            _ => None,
        })
        .expect("propaganda button");
    let before = session.world.country_treasuries[session.player_country_id as usize];
    let (_, _) = session.apply_game_ui_actions(vec![game_ui::UiAction::ModuleCmd(cmd)]);
    let after = session.world.country_treasuries[session.player_country_id as usize];
    assert!(after <= before);
}

#[test]
fn army_menu_action_recruits_at_its_rally_point_and_focuses_the_army() {
    let mut session = EngineSession::load_from_project_dir(&workspace_root())
        .expect("workspace project.toml should load cleanly");
    let player_id = session.player_country_id;
    let mut snap = session.game_ui_snapshot().clone();
    let rally = snap
        .provinces
        .iter()
        .find(|province| {
            province.owner == player_id
                && province
                    .fort
                    .as_ref()
                    .is_none_or(|fort| fort.occupier_id.is_none())
        })
        .expect("player should have an available rally province")
        .clone();
    let unit = snap
        .unit_types
        .iter()
        .find(|unit| unit.valid)
        .expect("catalog should contain a valid recruitable unit")
        .clone();
    let balance = unit.cost_raw.saturating_add(core_sim::Fixed64::SCALE * 10);
    session.world.country_treasuries[player_id as usize] = core_sim::Fixed64::from_raw(balance);
    session.selected_province = Some(rally.id);
    snap = session.game_ui_snapshot().clone();
    snap.treasury_raw = balance;
    let dense_rally = session
        .map
        .index_of_id(rally.id)
        .expect("rally province must have a map index") as u32;
    let previous_armies = session.world.military.armies.len();

    let docs = session.load_gui_documents().expect("game/gui must parse");
    let mut engine = game_ui::GameUiEngine::new(docs, &[]);
    let _ = engine.update_and_draw(1280, 720, 1.0, &snap, 0.016);
    let army_count_before_open = session.world.military.armies.len();
    let open_menu = engine
        .input
        .hit_regions
        .iter()
        .find(|region| region.id == "cmd:open_army_menu")
        .expect("province card should have an army-menu button");
    engine.input.cursor_x = open_menu.rect.x + open_menu.rect.w * 0.5;
    engine.input.cursor_y = open_menu.rect.y + open_menu.rect.h * 0.5;
    engine.input.mouse_just_pressed = true;
    let (_, actions) = engine.update_and_draw(1280, 720, 1.0, &snap, 0.016);
    assert!(actions.is_empty(), "province-card navigation is UI-only");
    assert!(engine.is_army_menu_open());
    assert_eq!(engine.rally_province_id, Some(u32::from(rally.id)));
    assert_eq!(session.world.military.armies.len(), army_count_before_open);

    let form = engine
        .input
        .hit_regions
        .iter()
        .find(|region| region.id == format!("army_form_{}", unit.id))
        .expect("army menu should render the unit formation button");
    assert!(matches!(
        form.action,
        Some(game_ui::UiAction::RecruitArmy {
            province_id,
            unit_type_id,
            count: 1,
        }) if province_id == u32::from(rally.id) && unit_type_id == unit.id
    ));

    engine.input.cursor_x = form.rect.x + form.rect.w * 0.5;
    engine.input.cursor_y = form.rect.y + form.rect.h * 0.5;
    engine.input.mouse_just_pressed = true;
    let (_, actions) = engine.update_and_draw(1280, 720, 1.0, &snap, 0.016);
    session.apply_game_ui_actions(actions);
    assert_eq!(session.world.military.armies.len(), previous_armies + 1);
    let (&army_id, army) = session
        .world
        .military
        .armies
        .iter()
        .next_back()
        .expect("recruitment should create an army");
    assert_eq!(army.location, dense_rally);

    let (focus, _) = session.apply_game_ui_actions(vec![game_ui::UiAction::FocusArmy {
        army_id: army_id.0,
        x: 12.5,
        z: 31.0,
    }]);
    assert_eq!(focus, Some((12.5, 31.0)));
    assert_eq!(session.selected_army, Some(army_id.0));
}

#[test]
fn engine_session_loads_mirror_basin_map() {
    let root = workspace_root();
    let session = EngineSession::load_from_project_dir(&root)
        .expect("workspace project.toml and map/mirror_basin should load cleanly");

    assert!(!session.diagnostics.has_errors());
    assert_eq!(session.project_name, "4X Sandbox");
    assert_eq!(session.map.width, 1024);
    assert_eq!(session.map.height, 512);
    assert!(session.map.definitions.len() >= 100);
    assert_eq!(
        session.world.graph.province_count(),
        session.map.definitions.len()
    );
    assert!(session.map.sea_province_count() > 0);
    assert!(session.map.land_province_count() > 0);
    let bridges_count = session
        .map
        .definitions
        .iter()
        .filter(|d| !d.is_sea && d.owner_id == 2)
        .count();
    assert!(
        bridges_count >= 6,
        "Union of Seven Bridges (owner_id=2) should hold >= 6 provinces, got {bridges_count}"
    );
    assert_ne!(session.checksums.simulation, 0);
    assert!(session.paused);
    assert_eq!(session.speed, 1);
}

#[test]
fn engine_session_controls_and_land_owner_cycle() {
    let root = workspace_root();
    let mut session = EngineSession::load_from_project_dir(&root)
        .expect("workspace project.toml should load cleanly");

    session.province_dirty = false;
    session.toggle_pause();
    assert!(!session.paused);

    session.set_speed(99);
    assert_eq!(session.speed, 5);
    session.set_speed(0);
    assert_eq!(session.speed, 1);

    session.step_one_day();
    assert_eq!(session.world.day, 1);
    assert!(session.province_dirty);

    // Find a land province and cycle its owner.
    let land_def = session
        .map
        .definitions
        .iter()
        .find(|d| !d.is_sea)
        .expect("map should have land provinces");
    let land_id = land_def.id;
    let land_idx = session.map.index_of_id(land_id).expect("valid index");

    session.province_dirty = false;
    session.borders_dirty = false;
    session.selected_province = Some(land_id);
    let before = session.world.owners[land_idx];
    session.cycle_selected_owner();
    let after = session.world.owners[land_idx];
    assert_ne!(before, after);
    assert!((1..=5).contains(&after));
    assert!(session.province_dirty);
    assert!(session.borders_dirty);

    // Sea province must remain untouched.
    let sea_def = session
        .map
        .definitions
        .iter()
        .find(|d| d.is_sea)
        .expect("map should have sea provinces");
    let sea_id = sea_def.id;
    let sea_idx = session.map.index_of_id(sea_id).expect("valid index");
    session.province_dirty = false;
    session.borders_dirty = false;
    session.selected_province = Some(sea_id);
    session.cycle_selected_owner();
    assert_eq!(session.world.owners[sea_idx], 0);
    assert!(!session.province_dirty);
    assert!(!session.borders_dirty);
}

#[test]
fn army_spline_animation_samples_at_visual_progress() {
    use core_sim::{Army, CountryId, Fixed64, Regiment};
    use vfs_parser::LoadedMap;
    let map = LoadedMap {
        width: 8,
        height: 8,
        sea_level: 16_000,
        province_ids: vec![1; 64],
        heights: vec![20_000; 64],
        biomes: vec![1; 64],
        definitions: Vec::new(),
        adjacency_edges: Vec::new(),
    };
    let army = Army {
        owner: CountryId(1),
        location: 0,
        regiments: vec![Regiment {
            unit_type: core_sim::UnitTypeId(0),
            manpower: Fixed64::from_int(1),
            morale: Fixed64::ONE,
        }],
        path: vec![1, 2],
        move_progress: Fixed64::from_raw(5_000),
        supply_days: Fixed64::from_int(5),
        in_combat: None,
        retreating_to: None,
        entered_from: None,
    };
    let centers = [(1.0, 1.0), (4.0, 4.0), (7.0, 7.0)];
    for curve_t in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let point = crate::army_arrows::sample_army_path_pos(
            &map,
            &map.heights,
            &centers,
            &army,
            0.5,
            curve_t,
        )
        .expect("sample");
        let expected_y = crate::height::sample_visual_height_y(
            &map.heights,
            map.width,
            map.height,
            map.sea_level,
            point.x,
            point.z,
        ) + 0.85;
        assert!((point.y - expected_y).abs() < 1e-3);
    }
}

#[test]
fn army_arrow_mesh_is_finite_and_nonempty() {
    use core_sim::{Army, ArmyId, CountryId, Fixed64, Regiment};
    use vfs_parser::LoadedMap;
    let map = LoadedMap {
        width: 8,
        height: 8,
        sea_level: 16_000,
        province_ids: vec![1; 64],
        heights: vec![20_000; 64],
        biomes: vec![1; 64],
        definitions: Vec::new(),
        adjacency_edges: Vec::new(),
    };
    let mut armies = std::collections::BTreeMap::new();
    armies.insert(
        ArmyId(1),
        Army {
            owner: CountryId(1),
            location: 0,
            regiments: vec![Regiment {
                unit_type: core_sim::UnitTypeId(0),
                manpower: Fixed64::from_int(1),
                morale: Fixed64::ONE,
            }],
            path: vec![1, 2],
            move_progress: Fixed64::from_raw(5_000),
            supply_days: Fixed64::from_int(5),
            in_combat: None,
            retreating_to: None,
            entered_from: None,
        },
    );
    let mesh = crate::army_arrows::build_army_arrow_mesh(
        &map,
        &map.heights,
        &[(1.0, 1.0), (4.0, 4.0), (7.0, 7.0)],
        &armies,
        Some(ArmyId(1)),
        &std::collections::BTreeMap::from([(ArmyId(1), 0.5)]),
    );
    assert!(!mesh.is_empty());
    assert!(
        mesh.iter()
            .all(|v| v.pos.iter().all(|n| n.is_finite()) && v.color.iter().all(|n| n.is_finite()))
    );
}

#[test]
fn engine_session_rejects_missing_project_dir() {
    let missing = workspace_root().join("nonexistent_project_dir_for_test");
    let err = match EngineSession::load_from_project_dir(&missing) {
        Ok(_) => panic!("missing project directory must fail"),
        Err(rep) => rep,
    };
    assert!(err.has_errors());
}

#[test]
fn pool_council_situation_and_event_reach_game_ui_snapshot() {
    let root = workspace_root();
    let mut session = EngineSession::load_from_project_dir(&root)
        .expect("workspace project.toml should load cleanly");
    session.player_country_id = 1;

    let snap = session.game_ui_snapshot().clone();
    assert!(
        !snap.pools.is_empty(),
        "Pool «Резерв векселей» must reach UiSnapshot"
    );
    assert_eq!(snap.pools[0].name_ru, "Резерв векселей");
    assert_eq!(snap.pools[0].monthly_income_raw, 25_000);
    assert_eq!(snap.pools[0].value_raw, 180_000);
    assert!(!snap.pools[0].actions.is_empty());
    assert_eq!(snap.pools[0].actions[0].label_ru, "Учесть векселя");

    assert!(
        !snap.councils.is_empty(),
        "Council «Коллегия шлюзов» must reach UiSnapshot"
    );
    assert_eq!(snap.councils[0].name_ru, "Коллегия шлюзов");
    assert_eq!(snap.councils[0].seats.len(), 4);

    assert!(
        !snap.situations.is_empty(),
        "Situation «Огонь и сажа» must reach UiSnapshot"
    );
    let sit = &snap.situations[0];
    assert_eq!(sit.name_ru, "Огонь и сажа");
    assert!(sit.active);
    assert_eq!(sit.phases.len(), 3);
    assert_eq!(sit.drift_raw, 120_000);

    // Дрейф +12/мес приводит к входу во 2-ю фазу и постановке события soot_crisis.1.
    let soot_rule = session
        .catalog
        .mechanic_index
        .get("mech_soot_crisis")
        .copied()
        .expect("soot crisis mechanic");
    let mut months = 0;
    while session.world.mechanics.pending_events.is_empty() && months < 12 {
        for _ in 0..30 {
            session.world.step_day();
        }
        months += 1;
    }
    assert!(
        !session.world.mechanics.pending_events.is_empty(),
        "soot crisis must enqueue an event within 12 months"
    );
    assert!(
        session
            .world
            .mechanics
            .situations
            .iter()
            .any(|s| { s.mechanic_id.0 == soot_rule && s.active_phase_idx == Some(1) })
    );

    // Событие обязано попасть в снимок как модальное окно с вариантами ответа.
    let snap = session.game_ui_snapshot().clone();
    let ev = snap
        .pending_event
        .as_ref()
        .expect("pending event must surface in UiSnapshot");
    assert_eq!(ev.title_ru, "Дым над шлюзами");
    assert_eq!(ev.options.len(), 2);
    assert_eq!(ev.options[0].label_ru, "Заплатить гильдии");

    // Эффекты варианта обязаны быть локализованы (никаких сырых id механик).
    let texts: Vec<&str> = ev.options[0]
        .effects
        .iter()
        .map(|e| e.text_ru.as_str())
        .collect();
    assert!(
        texts.iter().any(|t| t.contains("Казна")),
        "option 0 must show treasury change, got {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("Коллегия шлюзов")),
        "council name must be localized, got {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("Гильдия сажи")),
        "seat name must be localized, got {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.contains("mech_sluice_council")),
        "raw mechanic id must not leak into UI, got {texts:?}"
    );

    // У действия «Созвать коллегию» меняется только лояльность (влияние 0) —
    // нулевая дельта обязана быть скрыта.
    let council = snap
        .councils
        .iter()
        .find(|c| c.name_ru == "Коллегия шлюзов")
        .expect("council must be in snapshot");
    let convene = council
        .actions
        .iter()
        .find(|a| a.label_ru == "Созвать коллегию")
        .expect("convene action must be present");
    let convene_texts: Vec<&str> = convene.effects.iter().map(|e| e.text_ru.as_str()).collect();
    assert!(
        convene_texts.iter().any(|t| t.contains("лояльность")),
        "loyalty delta must be shown, got {convene_texts:?}"
    );
    assert!(
        !convene_texts.iter().any(|t| t.contains("влияние")),
        "zero influence delta must be hidden, got {convene_texts:?}"
    );

    // Выбор варианта разрешает событие через Command::ResolveEvent и очищает очередь.
    let treasury_before = session.world.country_treasuries[1].raw();
    let event_id = ev.event_id;
    let (_, _) = session.apply_game_ui_actions(vec![game_ui::UiAction::ResolveEvent {
        country_id: 1,
        event_id,
        option_idx: 0,
    }]);
    assert!(
        session
            .world
            .mechanics
            .pending_events
            .iter()
            .all(|pe| pe.country_id != 1 || pe.event_id.0 != event_id),
        "resolved event must leave country 1's pending queue"
    );
    assert_eq!(
        session.world.country_treasuries[1].raw(),
        treasury_before - 250_000,
        "option 0 must sink 25 treasury via EconLedger"
    );
    assert_eq!(session.world.ledger.last_mismatch, None);
    let snap = session.game_ui_snapshot().clone();
    assert!(
        snap.pending_event.is_none(),
        "modal must close after choice"
    );
}

/// Реальная модалка события с настоящими `.gui`-документами обязана влезать в 1280x720
/// и рисоваться поверх карты отдельным батчем с крупным текстом.
#[test]
fn real_event_modal_renders_within_1280x720() {
    let root = workspace_root();
    let mut session = EngineSession::load_from_project_dir(&root)
        .expect("workspace project.toml should load cleanly");
    session.player_country_id = 1;

    // Доводим кризис до фазы, ставящей событие soot_crisis.1.
    let mut months = 0;
    while session.world.mechanics.pending_events.is_empty() && months < 12 {
        for _ in 0..30 {
            session.world.step_day();
        }
        months += 1;
    }
    assert!(
        !session.world.mechanics.pending_events.is_empty(),
        "soot crisis must enqueue an event"
    );

    let docs = session.load_gui_documents().expect("game/gui must parse");
    let snap = session.game_ui_snapshot().clone();
    let ev = snap
        .pending_event
        .as_ref()
        .expect("pending event must be present");

    let mut engine = game_ui::GameUiEngine::new(docs, &[]);
    engine.active_tab = Some(game_ui::UiDrawerTab::Mechanics);
    engine.drawer_anim_t = 1.0;

    let (w, h) = (1280u32, 720u32);
    let bounds = engine.compute_bounds(w, h, 1.0, &snap);
    let modal = bounds.event_modal.expect("event modal geometry must exist");

    // Модалка влезает в окно и достаточно широка под крупный текст.
    assert!(
        modal.x >= 0.0 && modal.y >= 0.0,
        "modal must start on-screen"
    );
    assert!(
        modal.x + modal.w <= w as f32 + 0.5 && modal.y + modal.h <= h as f32 + 0.5,
        "modal must fit 1280x720, got {modal:?}"
    );
    assert!(modal.w >= 300.0, "modal too narrow: {}", modal.w);

    // Полный кадр: модалка обязана быть отдельным последним батчем с текстом вариантов.
    let (draw_list, actions) = engine.update_and_draw(w, h, 1.0, &snap, 0.016);
    assert!(actions.is_empty(), "no action before any click");
    assert!(!draw_list.batches.is_empty(), "draw list must not be empty");

    // Кнопки вариантов зарегистрированы и лежат внутри модалки.
    for oi in 0..ev.options.len() {
        let btn = engine
            .input
            .hit_regions
            .iter()
            .find(|r| r.id == format!("event_option_{oi}"))
            .unwrap_or_else(|| panic!("option {oi} button must be registered"));
        assert!(
            btn.rect.x >= modal.x - 1.0
                && btn.rect.y >= modal.y - 1.0
                && btn.rect.x + btn.rect.w <= modal.x + modal.w + 1.0,
            "option {oi} must lie inside the modal: {:?} vs {modal:?}",
            btn.rect
        );
    }

    // Карточки: каждая следующая начинается строго ниже предыдущей, без наложения.
    let cards = &bounds.event_modal_options;
    assert_eq!(
        cards.len(),
        ev.options.len(),
        "every option must get its own card geometry"
    );
    for i in 1..cards.len() {
        let prev = cards[i - 1].card;
        let cur = cards[i].card;
        assert!(
            cur.y >= prev.y + prev.h - 0.5,
            "card {i} must start below card {}: {:?} vs {:?}",
            i - 1,
            cur,
            prev
        );
    }

    // Внутри каждой карточки: подпись и все строки последствий лежат в её границах
    // с непустым отступом снизу, а эффектов ровно столько, сколько строк.
    for (i, (card, opt)) in cards.iter().zip(ev.options.iter()).enumerate() {
        assert!(
            card.card.y + card.card.h <= modal.y + modal.h + 0.5,
            "card {i} must fit inside the modal: {:?} vs {modal:?}",
            card.card
        );
        assert_eq!(
            card.effects.len(),
            opt.effects.len().max(1),
            "card {i} must have one text rect per effect line"
        );
        assert!(
            card.label.y >= card.card.y && card.label.y + card.label.h <= card.card.y + card.card.h,
            "card {i} label must lie inside the card"
        );
        let last = card
            .effects
            .last()
            .copied()
            .expect("card must have at least one effect line rect");
        let bottom_margin = card.card.y + card.card.h - (last.y + last.h);
        assert!(
            bottom_margin > 0.5,
            "card {i}: last effect line must keep a bottom margin, got {bottom_margin} (line {last:?}, card {:?})",
            card.card
        );
        for (li, line) in card.effects.iter().enumerate() {
            assert!(
                line.y >= card.card.y && line.y + line.h <= card.card.y + card.card.h,
                "card {i} effect line {li} must lie strictly inside the card: {line:?} vs {:?}",
                card.card
            );
            assert!(
                line.x >= card.card.x && line.x + line.w <= card.card.x + card.card.w + 0.5,
                "card {i} effect line {li} must not overflow the card horizontally: {line:?}"
            );
        }
    }

    // Внизу окна не должно оставаться лишней пустоты: последняя карточка почти
    // упирается в нижнюю внутреннюю кромку (отступ не больше одного padding).
    if let Some(last) = cards.last() {
        let leftover = (modal.y + modal.h) - (last.card.y + last.card.h);
        assert!(
            leftover <= 40.0,
            "modal has too much empty space below the last card: {leftover}px"
        );
    }
}

#[test]
fn border_mesh_builds_cleanly_for_mirror_basin_1024x512() {
    let root = workspace_root();
    let session = EngineSession::load_from_project_dir(&root)
        .expect("workspace project.toml and map/mirror_basin should load cleanly");
    let sea_y = crate::height::sea_level_y(session.map.sea_level);
    let opts = crate::borders::BorderMeshOptions::for_map(session.map.sea_level, sea_y);
    let mesh = crate::borders::build_border_mesh_for_map(&session.map, &session.world.owners, opts);
    let props = crate::map_props::generate_map_props(&session.map);
    println!(
        "border_mesh stats: polylines={} raw_pts={} simp_pts={} total_seg={} (frontier={}, inner={}, coast={}) vertices={} triangles={}",
        mesh.polyline_count,
        mesh.raw_point_count,
        mesh.simplified_point_count,
        mesh.segment_count,
        mesh.frontier_segments,
        mesh.inner_segments,
        mesh.coast_segments,
        mesh.vertices.len(),
        mesh.indices.len() / 3
    );
    println!(
        "map_props stats: spruces={} pines={} deciduous={} boulders={} markers={}",
        props.spruces.len(),
        props.pines.len(),
        props.deciduous.len(),
        props.boulders.len(),
        props.markers.len()
    );
    assert!(mesh.polyline_count > 10);
    assert!(mesh.simplified_point_count < mesh.raw_point_count);
    for m in &props.markers {
        let pid = session
            .map
            .province_id_at(m.pos_scale[0].floor() as u32, m.pos_scale[2].floor() as u32);
        let def = pid
            .and_then(|id| session.map.definition_of_id(id))
            .expect("marker must sit on valid province");
        assert!(!def.is_sea, "marker must never fall into sea");
    }
    assert!(mesh.segment_count > 500);
    assert_eq!(mesh.indices.len() % 3, 0);
    assert!(
        mesh.vertices
            .iter()
            .all(|v| { v.pos[0].is_finite() && v.pos[1].is_finite() && v.pos[2].is_finite() })
    );
}

#[test]
fn client_time_settings_defaults_load_and_apply_live() {
    let root = workspace_root();
    let mut session = EngineSession::load_from_project_dir(&root)
        .expect("workspace project.toml should load cleanly");

    // Загрузка всегда даёт валидные значения; предупреждение допустимо только
    // при реально битом файле, а дефолты обязаны быть в безопасных диапазонах.
    assert_eq!(session.client_time, session.client_time.sanitized());
    if !session.time_settings_path().exists() {
        assert!(
            session.time_settings_status.is_none(),
            "отсутствие файла не должно давать предупреждение: {:?}",
            session.time_settings_status
        );
        assert_eq!(
            session.client_time,
            vfs_parser::ClientTimeSettings::default()
        );
    }

    let custom = vfs_parser::ClientTimeSettings {
        days_per_second: [1.0, 2.0, 4.0, 8.0, 16.0],
        max_dt_sec: 0.2,
        max_steps_per_frame: 7,
        day_night_mode: vfs_parser::DayNightMode::SimDay,
        sim_days_per_cycle: 5.0,
        max_visual_cycles_per_sec: 3.0,
        fixed_time_of_day: 6.0,
    };
    session.apply_client_time_settings(custom);
    assert_eq!(session.client_time, custom);
    assert!(session.day_night_enabled, "живой режим включает цикл");

    // `Fixed` в настройках должен реально двигать свет ползунком времени.
    let fixed = vfs_parser::ClientTimeSettings {
        day_night_mode: vfs_parser::DayNightMode::Fixed,
        fixed_time_of_day: 21.5,
        ..custom
    };
    session.apply_client_time_settings(fixed);
    assert!(!session.day_night_enabled, "Fixed не крутит цикл");
    assert!(
        (session.time_of_day_hours - 21.5).abs() < 1e-4,
        "ручное время суток должно применяться, получено {}",
        session.time_of_day_hours
    );
}

#[test]
fn hud_calendar_and_lighting_cross_midnight_together() {
    let mut session = EngineSession::load_from_project_dir(&workspace_root()).unwrap();
    session.toggle_pause();
    session.set_speed(5);
    let day = session.world.day;
    let mut previous = session.game_ui_snapshot().sim_minute;
    for _ in 0..400 {
        session.advance_simulation(Duration::from_millis(20));
        let minute = session.game_ui_snapshot().sim_minute;
        let light = session.time_of_day_hours * 60.0;
        assert!((light - minute as f32).abs() < 1.01);
        if minute < previous {
            assert_eq!(session.world.day, day + 1);
            return;
        }
        assert_eq!(session.world.day, day);
        previous = minute;
    }
    panic!("calendar did not cross midnight");
}

#[test]
fn speed_change_and_pause_do_not_accumulate_backlog() {
    let root = workspace_root();
    let mut session = EngineSession::load_from_project_dir(&root)
        .expect("workspace project.toml should load cleanly");

    session.toggle_pause();
    assert!(!session.paused);
    session.set_speed(5);
    assert_eq!(session.speed, 5);

    // Аккумулятор после смены скорости не превышает шаг новой скорости.
    let step = crate::time_clock::step_duration(&session.client_time, 5);
    assert!(
        session.accumulator <= step,
        "backlog {:?} must not exceed step {:?}",
        session.accumulator,
        step
    );

    session.toggle_pause();
    assert!(session.paused);
    assert!((session.day_fraction() - 10.5 / 24.0).abs() < 1e-5);
    // На паузе время суток стоит.
    let before = session.time_of_day_hours;
    session.update_simulation();
    assert_eq!(session.time_of_day_hours, before);
}

#[test]
fn manual_time_preset_switches_to_fixed_and_shares_one_source() {
    let root = workspace_root();
    let mut session = EngineSession::load_from_project_dir(&root)
        .expect("workspace project.toml should load cleanly");

    // Пресет света = режим `Fixed`: ползунок и настройки не расходятся.
    session.set_fixed_time_of_day(19.0);
    assert!(!session.day_night_enabled);
    assert_eq!(
        session.client_time.day_night_mode,
        vfs_parser::DayNightMode::Fixed
    );
    assert!((session.client_time.fixed_time_of_day - 19.0).abs() < 1e-4);
    assert!((session.time_of_day_hours - 19.0).abs() < 1e-4);
    assert!((session.day_night_clock.time_of_day_hours() - 19.0).abs() < 1e-4);

    // Значение вне суток нормализуется, а не паникует.
    session.set_fixed_time_of_day(25.5);
    assert!((session.time_of_day_hours - 1.5).abs() < 1e-3);

    // Сброс возвращает дефолты и снова включает цикл.
    session.reset_client_time_settings();
    assert_eq!(
        session.client_time,
        vfs_parser::ClientTimeSettings::default()
    );
    assert!(session.day_night_enabled);
    assert!(session.time_settings_status.is_some());
}
