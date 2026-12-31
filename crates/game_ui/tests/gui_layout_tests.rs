use game_ui::{
    GameUiEngine, GuiDocumentSet, UiAlert, UiAlertKind, UiAlertSeverity, UiDrawerTab, UiGood,
    UiProvince, UiRect, UiSnapshot, parse_gui_document,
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
        selected_province: Some(UiProvince {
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
            center_x: 100.0,
            center_z: 100.0,
        }),
        ..Default::default()
    }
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

            assert!(in_bounds(b.top_bar, wf, hf), "top_bar out of bounds at {w}x{h} scale {us}");
            assert!(in_bounds(b.left_rail, wf, hf), "left_rail out of bounds at {w}x{h} scale {us}");
            assert!(in_bounds(b.outliner, wf, hf), "outliner out of bounds at {w}x{h} scale {us}");
            assert!(in_bounds(b.map_controls, wf, hf), "map_controls out of bounds at {w}x{h} scale {us}");
            assert!(!rects_overlap(b.top_bar, b.outliner), "top_bar overlaps outliner");
            assert!(!rects_overlap(b.outliner, b.map_controls), "outliner overlaps map_controls");
            if let Some(dr) = b.drawer {
                assert!(in_bounds(dr, wf, hf), "drawer out of bounds at {w}x{h} scale {us}");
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

#[test]
fn game_ui_has_no_windowing_or_gpu_dependencies() {
    let cargo_toml = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
    )
    .unwrap();
    for forbidden in ["wgpu", "winit", "egui", "notify"] {
        assert!(
            !cargo_toml.contains(forbidden),
            "game_ui/Cargo.toml must not depend on {forbidden}"
        );
    }
}
