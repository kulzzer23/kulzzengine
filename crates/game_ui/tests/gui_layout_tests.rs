use game_ui::{
    AttachmentAnchor, AttachmentSpec, AxisStretchMode, Edges, GameUiEngine, GuiDocumentSet,
    UiAlert, UiAlertKind, UiAlertSeverity, UiDrawerTab, UiGood, UiProvince, UiRect, UiScale,
    UiSnapshot, compute_attachment_rect, parse_gui_document,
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
    assert_eq!(prov.visual.attachments[0].anchor, AttachmentAnchor::TopRight);
    assert_eq!(
        prov.visual.attachments[0].source,
        "gfx/ui/svg/finial_astrolabe.svg"
    );
}

#[test]
fn stylebox_and_attach_syntax_errors_return_err_without_panic() {
    assert!(parse_gui_document("bad_sb.gui", "style s { stylebox { axis_stretch = bogus } }").is_err());
    assert!(parse_gui_document("bad_att.gui", "panel { attach nowhere { source = \"a.svg\" } }").is_err());
    assert!(parse_gui_document("bad_att2.gui", "panel { attach top_right { size = [16, 16] } }").is_err());
    assert!(parse_gui_document("bad_svg.gui", "svg broken = \"<svg><rect\"").is_err());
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
            assert!(att.y < panel.y, "att.y={} should be above panel.y={}", att.y, panel.y);
            assert!(att.x + att.w > panel.x + panel.w, "att right should protrude past panel right");
        }
    }
}
