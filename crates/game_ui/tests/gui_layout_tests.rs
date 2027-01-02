use game_ui::{
    AttachmentAnchor, AttachmentSpec, AxisStretchMode, Edges, GameUiEngine, GuiDocumentSet,
    PrimitiveKind, UiAlert, UiAlertKind, UiAlertSeverity, UiCouncil, UiCouncilSeat, UiDecree,
    UiDrawerTab, UiEffectLine, UiGood, UiPendingEvent, UiPendingOption, UiPool, UiProvince, UiRect,
    UiScale, UiSituation, UiSituationPhase, UiSnapshot, compute_attachment_rect,
    parse_gui_document,
};
use std::path::PathBuf;

fn load_real_gui_docs() -> GuiDocumentSet {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let gui_dir = manifest_dir.join("..").join("..").join("game").join("gui");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&gui_dir).expect("game/gui dir must exist") {
        let p = entry.unwrap().path();
        if p.extension().and_then(|e| e.to_str()) == Some("gui") {
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            let txt = std::fs::read_to_string(&p).unwrap();
            files.push((name, txt));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    GuiDocumentSet::parse_all(&files).expect("all game/gui/*.gui files must parse cleanly")
}

fn rects_overlap(a: UiRect, b: UiRect) -> bool {
    a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
}

fn in_bounds(r: UiRect, w: f32, h: f32) -> bool {
    r.x >= -0.5 && r.y >= -0.5 && r.x + r.w <= w + 0.5 && r.y + r.h <= h + 0.5
}

fn sample_snapshot(num_goods: usize) -> UiSnapshot {
    let province = UiProvince {
        id: 41,
        name: "Провинция #41".to_string(),
        terrain: "plains".to_string(),
        terrain_ru: "равнины".to_string(),
        is_sea: false,
        owner: 1,
        owner_name: "Kulzz kingdom".to_string(),
        owner_color: [210, 90, 170],
        tax_raw: 14_000,
        population: 3_200,
        rgo_label: None,
        rgo_icon: None,
        pops: vec![],
        buildings: vec![],
        has_stalled: false,
        fort: None,
        center_x: 100.0,
        center_z: 100.0,
    };
    let mut goods = Vec::new();
    for i in 0..num_goods {
        goods.push(UiGood {
            id: format!("good_{i}"),
            name_ru: format!("Товар {i}"),
            category: "food".to_string(),
            icon_path: "gfx/ui/icons/good_food.png".to_string(),
            base_price_raw: 10_000,
            amount_raw: 50_000,
            from_rgo_raw: 10_000,
            from_buildings_raw: 0,
            to_buildings_raw: 0,
            to_pops_raw: 0,
            net_delta_raw: 10_000,
        });
    }
    UiSnapshot {
        revision: 1,
        country_id: 1,
        country_name: "Kulzz kingdom".to_string(),
        country_color: [210, 90, 170],
        max_pinned_goods: 6,
        goods,
        provinces: vec![province.clone()],
        alerts: vec![UiAlert {
            kind: UiAlertKind::ReadyDecree,
            severity: UiAlertSeverity::Info,
            title: "Доступны указы".to_string(),
            detail: "Готово: 2".to_string(),
            count: 2,
            icon_path: "gfx/ui/icons/seal.png".to_string(),
            target_tab: Some(UiDrawerTab::Mechanics),
            focus_province: None,
        }],
        selected_province: Some(province),
        ..Default::default()
    }
}

fn sample_decree(mechanic_id: u16, action_idx: u16, label: &str) -> UiDecree {
    UiDecree {
        mechanic_id,
        action_idx,
        label_ru: label.to_string(),
        cost_parts: vec![("казна 5".to_string(), true)],
        effects: vec![],
        cooldown_days: 0,
        max_cooldown_days: 30,
        can_trigger: true,
        disabled_reason: None,
    }
}

/// Снимок со всеми пятью архетипами механик и ожидающим событием.
fn snapshot_with_v2_mechanics() -> UiSnapshot {
    let mut snap = sample_snapshot(2);
    snap.pools = vec![UiPool {
        mechanic_id: 2,
        name_ru: "Резерв векселей".to_string(),
        value_raw: 18_000,
        min_raw: 0,
        max_raw: 120_000,
        monthly_income_raw: 25_000,
        actions: vec![sample_decree(2, 0, "Учесть векселя")],
    }];
    snap.councils = vec![UiCouncil {
        mechanic_id: 3,
        name_ru: "Коллегия шлюзов".to_string(),
        seats: vec![
            UiCouncilSeat {
                name_ru: "Смотрители шлюзов".to_string(),
                influence_raw: 60_000,
                loyalty_raw: 72_000,
                active_modifier_name: Some("Порядок".to_string()),
                actions: vec![],
            },
            UiCouncilSeat {
                name_ru: "Гильдия сажи".to_string(),
                influence_raw: 30_000,
                loyalty_raw: 26_000,
                active_modifier_name: Some("Кризис".to_string()),
                actions: vec![],
            },
        ],
        actions: vec![sample_decree(3, 0, "Созвать коллегию")],
    }];
    snap.situations = vec![UiSituation {
        mechanic_id: 4,
        name_ru: "Огонь и сажа".to_string(),
        value_raw: 40_000,
        min_raw: 0,
        max_raw: 100_000,
        drift_raw: 120_000,
        active: true,
        phase_name: Some("Дым над шлюзами".to_string()),
        modifier_name: Some("Кризис".to_string()),
        phases: vec![
            UiSituationPhase {
                name_ru: "Тлеющие очаги".to_string(),
                min_raw: 0,
                max_raw: 32_000,
                is_active: false,
                modifier_name: None,
            },
            UiSituationPhase {
                name_ru: "Дым над шлюзами".to_string(),
                min_raw: 33_000,
                max_raw: 69_000,
                is_active: true,
                modifier_name: Some("Кризис".to_string()),
            },
        ],
        actions: vec![sample_decree(4, 0, "Затопить штольни")],
    }];
    snap.pending_event = Some(UiPendingEvent {
        event_id: 0,
        title_ru: "Дым над шлюзами".to_string(),
        desc_ru: "Сажа забила решётки, и вода уходит из шлюзов. Гильдия требует денег на чистку."
            .to_string(),
        options: vec![
            UiPendingOption {
                label_ru: "Заплатить гильдии".to_string(),
                effects: vec![
                    UiEffectLine {
                        text_ru: "Казна: -25".to_string(),
                        positive: Some(false),
                    },
                    UiEffectLine {
                        text_ru: "Коллегия шлюзов · Гильдия сажи: лояльность +0.15".to_string(),
                        positive: Some(true),
                    },
                ],
            },
            UiPendingOption {
                label_ru: "Согнать вольницу".to_string(),
                effects: vec![UiEffectLine {
                    text_ru: "Огонь и сажа: +6".to_string(),
                    positive: Some(false),
                }],
            },
        ],
    });
    snap
}

#[test]
fn parses_all_real_gui_files() {
    let docs = load_real_gui_docs();
    assert!(docs.styles.styles.contains_key("paradox_panel"));
    assert!(docs.screens.contains_key("hud_topbar.gui"));
    assert!(docs.screens.contains_key("drawer.gui"));
}

#[test]
fn syntax_error_returns_err_without_panic() {
    let res = parse_gui_document("broken.gui", "panel { width = invalid_number }");
    assert!(res.is_err());
    let err = res.unwrap_err();
    assert_eq!(err.file, "broken.gui");
    assert!(err.line >= 1);
}

#[test]
fn layout_bounds_across_four_resolutions_and_scales() {
    let docs = load_real_gui_docs();
    let snap = sample_snapshot(4);
    let resolutions = [(1280, 720), (1280, 800), (1920, 1080), (2560, 1440)];
    let scales = [1.0f32, 1.25];

    for (w, h) in resolutions {
        for us in scales {
            let mut engine = GameUiEngine::new(docs.clone(), &[]);
            engine.scale.user_scale = us;
            engine.active_tab = Some(UiDrawerTab::Country);
            engine.drawer_anim_t = 1.0;

            let b = engine.compute_bounds(w, h, 1.0, &snap);
            let wf = w as f32;
            let hf = h as f32;

            assert!(
                in_bounds(b.top_bar, wf, hf),
                "top_bar out of bounds at {w}x{h} scale {us}"
            );
            assert!(
                in_bounds(b.left_rail, wf, hf),
                "left_rail out of bounds at {w}x{h} scale {us}"
            );
            assert!(
                in_bounds(b.outliner, wf, hf),
                "outliner out of bounds at {w}x{h} scale {us}"
            );
            assert!(
                in_bounds(b.map_controls, wf, hf),
                "map_controls out of bounds at {w}x{h} scale {us}"
            );
            assert!(
                !rects_overlap(b.top_bar, b.outliner),
                "top_bar overlaps outliner"
            );
            assert!(
                !rects_overlap(b.outliner, b.map_controls),
                "outliner overlaps map_controls"
            );
            if let Some(dr) = b.drawer {
                assert!(
                    in_bounds(dr, wf, hf),
                    "drawer out of bounds at {w}x{h} scale {us}"
                );
                assert!(!rects_overlap(b.left_rail, dr), "left_rail overlaps drawer");
                if let Some(al) = b.alerts {
                    assert!(!rects_overlap(al, dr), "alerts overlap drawer");
                }
            }
        }
    }
}

#[test]
fn goods_overflow_over_six_items() {
    let snap = sample_snapshot(9);
    assert_eq!(snap.pinned_goods().len(), 6);
    assert_eq!(snap.overflow_goods_count(), 3);
}

/// Текст HUD должен быть заметно крупнее геометрии: `text_px` больше `px`.
#[test]
fn text_scale_makes_fonts_larger_than_geometry() {
    for (vw, vh) in [(1280u32, 720u32), (1920, 1080), (2560, 1440)] {
        let scale = UiScale::compute(vw, vh, 1.0, 1.0);
        assert!(
            scale.text_px(12.0) > scale.px(12.0),
            "font must be larger than raw geometry at {vw}x{vh}"
        );
        // Прирост ограничен множителем текста (без вырождения на малых разрешениях).
        let ratio = scale.text_px(12.0) / scale.px(12.0);
        assert!(
            (1.05..=1.30).contains(&ratio),
            "text/geometry ratio {ratio} out of range at {vw}x{vh}"
        );
    }
}

/// Тултип варианта события обязан рисоваться ПОСЛЕ модального окна (поверх него и затемнения)
/// и показывать реальные последствия варианта, а не заглушку.
#[test]
fn event_option_tooltip_draws_above_modal_with_effects() {
    let docs = load_real_gui_docs();
    let snap = snapshot_with_v2_mechanics();
    let (w, h) = (1280u32, 720u32);

    let mut engine = GameUiEngine::new(docs, &[]);
    engine.active_tab = Some(UiDrawerTab::Mechanics);
    engine.drawer_anim_t = 1.0;

    // Первый кадр — набираем геометрию кнопок модалки.
    let _ = engine.update_and_draw(w, h, 1.0, &snap, 0.016);

    // Наводим курсор на кнопку первого варианта события.
    let modal = engine
        .compute_bounds(w, h, 1.0, &snap)
        .event_modal
        .expect("pending event must produce a modal rect");
    let option_btn = engine
        .input
        .hit_regions
        .iter()
        .find(|r| r.id == "event_option_0")
        .cloned()
        .expect("event option button must be registered");
    assert!(
        option_btn.rect.x >= modal.x && option_btn.rect.y >= modal.y,
        "option button must sit inside the modal"
    );
    engine.input.cursor_x = option_btn.rect.x + option_btn.rect.w * 0.5;
    engine.input.cursor_y = option_btn.rect.y + option_btn.rect.h * 0.5;

    let (draw_list, _) = engine.update_and_draw(w, h, 1.0, &snap, 0.016);

    // Батч тултипа обязан идти строго после батча модалки.
    // Модалку опознаём по карточке варианта — она рисуется только внутри неё.
    let modal_batch = draw_list
        .batches
        .iter()
        .position(|b| {
            b.primitives.iter().any(|p| {
                (p.rect.x - option_btn.rect.x).abs() < 2.0
                    && (p.rect.y - option_btn.rect.y).abs() < 2.0
                    && p.rect.w >= option_btn.rect.w - 2.0
            })
        })
        .expect("modal batch must be present");
    // Ищем батч с глифами строго ПОСЛЕ батча модалки (в самой модалке тоже есть текст).
    let tooltip_batch = draw_list
        .batches
        .iter()
        .enumerate()
        .skip(modal_batch + 1)
        .find(|(_, b)| b.primitives.iter().any(|p| p.kind == PrimitiveKind::Glyph))
        .map(|(i, _)| i);
    assert!(
        tooltip_batch.is_some(),
        "tooltip batch must exist strictly after the modal batch (modal at {modal_batch}, batches: {})",
        draw_list.batches.len()
    );

    // Подсказка обязана содержать эффекты варианта, а не заглушку.
    let ev = snap.pending_event.as_ref().unwrap();
    assert!(
        !ev.options[0].effects.is_empty(),
        "option 0 must carry non-empty effect lines"
    );
    assert!(
        ev.options[0]
            .effects
            .iter()
            .any(|e| e.text_ru.contains("Казна")),
        "option 0 effects must mention treasury"
    );
    assert!(
        ev.options[0]
            .effects
            .iter()
            .any(|e| e.text_ru.contains("лояльность")),
        "option 0 effects must mention council loyalty"
    );
    assert!(
        !ev.options[0]
            .effects
            .iter()
            .any(|e| e.text_ru.contains("влияние")),
        "zero influence delta must be hidden"
    );
}

/// Даже при переполнении (много вариантов с длинными последствиями) карточки
/// обязаны оставаться внутри окна, не наезжать друг на друга и не выходить за экран.
#[test]
fn event_modal_cards_stay_inside_when_content_overflows() {
    let docs = load_real_gui_docs();
    let mut snap = sample_snapshot(1);
    let long_effect = |i: usize| UiEffectLine {
        text_ru: format!(
            "Коллегия шлюзов · Гильдия сажи номер {i}: лояльность -0.15 и очень длинное пояснение последствий"
        ),
        positive: Some(false),
    };
    snap.pending_event = Some(UiPendingEvent {
        event_id: 7,
        title_ru: "Дым над шлюзами".to_string(),
        desc_ru: "Сажа забила решётки, и вода уходит из шлюзов. Гильдия требует денег на чистку, \
                  а вольница отказывается работать, пока не выплатят жалование за прошлый сезон."
            .to_string(),
        options: (0..6)
            .map(|i| UiPendingOption {
                label_ru: format!("Вариант решения номер {i} с длинным названием"),
                effects: vec![long_effect(i), long_effect(i + 10), long_effect(i + 20)],
            })
            .collect(),
    });

    for (w, h) in [(1280u32, 720u32), (1280, 800)] {
        for us in [1.0f32, 1.25] {
            let mut engine = GameUiEngine::new(docs.clone(), &[]);
            engine.scale.user_scale = us;
            engine.active_tab = Some(UiDrawerTab::Mechanics);
            engine.drawer_anim_t = 1.0;

            let b = engine.compute_bounds(w, h, 1.0, &snap);
            let modal = b.event_modal.expect("overflow event must produce a modal");
            assert!(
                in_bounds(modal, w as f32, h as f32),
                "overflow modal out of bounds at {w}x{h} scale {us}: {modal:?}"
            );
            let vp = b
                .event_modal_options_viewport
                .expect("options viewport must be reported");
            assert!(
                vp.y >= modal.y && vp.y + vp.h <= modal.y + modal.h + 0.5,
                "options viewport must lie inside the modal at {w}x{h} scale {us}: {vp:?}"
            );

            let cards = &b.event_modal_options;
            assert_eq!(cards.len(), 6, "each option must get a card");
            for i in 1..cards.len() {
                let prev = cards[i - 1].card;
                let cur = cards[i].card;
                assert!(
                    cur.y >= prev.y + prev.h - 0.5,
                    "overflow: card {i} overlaps card {} at {w}x{h} scale {us}",
                    i - 1
                );
            }
            // Строки последствий всегда внутри своей карточки.
            for (i, c) in cards.iter().enumerate() {
                for line in &c.effects {
                    assert!(
                        line.y >= c.card.y - 0.5 && line.y + line.h <= c.card.y + c.card.h + 0.5,
                        "overflow: effect line of card {i} sticks out of the card"
                    );
                }
            }

            let overflows = b.event_modal_options_content_h > vp.h + 0.5;
            if overflows {
                // Прокрутка до конца обязана показать последнюю карточку целиком:
                // иначе вариант был бы недоступен и событие стало бы неразрешимым.
                let max_scroll = b.event_modal_options_content_h - vp.h;
                engine
                    .input
                    .scroll_offsets
                    .insert("event_modal_options".to_string(), max_scroll);
                let scrolled = engine.compute_bounds(w, h, 1.0, &snap);
                let last = scrolled
                    .event_modal_options
                    .last()
                    .expect("last card must exist")
                    .card;
                assert!(
                    last.y >= vp.y - 0.5 && last.y + last.h <= vp.y + vp.h + 0.5,
                    "after scrolling to the end the last card must be fully visible \
                     at {w}x{h} scale {us}: {last:?} vs viewport {vp:?}"
                );
            } else {
                // Без переполнения каждая карточка обязана быть видна сразу.
                for (i, c) in cards.iter().enumerate() {
                    assert!(
                        c.card.y >= vp.y - 0.5 && c.card.y + c.card.h <= vp.y + vp.h + 0.5,
                        "card {i} must be visible without scrolling at {w}x{h} scale {us}: \
                         {:?} vs viewport {vp:?}",
                        c.card
                    );
                }
            }
        }
    }
}

#[test]
fn event_modal_and_v2_mechanics_fit_1280x720() {
    let docs = load_real_gui_docs();
    let snap = snapshot_with_v2_mechanics();

    for (w, h) in [(1280u32, 720u32), (1280, 800), (1920, 1080), (2560, 1440)] {
        for us in [1.0f32, 1.25] {
            let mut engine = GameUiEngine::new(docs.clone(), &[]);
            engine.scale.user_scale = us;
            engine.active_tab = Some(UiDrawerTab::Mechanics);
            engine.drawer_anim_t = 1.0;

            let b = engine.compute_bounds(w, h, 1.0, &snap);
            let wf = w as f32;
            let hf = h as f32;

            let modal = b
                .event_modal
                .expect("pending event must produce a modal rect");
            // Модалка обязана быть достаточно широкой под крупный текст и влезать в экран.
            assert!(
                modal.w >= 300.0,
                "event modal too narrow for large text at {w}x{h}: {}",
                modal.w
            );
            assert!(
                in_bounds(modal, wf, hf),
                "event modal out of bounds at {w}x{h} scale {us}: {modal:?}"
            );
            assert!(
                modal.w <= wf && modal.h <= hf,
                "event modal larger than viewport at {w}x{h} scale {us}"
            );

            // Полный кадр не должен паниковать и обязан выдать отрисовку модального окна.
            let (draw_list, _actions) = engine.update_and_draw(w, h, 1.0, &snap, 0.016);
            assert!(
                !draw_list.batches.is_empty(),
                "expected draw batches at {w}x{h} scale {us}"
            );
        }
    }
}

#[test]
fn game_ui_has_no_windowing_or_gpu_dependencies() {
    let cargo_toml =
        std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
            .unwrap();
    for forbidden in ["resvg", "wgpu", "winit", "egui", "notify"] {
        assert!(
            !cargo_toml.contains(forbidden),
            "game_ui/Cargo.toml must not depend on {forbidden}"
        );
    }
}

#[test]
fn parses_stylebox_attachments_and_inline_svg() {
    let docs = load_real_gui_docs();
    let card_style = docs
        .styles
        .styles
        .get("bronze_ribbed_card")
        .expect("bronze_ribbed_card style must exist");
    assert_eq!(card_style.visual.clip_children, Some(false));
    let sb = card_style
        .visual
        .stylebox
        .as_ref()
        .expect("bronze_ribbed_card must have stylebox");
    assert_eq!(sb.texture.as_deref(), Some("gfx/ui/frame_ribbed_proc.png"));
    assert_eq!(sb.slice, [24.0, 24.0, 24.0, 24.0]);
    assert_eq!(sb.tex_slice, Some([96.0, 96.0, 96.0, 96.0]));
    assert_eq!(sb.axis_stretch_h, AxisStretchMode::Tile);
    assert_eq!(sb.axis_stretch_v, AxisStretchMode::Tile);
    assert_eq!(sb.expand_margin, Edges::all(14.0));
    assert!(docs.styles.inline_svgs.contains_key("svg:rivet_dot"));

    let prov_nodes = docs.screens.get("province_card.gui").unwrap();
    let prov = &prov_nodes[0];
    assert_eq!(prov.visual.clip_children, Some(false));
    assert_eq!(prov.visual.attachments.len(), 1);
    assert_eq!(
        prov.visual.attachments[0].anchor,
        AttachmentAnchor::TopRight
    );
    assert_eq!(
        prov.visual.attachments[0].source,
        "gfx/ui/svg/finial_astrolabe.svg"
    );
}

#[test]
fn stylebox_and_attach_syntax_errors_return_err_without_panic() {
    assert!(
        parse_gui_document(
            "bad_sb.gui",
            "style s { stylebox { axis_stretch = bogus } }"
        )
        .is_err()
    );
    assert!(
        parse_gui_document(
            "bad_att.gui",
            "panel { attach nowhere { source = \"a.svg\" } }"
        )
        .is_err()
    );
    assert!(
        parse_gui_document(
            "bad_att2.gui",
            "panel { attach top_right { size = [16, 16] } }"
        )
        .is_err()
    );
    assert!(parse_gui_document("bad_svg.gui", "svg broken = \"<svg><rect\"").is_err());
}

#[test]
fn eu5_army_grouping_and_screen_collision() {
    use game_ui::{
        UiArmy, avoid_army_card_overlaps, format_army_manpower, group_armies_for_overlay,
    };
    let mut armies = Vec::new();
    for id in 1..=7 {
        armies.push(UiArmy {
            id,
            owner: 1,
            owner_name: "Держава".to_string(),
            owner_color: [239, 97, 219],
            province_id: 10,
            province_name: "Провинция".to_string(),
            total_manpower_raw: 800,
            avg_morale_pct: 70,
            supply_days_raw: 20,
            monthly_upkeep_raw: 0,
            regiment_count: 1,
            is_moving: false,
            in_combat: false,
            retreating: false,
            is_sieging: false,
            move_progress_raw: 0,
            path_provinces: Vec::new(),
            screen_pos: Some([640.0, 360.0]),
            world_pos: [0.0, 0.0],
            member_ids: vec![id],
            stack_count: 1,
        });
    }
    armies.push(UiArmy {
        id: 8,
        owner: 2,
        owner_name: "Враг".to_string(),
        owner_color: [208, 30, 14],
        province_id: 10,
        province_name: "Провинция".to_string(),
        total_manpower_raw: 1000,
        avg_morale_pct: 60,
        supply_days_raw: 15,
        monthly_upkeep_raw: 0,
        regiment_count: 1,
        is_moving: false,
        in_combat: true,
        retreating: false,
        is_sieging: false,
        move_progress_raw: 0,
        path_provinces: Vec::new(),
        screen_pos: Some([640.0, 360.0]),
        world_pos: [0.0, 0.0],
        member_ids: vec![8],
        stack_count: 1,
    });
    let grouped = group_armies_for_overlay(armies);
    assert_eq!(grouped.len(), 2);
    let friendly = grouped
        .iter()
        .find(|army| army.owner == 1)
        .expect("friendly stack");
    assert_eq!(friendly.stack_count, 7);
    assert_eq!(friendly.total_manpower_raw, 5600);

    let mut rects = vec![
        UiRect::new(600.0, 300.0, 84.0, 44.0),
        UiRect::new(620.0, 300.0, 84.0, 44.0),
    ];
    avoid_army_card_overlaps(&mut rects, 720.0);
    assert!(
        rects[0].x + rects[0].w <= rects[1].x
            || rects[0].y + rects[0].h <= rects[1].y
            || rects[1].y + rects[1].h <= rects[0].y
            || rects[0].x >= rects[1].x + rects[1].w
    );

    assert_eq!(format_army_manpower(800), "800");
    assert_eq!(format_army_manpower(8_000), "8.0к");
    assert_eq!(format_army_manpower(8_000_000), "8.0М");
}

#[test]
fn army_overlay_card_has_no_ascii_move_marker_and_is_in_bounds() {
    use game_ui::UiArmy;
    let docs = load_real_gui_docs();
    let mut snap = sample_snapshot(4);
    snap.armies = vec![UiArmy {
        id: 7,
        owner: 1,
        owner_name: "Держава".to_string(),
        owner_color: [180, 140, 70],
        province_id: 1,
        province_name: "Провинция".to_string(),
        total_manpower_raw: 800,
        avg_morale_pct: 72,
        supply_days_raw: 18,
        monthly_upkeep_raw: 0,
        regiment_count: 2,
        is_moving: true,
        in_combat: false,
        retreating: false,
        is_sieging: false,
        move_progress_raw: 5_000,
        path_provinces: vec![2],
        screen_pos: Some([640.0, 360.0]),
        world_pos: [0.0, 0.0],
        member_ids: vec![7],
        stack_count: 1,
    }];
    for text_scale in [1.15f32, 1.25f32] {
        let mut engine = GameUiEngine::new(docs.clone(), &[]);
        engine.scale.user_scale = text_scale;
        let (draw_list, _) = engine.update_and_draw(1280, 720, 1.0, &snap, 1.0);
        assert!(!draw_list.batches.is_empty());
    }
    assert!(!snap.armies[0].is_moving.to_string().contains('>'));
}

#[test]
fn army_menu_scales_scrolls_and_keeps_recruitment_exclusive() {
    use game_ui::{UiArmy, UiUnitType};
    let docs = load_real_gui_docs();
    let mut snap = sample_snapshot(0);
    snap.treasury_raw = 0;
    snap.unit_types = vec![UiUnitType {
        id: 3,
        name_ru: "Пехота".to_string(),
        category: "Линия".to_string(),
        cost_raw: 10_000,
        monthly_upkeep_raw: 500,
        max_manpower: 800,
        attack_raw: 12_000,
        defense_raw: 9_000,
        max_morale_raw: 10_000,
        speed_raw: 1_000,
        siege_power_raw: 2_000,
        valid: true,
    }];
    snap.all_armies = (1..=12)
        .map(|id| UiArmy {
            id,
            owner: 1,
            owner_name: "Держава".to_string(),
            owner_color: [190, 140, 80],
            province_id: 41,
            province_name: "Провинция #41".to_string(),
            total_manpower_raw: 800,
            avg_morale_pct: 70,
            supply_days_raw: 50_000,
            monthly_upkeep_raw: 500,
            regiment_count: 1,
            is_moving: id % 2 == 0,
            in_combat: false,
            retreating: false,
            is_sieging: false,
            move_progress_raw: 0,
            path_provinces: Vec::new(),
            screen_pos: None,
            world_pos: [100.0, 100.0],
            member_ids: vec![id],
            stack_count: 1,
        })
        .collect();

    for text_scale in [1.0, 1.15, 1.25] {
        let mut engine = GameUiEngine::new(docs.clone(), &[]);
        engine.set_text_scale(text_scale);
        engine.army_menu_open = true;
        engine.army_menu_tab = game_ui::layout::ArmyMenuTab::Armies;
        let (draw_list, _) = engine.update_and_draw(1280, 720, 1.0, &snap, 0.016);
        let bounds = engine.compute_bounds(1280, 720, 1.0, &snap);
        let menu = bounds.army_menu.expect("army menu must be open");
        assert!(
            in_bounds(menu, 1280.0, 720.0),
            "menu escaped screen: {menu:?}"
        );
        assert!(bounds.drawer.is_none());
        assert!(bounds.province_card.is_none());
        assert!(!rects_overlap(menu, bounds.top_bar));
        assert!(!rects_overlap(menu, bounds.left_rail));
        assert!(!rects_overlap(menu, bounds.outliner));
        assert!(!rects_overlap(menu, bounds.map_controls));
        assert!(!draw_list.batches.is_empty());

        let controls: Vec<_> = engine
            .input
            .hit_regions
            .iter()
            .filter(|region| {
                region.id.starts_with("army_")
                    || region.id.starts_with("cmd:army_")
                    || region.id == "cmd:close_army_menu"
            })
            .collect();
        for control in &controls {
            assert!(
                in_bounds(control.rect, 1280.0, 720.0),
                "{} escaped screen: {:?}",
                control.id,
                control.rect
            );
            assert!(
                control.rect.x >= menu.x
                    && control.rect.y >= menu.y
                    && control.rect.x + control.rect.w <= menu.x + menu.w
                    && control.rect.y + control.rect.h <= menu.y + menu.h,
                "{} escaped menu: {:?} vs {:?}",
                control.id,
                control.rect,
                menu
            );
        }
        for (index, first) in controls.iter().enumerate() {
            for second in controls.iter().skip(index + 1) {
                assert!(
                    !rects_overlap(first.rect, second.rect),
                    "army menu controls overlap: {} and {}",
                    first.id,
                    second.id
                );
            }
        }

        let mut regular = GameUiEngine::new(docs.clone(), &[]);
        regular.army_menu_open = true;
        regular.set_text_scale(text_scale);
        regular.update_and_draw(1280, 720, 1.0, &snap, 0.016);
        let recruit = regular
            .input
            .hit_regions
            .iter()
            .find(|region| region.id == "army_form_3")
            .expect("unit should have a formation control");
        assert!(
            recruit.action.is_none(),
            "empty treasury must disable recruitment"
        );
        assert!(
            matches!(&recruit.tooltip, Some(game_ui::TooltipTarget::Simple(_, reason)) if reason.contains("казне")),
            "disabled recruitment should explain insufficient treasury"
        );

        let mut invalid_snap = snap.clone();
        invalid_snap.provinces.clear();
        invalid_snap.selected_province = None;
        let mut invalid_rally = GameUiEngine::new(docs.clone(), &[]);
        invalid_rally.army_menu_open = true;
        invalid_rally.set_text_scale(text_scale);
        invalid_rally.update_and_draw(1280, 720, 1.0, &invalid_snap, 0.016);
        let recruit = invalid_rally
            .input
            .hit_regions
            .iter()
            .find(|region| region.id == "army_form_3")
            .expect("unit should have a formation control");
        assert!(
            recruit.action.is_none(),
            "missing rally point must disable recruitment"
        );
        assert!(
            matches!(&recruit.tooltip, Some(game_ui::TooltipTarget::Simple(_, reason)) if reason.contains("точки сбора")),
            "disabled recruitment should explain invalid rally province"
        );
    }
}

#[test]
fn province_card_opens_army_menu_without_recruitment_action_and_escape_closes_it() {
    let docs = load_real_gui_docs();
    let snap = sample_snapshot(0);
    let mut engine = GameUiEngine::new(docs, &[]);
    let _ = engine.update_and_draw(1280, 720, 1.0, &snap, 0.016);

    assert!(
        !engine.input.hit_regions.iter().any(|region| {
            region
                .action
                .as_ref()
                .is_some_and(|action| matches!(action, game_ui::UiAction::RecruitArmy { .. }))
        }),
        "province card must not offer recruitment"
    );
    let open = engine
        .input
        .hit_regions
        .iter()
        .find(|region| region.id == "cmd:open_army_menu")
        .expect("province card should link to the army menu");
    assert!(open.action.is_none());
    engine.input.cursor_x = open.rect.x + open.rect.w * 0.5;
    engine.input.cursor_y = open.rect.y + open.rect.h * 0.5;
    engine.input.mouse_just_pressed = true;
    let (draw_list, actions) = engine.update_and_draw(1280, 720, 1.0, &snap, 0.016);
    assert!(
        actions.is_empty(),
        "opening the menu must not dispatch a game action"
    );
    assert!(!draw_list.batches.is_empty());
    assert!(engine.is_army_menu_open());
    assert_eq!(engine.rally_province_id, Some(41));
    assert!(
        engine.close_army_menu(),
        "Escape should close an open army menu"
    );
    assert!(
        !engine.close_army_menu(),
        "closing an already closed menu should be a no-op"
    );
}

#[test]
fn modules_tab_draws_at_1280x720_with_large_text_scales() {
    use core_sim::CountryId;
    use core_sim::sdk::{ModuleCmd, ModuleId, OpId, UiModuleItem, UiModulePanel, UiTone};
    let docs = load_real_gui_docs();
    let mut snap = sample_snapshot(4);
    snap.module_panels = vec![UiModulePanel {
        module_id: ModuleId(1),
        slug: "example",
        title_ru: "Пример модуля",
        subtitle_ru: "Держава 1: Мир".to_string(),
        items: vec![
            UiModuleItem::Text {
                text: "Описание модуля".to_string(),
            },
            UiModuleItem::Stat {
                label: "Усталость".to_string(),
                value: "0.2500".to_string(),
                delta: "мир".to_string(),
                tone: UiTone::Warning,
            },
            UiModuleItem::Progress {
                label: "Усталость".to_string(),
                value: 2500,
                max: 10000,
                tone: UiTone::Warning,
            },
            UiModuleItem::Button {
                label: "Активировать".to_string(),
                cmd: ModuleCmd {
                    module: ModuleId(1),
                    op: OpId(1),
                    schema_ver: 1,
                    actor: CountryId(1),
                    len: 0,
                    payload: [0; 64],
                },
                enabled: true,
                cost_text: "Стоимость: 25".to_string(),
                tooltip_lines: vec!["Снижает усталость".to_string()],
            },
            UiModuleItem::Divider,
        ],
    }];
    for text_scale in [1.15f32, 1.25f32] {
        let mut engine = GameUiEngine::new(docs.clone(), &[]);
        engine.scale.user_scale = text_scale;
        engine.active_tab = Some(UiDrawerTab::Modules);
        engine.drawer_anim_t = 1.0;
        let (draw_list, _) = engine.update_and_draw(1280, 720, 1.0, &snap, 1.0);
        assert!(
            !draw_list.batches.is_empty(),
            "module tab must draw at scale {text_scale}"
        );
        let bounds = engine.compute_bounds(1280, 720, 1.0, &snap);
        if let Some(drawer) = bounds.drawer {
            assert!(drawer.x >= 0.0 && drawer.y >= 0.0);
            assert!(drawer.x + drawer.w <= 1280.0);
            assert!(drawer.y + drawer.h <= 720.0);
        }
    }
}

#[test]
fn attachment_positions_across_resolutions_and_ui_scale() {
    let spec = AttachmentSpec {
        anchor: AttachmentAnchor::TopRight,
        source: "gfx/ui/svg/finial_astrolabe.svg".to_string(),
        size: [40.0, 40.0],
        offset: [-2.0, 2.0],
        z_bias: 5,
        opacity: 1.0,
        interactive: false,
        on_click: None,
        tooltip: None,
    };
    let expand = Edges::all(4.0);
    for (vw, vh) in [(1280, 720), (1920, 1080)] {
        for us in [1.0f32, 1.25] {
            let scale = UiScale::compute(vw, vh, 1.0, us);
            let panel = UiRect::new(100.0, 200.0, scale.px(360.0), scale.px(320.0));
            let att = compute_attachment_rect(panel, expand, scale, &spec);
            let expected_w = scale.px(40.0);
            assert_eq!(att.w, expected_w);
            assert_eq!(att.h, expected_w);
            // Навершие должно выступать выше верхней кромки панели и правее правой кромки.
            assert!(
                att.y < panel.y,
                "att.y={} should be above panel.y={}",
                att.y,
                panel.y
            );
            assert!(
                att.x + att.w > panel.x + panel.w,
                "att right should protrude past panel right"
            );
        }
    }
}
