use core_sim::{EffectRule, Fixed64, MechanicKindRule};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use vfs_parser::{
    CatalogChanged, DeclarativeEffect, DiagnosticReport, FixedParseError, LoadedMap,
    MechanicArchetype, ProvinceDef, SchemaRegistry, Severity, VfsRoot, build_sim_rules,
    compile_catalog_from_vfs, format_dsl_document, format_fixed64, load_map_from_vfs,
    parse_dsl_document, parse_fixed64,
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "kulzzengine_dsl_test_{}_{}_{}",
            prefix,
            std::process::id(),
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_file(base: &Path, rel: &str, content: &str) {
    let full = base.join(rel);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(full, content).unwrap();
}

fn minimal_project_toml() -> &'static str {
    r#"
[project]
id = "dsl_test"
name = "DSL Test"
version = "0.1.0"
engine_version = "0.1"

[simulation]
entry_map = "map/test"
start_date = "0100-01-01"
default_ruleset = "common/defines.dsl"
"#
}

fn dummy_map(owners: &[u16]) -> LoadedMap {
    let definitions = owners
        .iter()
        .enumerate()
        .map(|(i, &owner_id)| ProvinceDef {
            id: (i + 1) as u16,
            rgb: [i as u8, 10, 20],
            is_sea: owner_id == 0,
            owner_id,
            name: format!("Провинция #{}", i + 1),
            terrain: if owner_id == 0 {
                "sea".to_string()
            } else {
                "plains".to_string()
            },
            base_tax: 10_000,
            rgo_good: None,
            rgo_output: None,
        })
        .collect();
    LoadedMap {
        width: 1,
        height: 1,
        sea_level: 100,
        province_ids: vec![1],
        heights: vec![200],
        biomes: vec![u8::from(owners.first().copied().unwrap_or(0) != 0)],
        definitions,
        adjacency_edges: Vec::new(),
    }
}

#[test]
fn parse_and_format_fixed64_strict() {
    assert_eq!(parse_fixed64("0").unwrap().raw(), 0);
    assert_eq!(parse_fixed64("42").unwrap().raw(), 420_000);
    assert_eq!(parse_fixed64("-12").unwrap().raw(), -120_000);
    assert_eq!(parse_fixed64("1.5").unwrap().raw(), 15_000);
    assert_eq!(parse_fixed64("0.0001").unwrap().raw(), 1);
    assert_eq!(parse_fixed64("-0.2500").unwrap().raw(), -2_500);
    assert_eq!(parse_fixed64("+3.14").unwrap().raw(), 31_400);

    assert_eq!(parse_fixed64(""), Err(FixedParseError::Empty));
    assert_eq!(
        parse_fixed64("1.12345"),
        Err(FixedParseError::TooManyDecimals)
    );
    assert_eq!(parse_fixed64("1.2.3"), Err(FixedParseError::InvalidSyntax));
    assert_eq!(parse_fixed64("."), Err(FixedParseError::InvalidSyntax));
    assert_eq!(parse_fixed64("1."), Err(FixedParseError::InvalidSyntax));
    assert_eq!(
        parse_fixed64("99999999999999999999"),
        Err(FixedParseError::Overflow)
    );

    // Round-trip including i64::MIN / i64::MAX
    for raw in [0, 1, -1, 10_000, -12_345, i64::MAX, i64::MIN] {
        let f = Fixed64::from_raw(raw);
        let s = format_fixed64(f);
        assert_eq!(
            parse_fixed64(&s).unwrap(),
            f,
            "round-trip failed for {}",
            raw
        );
    }
}

#[test]
fn dsl_round_trip_preserves_comments_and_order() {
    let source = r#"# Комментарий к объявлению
country "C01" {
    # Владелец на карте
    map_owner_id = 1
    name_ru = "Держава 1"
    color = [61, 94, 128]
    starting_treasury = 120.5
    tax_rate = 0.25
}

# Комментарий в конце
"#;
    let mut report = DiagnosticReport::new();
    let doc1 = parse_dsl_document(source, None, &mut report);
    assert!(
        !report.has_errors(),
        "unexpected errors: {:?}",
        report.items
    );

    let formatted = format_dsl_document(&doc1);
    assert!(formatted.contains("# Комментарий к объявлению"));
    assert!(formatted.contains("# Владелец на карте"));
    assert!(formatted.contains("# Комментарий в конце"));

    let mut report2 = DiagnosticReport::new();
    let doc2 = parse_dsl_document(&formatted, None, &mut report2);
    assert!(!report2.has_errors());
    assert_eq!(doc1, doc2);
}

#[test]
fn dsl_syntax_error_reports_span_without_panic() {
    let bad =
        "good \"broken\" {\n    name_ru = \"Ok\"\n    base_price = 1.123456\n    missing_eq 42\n";
    let mut report = DiagnosticReport::new();
    let _doc = parse_dsl_document(bad, Some(Path::new("bad.dsl")), &mut report);
    assert!(report.has_errors());

    let fixed_err = report
        .items
        .iter()
        .find(|d| d.code == "DSL_INVALID_FIXED64")
        .expect("should report DSL_INVALID_FIXED64");
    assert_eq!(fixed_err.line, Some(3));
    assert!(fixed_err.user_hint.is_some());

    let syntax_err = report
        .items
        .iter()
        .find(|d| d.code == "DSL_SYNTAX_ERROR")
        .expect("should report DSL_SYNTAX_ERROR");
    assert!(syntax_err.line.is_some());
}

#[test]
fn schema_validation_catches_missing_unknown_and_range() {
    let src = r#"
good "bad_good" {
    category = "invalid_cat"
    base_price = -5.0
    typo_field = true
}
"#;
    let mut report = DiagnosticReport::new();
    let doc = parse_dsl_document(src, None, &mut report);
    let schema = SchemaRegistry::builtin();
    for decl in &doc.decls {
        schema.validate_decl(decl, None, &mut report);
    }

    assert!(
        report
            .items
            .iter()
            .any(|d| d.code == "DSL_MISSING_REQUIRED")
    );
    assert!(
        report
            .items
            .iter()
            .any(|d| d.code == "DSL_UNKNOWN_FIELD" && d.severity == Severity::Warning)
    );
    assert!(
        report
            .items
            .iter()
            .filter(|d| d.code == "DSL_VALUE_OUT_OF_RANGE")
            .count()
            >= 2
    );
}

#[test]
fn duplicate_id_error_and_mod_override_via_other_file() {
    let tmp = TempDir::new("dup_override");
    write_file(tmp.path(), "project.toml", minimal_project_toml());
    write_file(
        tmp.path(),
        "game/common/modifiers/a.dsl",
        "modifier \"m1\" {\n    name_ru = \"База\"\n    effects = { x = 1.0 }\n}\n",
    );
    write_file(
        tmp.path(),
        "game/common/modifiers/b.dsl",
        "modifier \"m1\" {\n    name_ru = \"Дубль\"\n    effects = { x = 2.0 }\n}\n",
    );

    let mut r_dup = DiagnosticReport::new();
    let vfs_dup = VfsRoot::from_project_dir(tmp.path(), &[], &mut r_dup).unwrap();
    let _ = compile_catalog_from_vfs(&vfs_dup, None, &mut r_dup);
    assert!(r_dup.items.iter().any(|d| d.code == "DSL_DUPLICATE_ID"));

    // Удаляем дубль и делаем override через ДРУГОЙ путь в моде.
    fs::remove_file(tmp.path().join("game/common/modifiers/b.dsl")).unwrap();
    write_file(
        tmp.path(),
        "mods/ov/mod.toml",
        "id = \"ov\"\nname = \"Override\"\nversion = \"1\"\n",
    );
    write_file(
        tmp.path(),
        "mods/ov/common/modifiers/override_m1.dsl",
        "modifier \"m1\" {\n    name_ru = \"Мод\"\n    effects = { x = 9.0 }\n}\n",
    );

    let mut r_ov = DiagnosticReport::new();
    let vfs_ov = VfsRoot::from_project_dir(tmp.path(), &["ov".to_string()], &mut r_ov).unwrap();
    let cat_ov = compile_catalog_from_vfs(&vfs_ov, None, &mut r_ov);
    assert!(!r_ov.has_errors(), "unexpected errors: {:?}", r_ov.items);
    assert!(
        r_ov.items
            .iter()
            .any(|d| d.code == "DSL_ID_OVERRIDDEN" && d.severity == Severity::Info)
    );
    assert_eq!(cat_ov.modifiers[0].name_ru, "Мод");
    assert_eq!(cat_ov.modifiers[0].effects["x"], Fixed64::from_int(9));
}

#[test]
fn broken_refs_threshold_overlap_and_map_owner_mismatch() {
    let tmp = TempDir::new("refs");
    write_file(tmp.path(), "project.toml", minimal_project_toml());
    write_file(
        tmp.path(),
        "game/common/countries/c01.dsl",
        "country \"C01\" {\n    map_owner_id = 1\n    name_ru = \"Держава 1\"\n    color = [10, 20, 30]\n    starting_treasury = 10.0\n    tax_rate = 0.2\n}\n",
    );
    write_file(
        tmp.path(),
        "game/common/pop_types/p1.dsl",
        r#"
pop_type "p1" {
    name_ru = "Тест"
    strata = "lower"
    color = [1, 2, 3]
    political_weight = 1.0
    literacy_base = 0.1
    tax_efficiency = 1.0
    needs = { missing_good = 1.0 }
    can_promote_to = ["p1"]
    modifier_when_happy = "missing_mod"
}
"#,
    );
    write_file(
        tmp.path(),
        "game/common/mechanics/m_buttons.dsl",
        r#"
mechanic "m_buttons" {
    archetype = "button_set"
    name_ru = "Кнопки"
    enabled_for = ["NO_TAG"]
    ui_slot = "country.actions_bar"
    actions = [
        {
            id = "a1"
            name_ru = "А1"
            cooldown_days = 10
            cost = { treasury = 5.0, missing_cost = 1.0 }
            effects = [
                { add_mechanic_value = { target = "m_buttons", amount = 5.0 } },
                { add_modifier = { modifier = "missing_mod", days = 10 } }
            ]
        }
    ]
}
"#,
    );
    write_file(
        tmp.path(),
        "game/common/mechanics/m_gauge.dsl",
        r#"
mechanic "m_gauge" {
    archetype = "gauge"
    name_ru = "Шкала"
    enabled_for = "all"
    ui_slot = "country.mechanics_tab"
    min = 0.0
    max = 100.0
    initial = 50.0
    thresholds = [
        { id = "t1", name_ru = "Т1", min = 0.0, max = 40.0, modifier = "missing_mod" },
        { id = "t2", name_ru = "Т2", min = 35.0, max = 80.0 }
    ]
}
"#,
    );

    let map = dummy_map(&[0, 1, 2]); // owner 2 не объявлен в country!
    let mut report = DiagnosticReport::new();
    let vfs = VfsRoot::from_project_dir(tmp.path(), &[], &mut report).unwrap();
    let _ = compile_catalog_from_vfs(&vfs, Some(&map), &mut report);

    assert!(
        report
            .items
            .iter()
            .any(|d| d.code == "DSL_THRESHOLD_OVERLAP")
    );
    assert!(report.items.iter().any(|d| d.code == "DSL_SELF_PROMOTION"));
    assert!(
        report
            .items
            .iter()
            .any(|d| d.code == "MAP_COUNTRY_LINK_MISMATCH")
    );
    let broken_refs = report
        .items
        .iter()
        .filter(|d| d.code == "DSL_BROKEN_REF")
        .count();
    assert!(
        broken_refs >= 6,
        "expected >= 6 broken ref diagnostics, got {}: {:?}",
        broken_refs,
        report.items
    );
}

#[test]
fn category_checksums_and_catalog_revision_isolate_changes() {
    let tmp = TempDir::new("rev");
    write_file(tmp.path(), "project.toml", minimal_project_toml());
    write_file(
        tmp.path(),
        "game/common/goods/food.dsl",
        "good \"food\" {\n    name_ru = \"Еда\"\n    category = \"basic\"\n    base_price = 1.0\n}\n",
    );
    write_file(tmp.path(), "game/localization/ru.txt", "hello");

    let mut r1 = DiagnosticReport::new();
    let vfs1 = VfsRoot::from_project_dir(tmp.path(), &[], &mut r1).unwrap();
    let cat1 = compile_catalog_from_vfs(&vfs1, None, &mut r1);
    let csum1 = vfs1.checksums(&mut r1);

    write_file(
        tmp.path(),
        "game/common/goods/food.dsl",
        "good \"food\" {\n    name_ru = \"Еда\"\n    category = \"basic\"\n    base_price = 2.0\n}\n",
    );

    let mut r2 = DiagnosticReport::new();
    let vfs2 = VfsRoot::from_project_dir(tmp.path(), &[], &mut r2).unwrap();
    let cat2 = compile_catalog_from_vfs(&vfs2, None, &mut r2);
    let csum2 = vfs2.checksums(&mut r2);

    assert_eq!(csum1.client_assets, csum2.client_assets);
    assert_ne!(csum1.simulation, csum2.simulation);
    assert_ne!(cat1.revision, cat2.revision);
    assert_eq!(
        CatalogChanged::diff(&cat1.category_checksums, &cat2.category_checksums),
        CatalogChanged::GOODS
    );
}

#[test]
fn real_workspace_game_and_test_mod_compile_cleanly() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");

    let mut r_base = DiagnosticReport::new();
    let vfs_base = VfsRoot::from_project_dir(&root, &[], &mut r_base).unwrap();
    let map_rel = vfs_base.manifest.simulation.entry_map.clone();
    let map_base = load_map_from_vfs(&vfs_base, &map_rel, &mut r_base).unwrap();
    let cat_base = compile_catalog_from_vfs(&vfs_base, Some(&map_base), &mut r_base);

    assert!(r_base.is_ok_strict(), "base issues: {:?}", r_base.items);
    assert_eq!(cat_base.countries.len(), 5);
    assert_eq!(cat_base.goods.len(), 3);
    assert_eq!(cat_base.pop_types.len(), 3);
    assert_eq!(cat_base.modifiers.len(), 3);
    assert_eq!(cat_base.mechanics.len(), 5);
    assert_eq!(cat_base.events.len(), 2);
    assert_eq!(cat_base.dynamic_vars.len(), 2);
    assert_eq!(cat_base.units.len(), 3);
    assert_eq!(cat_base.tactics.len(), 3);
    assert_eq!(cat_base.forts.len(), 2);

    let init = cat_base.to_country_init_arrays(&map_base);
    assert_eq!(init.country_count, 6);
    assert_eq!(init.names_ru[1], "Держава 1");
    assert_eq!(init.names_ru[5], "Держава 5");

    assert!(
        cat_base
            .mechanics
            .iter()
            .any(|m| matches!(m.archetype, MechanicArchetype::Gauge { .. }))
    );
    assert!(
        cat_base
            .mechanics
            .iter()
            .any(|m| matches!(m.archetype, MechanicArchetype::ButtonSet { .. }))
    );
    assert!(
        cat_base
            .mechanics
            .iter()
            .any(|m| matches!(m.archetype, MechanicArchetype::Pool { .. }))
    );
    assert!(
        cat_base
            .mechanics
            .iter()
            .any(|m| matches!(m.archetype, MechanicArchetype::Council { .. }))
    );
    assert!(
        cat_base
            .mechanics
            .iter()
            .any(|m| matches!(m.archetype, MechanicArchetype::Situation { .. }))
    );

    let mut r_mod = DiagnosticReport::new();
    let vfs_mod = VfsRoot::from_project_dir(&root, &["test_mod".to_string()], &mut r_mod).unwrap();
    let map_mod = load_map_from_vfs(&vfs_mod, &map_rel, &mut r_mod).unwrap();
    let cat_mod = compile_catalog_from_vfs(&vfs_mod, Some(&map_mod), &mut r_mod);

    assert!(r_mod.is_ok_strict(), "mod issues: {:?}", r_mod.items);
    assert_eq!(cat_mod.goods.len(), 4);
    assert_eq!(cat_mod.defines.starting_treasury, Fixed64::from_int(150));
    let mod_hi = cat_mod
        .modifiers
        .iter()
        .find(|m| m.id == "mod_stability_high")
        .unwrap();
    assert_eq!(mod_hi.source_layer, "test_mod");
    assert!(r_mod.items.iter().any(|d| d.code == "DSL_ID_OVERRIDDEN"));
    assert_ne!(cat_base.revision, cat_mod.revision);
}

#[test]
fn parses_pool_council_situation_events_and_dynamic_vars() {
    let tmp = TempDir::new("mechanics_v2");
    write_file(tmp.path(), "project.toml", minimal_project_toml());
    write_file(
        tmp.path(),
        "game/common/modifiers/mods.dsl",
        r#"
modifier "mod_low" {
    name_ru = "Низкая лояльность"
    effects = { stability_drift = -0.01 }
}
modifier "mod_high" {
    name_ru = "Высокая лояльность"
    effects = { stability_drift = 0.01 }
}
"#,
    );
    write_file(
        tmp.path(),
        "game/common/dynamic_vars.dsl",
        r#"
dynamic_vars {
    scrap = { scope = "country", default = 2.0 }
}
dynamic_var "extra" {
    scope = "province"
    default = 1.5
}
"#,
    );
    write_file(
        tmp.path(),
        "game/common/mechanics/m_pool.dsl",
        r#"
mechanic "pool_scrap" {
    archetype = "pool"
    name_ru = "Запас лома"
    enabled_for = "all"
    ui_slot = "country.mechanics_tab"
    min = 0.0
    max = 100.0
    initial = 8.0
    monthly_income = 3.0
    actions = [
        {
            id = "use_scrap"
            name_ru = "Потратить лом"
            cooldown_days = 5
            cost = { pool = 2.0, treasury = 1.0 }
            effects = [
                { add_var = { var = "scrap", amount = 1.0 } }
            ]
        }
    ]
}
"#,
    );
    write_file(
        tmp.path(),
        "game/common/mechanics/m_council.dsl",
        r#"
mechanic "council_main" {
    archetype = "council"
    name_ru = "Совет"
    enabled_for = "all"
    ui_slot = "country.mechanics_tab"
    initial_influence = 5.0
    initial_loyalty = 0.5
    seats = [
        {
            id = "nobles"
            name_ru = "Дворяне"
            initial_influence = 6.0
            initial_loyalty = 0.8
            high_loyalty_modifier = "mod_high"
            low_loyalty_modifier = "mod_low"
            high_loyalty_threshold = 0.7
            low_loyalty_threshold = 0.3
            actions = [
                {
                    id = "bribe"
                    name_ru = "Подкуп"
                    cooldown_days = 30
                    cost = { treasury = 2.0 }
                    effects = [
                        { add_council = { target = "council_main", influence = 1.0, loyalty = 0.1 } }
                    ]
                }
            ]
        },
        {
            id = "merchants"
            name_ru = "Купцы"
            initial_influence = 4.0
            initial_loyalty = 0.2
            low_loyalty_modifier = "mod_low"
        }
    ]
    actions = [
        {
            id = "reform"
            name_ru = "Реформа"
            cooldown_days = 0
            cost = {}
            effects = [
                { add_council_influence = { target = "council_main", amount = 0.5 } }
            ]
        }
    ]
}
"#,
    );
    write_file(
        tmp.path(),
        "game/common/mechanics/m_situation.dsl",
        r#"
mechanic "crisis_main" {
    archetype = "situation"
    name_ru = "Кризис"
    enabled_for = "all"
    ui_slot = "country.mechanics_tab"
    min = 0.0
    max = 100.0
    initial = 10.0
    monthly_drift = 30.0
    phases = [
        { range = [0.0, 34.0], name_ru = "Стабильно", modifier = "mod_low" },
        { range = [35.0, 100.0], name_ru = "Кризис", modifier = "mod_high", on_enter_event = "evt_a" }
    ]
    auto_complete = true
    auto_complete_at = 100.0
    actions = [
        {
            id = "calm"
            name_ru = "Успокоить"
            cooldown_days = 10
            cost = { treasury = 3.0 }
            effects = [
                { add_situation = { target = "crisis_main", amount = -10.0 } }
            ]
        }
    ]
}
"#,
    );
    write_file(
        tmp.path(),
        "game/common/mechanics/m_legacy.dsl",
        r#"
mechanic "gauge_legacy" {
    archetype = "gauge"
    name_ru = "Старая шкала"
    enabled_for = "all"
    ui_slot = "country.mechanics_tab"
    min = 0.0
    max = 100.0
    initial = 50.0
    monthly_drift = 1.0
    thresholds = [
        { id = "low", name_ru = "Низ", min = 0.0, max = 49.0, modifier = "mod_low", on_enter_event = "evt_z" },
        { id = "high", name_ru = "Выс", min = 50.0, max = 100.0, modifier = "mod_high" }
    ]
    actions = [
        {
            id = "push"
            name_ru = "Подтолкнуть"
            cooldown_days = 7
            cost = { treasury = 1.0 }
            effects = [
                { add_mechanic_value = { target = "gauge_legacy", amount = 5.0 } }
            ]
        }
    ]
}

mechanic "buttons_legacy" {
    archetype = "button_set"
    name_ru = "Старые кнопки"
    enabled_for = "all"
    ui_slot = "country.mechanics_tab"
    actions = [
        {
            id = "b1"
            name_ru = "Кнопка"
            cooldown_days = 0
            cost = {}
            effects = [
                { add_treasury = { amount = 1.0 } }
            ]
        }
    ]
}
"#,
    );
    write_file(
        tmp.path(),
        "game/events/evt.dsl",
        r#"
event "evt_z" {
    title_ru = "Последнее"
    desc_ru = "Проверка сортировки"
    option "ok" {
        label_ru = "Принять"
        effect = {
            add_treasury = { amount = 5.0 }
            add_var = { var = "scrap", amount = 1.0 }
        }
    }
    option "reset" {
        label_ru = "Сброс"
        effect = { set_var = { var = "scrap", value = 0.0 } }
    }
}

event "evt_a" {
    title_ru = "Первое"
    desc_ru = "Проверка сортировки"
    option "accept" {
        label_ru = "Принять"
        effect = {
            add_pool = { target = "pool_scrap", amount = 2.0 }
            add_situation = { target = "crisis_main", amount = -5.0 }
            add_council = { target = "council_main", seat = "nobles", influence = 1.0, loyalty = 0.1 }
            add_modifier = { modifier = "mod_low", days = 30 }
        }
    }
}
"#,
    );

    let mut report = DiagnosticReport::new();
    let vfs = VfsRoot::from_project_dir(tmp.path(), &[], &mut report).unwrap();
    let catalog = compile_catalog_from_vfs(&vfs, None, &mut report);
    assert!(!report.has_errors(), "compile errors: {:?}", report.items);

    assert_eq!(catalog.dynamic_vars.len(), 2);
    assert_eq!(catalog.dynamic_vars[0].id, "extra");
    assert_eq!(catalog.dynamic_vars[0].scope, "province");
    assert_eq!(
        catalog.dynamic_vars[0].default_value,
        Fixed64::from_raw(15_000)
    );
    assert_eq!(catalog.dynamic_vars[1].id, "scrap");
    assert_eq!(catalog.dynamic_vars[1].scope, "country");
    assert_eq!(catalog.dynamic_vars[1].default_value, Fixed64::from_int(2));
    assert_eq!(catalog.dynamic_var_index.get("scrap"), Some(&1));

    assert_eq!(catalog.events.len(), 2);
    assert_eq!(catalog.events[0].id, "evt_a");
    assert_eq!(catalog.events[1].id, "evt_z");
    assert_eq!(catalog.events[0].options[0].id, "accept");
    assert_eq!(catalog.events[0].options[0].effects.len(), 4);
    assert!(
        catalog.events[0].options[0]
            .effects
            .iter()
            .any(|e| matches!(
                e,
                DeclarativeEffect::AddCouncil {
                    seat: Some(seat),
                    ..
                } if seat == "nobles"
            ))
    );
    assert_eq!(catalog.event_index.get("evt_z"), Some(&1));

    let pool = catalog
        .mechanics
        .iter()
        .find(|m| m.id == "pool_scrap")
        .expect("pool mechanic");
    match &pool.archetype {
        MechanicArchetype::Pool {
            min,
            max,
            initial,
            monthly_income,
            actions,
        } => {
            assert_eq!(*min, Fixed64::ZERO);
            assert_eq!(*max, Fixed64::from_int(100));
            assert_eq!(*initial, Fixed64::from_int(8));
            assert_eq!(*monthly_income, Fixed64::from_int(3));
            assert_eq!(actions.len(), 1);
            assert_eq!(actions[0].cost.get("pool"), Some(&Fixed64::from_int(2)));
            assert_eq!(actions[0].cooldown_days, 5);
        }
        other => panic!("expected Pool, got {:?}", other),
    }

    let council = catalog
        .mechanics
        .iter()
        .find(|m| m.id == "council_main")
        .expect("council mechanic");
    match &council.archetype {
        MechanicArchetype::Council {
            seats,
            actions,
            initial_influence,
            initial_loyalty,
        } => {
            assert_eq!(*initial_influence, Fixed64::from_int(5));
            assert_eq!(*initial_loyalty, Fixed64::from_raw(5_000));
            assert_eq!(seats.len(), 2);
            assert_eq!(seats[0].id, "merchants");
            assert_eq!(seats[1].id, "nobles");
            assert_eq!(seats[1].high_loyalty_modifier.as_deref(), Some("mod_high"));
            assert_eq!(seats[1].low_loyalty_modifier.as_deref(), Some("mod_low"));
            assert_eq!(seats[1].high_loyalty_threshold, Fixed64::from_raw(7_000));
            assert_eq!(seats[1].low_loyalty_threshold, Fixed64::from_raw(3_000));
            assert_eq!(seats[1].actions.len(), 1);
            assert!(seats[1].actions[0].effects.iter().any(|e| matches!(
                e,
                DeclarativeEffect::AddCouncil {
                    seat: Some(seat),
                    ..
                } if seat == "nobles"
            )));
            assert_eq!(actions.len(), 1);
        }
        other => panic!("expected Council, got {:?}", other),
    }

    let situation = catalog
        .mechanics
        .iter()
        .find(|m| m.id == "crisis_main")
        .expect("situation mechanic");
    match &situation.archetype {
        MechanicArchetype::Situation {
            min,
            max,
            initial,
            monthly_drift,
            phases,
            actions,
            auto_complete,
            auto_complete_at,
        } => {
            assert_eq!(*min, Fixed64::ZERO);
            assert_eq!(*max, Fixed64::from_int(100));
            assert_eq!(*initial, Fixed64::from_int(10));
            assert_eq!(*monthly_drift, Fixed64::from_int(30));
            assert_eq!(phases.len(), 2);
            assert_eq!(
                phases[1].range,
                [Fixed64::from_int(35), Fixed64::from_int(100)]
            );
            assert_eq!(phases[1].modifier.as_deref(), Some("mod_high"));
            assert_eq!(phases[1].on_enter_event.as_deref(), Some("evt_a"));
            assert_eq!(actions.len(), 1);
            assert!(*auto_complete);
            assert_eq!(*auto_complete_at, Some(Fixed64::from_int(100)));
        }
        other => panic!("expected Situation, got {:?}", other),
    }

    let gauge = catalog
        .mechanics
        .iter()
        .find(|m| m.id == "gauge_legacy")
        .expect("legacy gauge");
    match &gauge.archetype {
        MechanicArchetype::Gauge {
            thresholds,
            actions,
            ..
        } => {
            assert_eq!(thresholds[0].on_enter_event.as_deref(), Some("evt_z"));
            assert_eq!(thresholds[1].on_enter_event, None);
            assert_eq!(actions.len(), 1);
        }
        other => panic!("expected Gauge, got {:?}", other),
    }
    let buttons = catalog
        .mechanics
        .iter()
        .find(|m| m.id == "buttons_legacy")
        .expect("legacy button set");
    assert!(matches!(
        buttons.archetype,
        MechanicArchetype::ButtonSet { .. }
    ));

    let mut sim_report = DiagnosticReport::new();
    let rules = build_sim_rules(&catalog, &mut sim_report);
    assert!(
        !sim_report.has_errors(),
        "sim bridge errors: {:?}",
        sim_report.items
    );
    assert_eq!(rules.dynamic_vars.len(), 2);
    assert_eq!(rules.dynamic_vars[0].id.0, 0);
    assert_eq!(rules.dynamic_vars[0].scope, 1);
    assert_eq!(rules.dynamic_vars[1].id.0, 1);
    assert_eq!(rules.dynamic_vars[1].scope, 0);
    assert_eq!(rules.events.len(), 2);
    assert_eq!(rules.events[0].title, "Первое");
    assert_eq!(rules.events[1].title, "Последнее");
    assert_eq!(rules.events[1].options[0].effects.len(), 2);
    assert!(
        rules.events[1].options[0]
            .effects
            .iter()
            .any(|e| matches!(e, EffectRule::AddVar { .. }))
    );
    assert_eq!(rules.events[1].options.len(), 2);
    assert!(
        rules.events[1].options[1]
            .effects
            .iter()
            .any(|e| matches!(e, EffectRule::SetVar { .. }))
    );

    let pool_idx = catalog
        .mechanic_index
        .get("pool_scrap")
        .copied()
        .unwrap_or(0) as u16;
    let pool_rule = rules
        .mechanics
        .iter()
        .find(|m| m.id.0 == pool_idx)
        .expect("pool rule");
    match &pool_rule.kind {
        MechanicKindRule::Pool { actions, .. } => {
            assert_eq!(actions[0].pool_cost, Fixed64::from_int(2));
            assert_eq!(actions[0].treasury_cost, Fixed64::from_int(1));
            assert!(
                actions[0]
                    .effects
                    .iter()
                    .any(|e| matches!(e, EffectRule::AddVar { .. }))
            );
        }
        other => panic!("expected Pool kind, got {:?}", other),
    }
    let council_idx = catalog
        .mechanic_index
        .get("council_main")
        .copied()
        .unwrap_or(0) as u16;
    let council_rule = rules
        .mechanics
        .iter()
        .find(|m| m.id.0 == council_idx)
        .expect("council rule");
    match &council_rule.kind {
        MechanicKindRule::Council { seats, actions, .. } => {
            assert_eq!(seats[0].id, "merchants");
            assert_eq!(seats[1].id, "nobles");
            assert!(seats[1].high_loyalty_modifier.is_some());
            assert_eq!(actions.len(), 2);
            assert!(actions.iter().any(|a| {
                a.effects
                    .iter()
                    .any(|e| matches!(e, EffectRule::AddCouncil { seat_idx: 1, .. }))
            }));
        }
        other => panic!("expected Council kind, got {:?}", other),
    }
    let crisis_idx = catalog
        .mechanic_index
        .get("crisis_main")
        .copied()
        .unwrap_or(0) as u16;
    let crisis_rule = rules
        .mechanics
        .iter()
        .find(|m| m.id.0 == crisis_idx)
        .expect("situation rule");
    match &crisis_rule.kind {
        MechanicKindRule::Situation {
            phases,
            actions,
            auto_complete,
            auto_complete_at,
            ..
        } => {
            assert_eq!(phases[1].on_enter_event.map(|e| e.0), Some(0));
            assert_eq!(actions.len(), 1);
            assert!(*auto_complete);
            assert_eq!(*auto_complete_at, Some(Fixed64::from_int(100)));
        }
        other => panic!("expected Situation kind, got {:?}", other),
    }
    let gauge_idx = catalog
        .mechanic_index
        .get("gauge_legacy")
        .copied()
        .unwrap_or(0) as u16;
    let gauge_rule = rules
        .mechanics
        .iter()
        .find(|m| m.id.0 == gauge_idx)
        .expect("gauge rule");
    match &gauge_rule.kind {
        MechanicKindRule::Gauge { thresholds, .. } => {
            assert_eq!(thresholds[0].on_enter_event.map(|e| e.0), Some(1));
        }
        other => panic!("expected Gauge kind, got {:?}", other),
    }
}

#[test]
fn event_catalog_change_bit_and_absent_events_folder_are_ok() {
    let tmp = TempDir::new("events_bit");
    write_file(tmp.path(), "project.toml", minimal_project_toml());

    let mut r1 = DiagnosticReport::new();
    let vfs1 = VfsRoot::from_project_dir(tmp.path(), &[], &mut r1).unwrap();
    let cat1 = compile_catalog_from_vfs(&vfs1, None, &mut r1);
    assert!(
        !r1.has_errors(),
        "empty events folder must be ok: {:?}",
        r1.items
    );
    assert!(cat1.events.is_empty());

    write_file(
        tmp.path(),
        "game/events/e.dsl",
        r#"
event "e1" {
    title_ru = "Событие"
    desc_ru = "Описание"
    option "ok" {
        label_ru = "Ок"
        effect = { add_treasury = { amount = 1.0 } }
    }
}
"#,
    );

    let mut r2 = DiagnosticReport::new();
    let vfs2 = VfsRoot::from_project_dir(tmp.path(), &[], &mut r2).unwrap();
    let cat2 = compile_catalog_from_vfs(&vfs2, None, &mut r2);
    assert!(!r2.has_errors(), "event compile errors: {:?}", r2.items);
    assert_eq!(cat2.events.len(), 1);
    assert_eq!(
        CatalogChanged::diff(&cat1.category_checksums, &cat2.category_checksums),
        CatalogChanged::EVENTS
    );
    assert_ne!(cat1.revision, cat2.revision);
}

#[test]
fn broken_event_and_dynamic_vars_dsl_reports_diagnostics_without_panic() {
    let tmp = TempDir::new("broken_v2");
    write_file(tmp.path(), "project.toml", minimal_project_toml());
    write_file(
        tmp.path(),
        "game/common/dynamic_vars.dsl",
        r#"
dynamic_vars {
    bad = { scope = "galaxy", default = 1.0 }
}
"#,
    );
    write_file(
        tmp.path(),
        "game/events/semantic.dsl",
        r#"
event "broken_semantic" {
    title_ru = "Без описания"
}
event "broken_semantic_2" {
    title_ru = "Без описания"
    desc_ru = "Описание"
    option = 5
}
"#,
    );
    write_file(
        tmp.path(),
        "game/events/syntax.dsl",
        "event \"broken_syntax\" {\n    title_ru = \"T\"\n    desc_ru = \"D\"\n    option \"x\" { label_ru = \"L\"\n",
    );

    let mut report = DiagnosticReport::new();
    let vfs = VfsRoot::from_project_dir(tmp.path(), &[], &mut report).unwrap();
    let catalog = compile_catalog_from_vfs(&vfs, None, &mut report);
    assert!(report.has_errors());
    assert!(report.items.iter().any(|d| d.code == "DSL_SYNTAX_ERROR"));
    assert!(
        report
            .items
            .iter()
            .any(|d| d.code == "DSL_MISSING_REQUIRED")
    );
    assert!(report.items.iter().any(|d| d.code == "DSL_TYPE_MISMATCH"));
    assert!(
        report
            .items
            .iter()
            .any(|d| d.code == "DSL_VALUE_OUT_OF_RANGE")
    );
    // Событие без обязательного desc_ru отбрасывается, а option = 5 даёт вариант без эффектов.
    assert!(catalog.events.iter().all(|e| e.id != "broken_semantic"));
    let semantic = catalog
        .events
        .iter()
        .find(|e| e.id == "broken_semantic_2")
        .expect("semantic event should still compile");
    assert!(semantic.options.is_empty());
    assert!(catalog.dynamic_vars.is_empty());
}
