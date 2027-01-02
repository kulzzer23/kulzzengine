use core_sim::Fixed64;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use vfs_parser::{
    DiagnosticReport, DslField, DslValue, EntityKind, Span, VfsRoot, atomic_write_text,
    clear_all_autosaves, clear_autosave, compile_catalog_from_vfs_with_overlay,
    create_entity_document, default_fields_for_entity, entity_default_rel_path,
    format_dsl_document, list_autosaves, parse_dsl_document, patch_dsl_entity, validate_entity_id,
    write_autosave,
};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_test_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "kulzzengine_writer_test_{}_{}",
        tag,
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

#[test]
fn validate_entity_id_rules() {
    assert!(validate_entity_id("good_iron").is_ok());
    assert!(validate_entity_id("c01").is_ok());
    assert!(validate_entity_id("0_test_id").is_ok());
    assert!(validate_entity_id(&"a".repeat(64)).is_ok());

    assert!(validate_entity_id("").is_err());
    assert!(validate_entity_id(&"a".repeat(65)).is_err());
    assert!(validate_entity_id("../escape").is_err());
    assert!(validate_entity_id("a/b").is_err());
    assert!(validate_entity_id("a\\b").is_err());
    assert!(validate_entity_id("has space").is_err());
    assert!(validate_entity_id("UpperCase").is_err());
    assert!(validate_entity_id("con").is_err());
    assert!(validate_entity_id("NUL").is_err());
    assert!(validate_entity_id("com1").is_err());
    assert!(validate_entity_id("lpt9").is_err());
}

#[test]
fn patch_dsl_entity_preserves_comments_and_order() {
    let src = "\
# Заголовок товара
good \"good_food\" {
    # Название для интерфейса
    name_ru = \"Продовольствие\"
    category = \"basic\"
    # Старая цена
    base_price = 1.0
    depletable = false
}
# Комментарий в конце файла
";
    let mut diag = DiagnosticReport::new();
    let doc = parse_dsl_document(src, None, &mut diag);
    assert!(
        !diag.has_errors(),
        "initial parse must succeed: {:?}",
        diag.items
    );

    let mut updates = BTreeMap::new();
    updates.insert(
        "base_price".to_string(),
        DslValue::Fixed(Fixed64::from_raw(25_000)),
    );
    updates.insert("note".to_string(), DslValue::String("updated".to_string()));
    let mut remove = BTreeSet::new();
    remove.insert("depletable".to_string());

    let patched = patch_dsl_entity(&doc, EntityKind::Good, "good_food", &updates, &remove)
        .expect("patch must succeed");
    let formatted = format_dsl_document(&patched);

    assert!(formatted.contains("# Заголовок товара"));
    assert!(formatted.contains("# Название для интерфейса"));
    assert!(formatted.contains("# Старая цена"));
    assert!(formatted.contains("# Комментарий в конце файла"));
    assert!(formatted.contains("base_price = 2.5"));
    assert!(formatted.contains("note = \"updated\""));
    assert!(!formatted.contains("depletable"));

    let pos_name = formatted.find("name_ru").expect("name_ru present");
    let pos_cat = formatted.find("category").expect("category present");
    let pos_price = formatted.find("base_price").expect("base_price present");
    let pos_note = formatted.find("note").expect("note present");
    assert!(pos_name < pos_cat && pos_cat < pos_price && pos_price < pos_note);

    // Round-trip re-parse must stay clean.
    let mut diag2 = DiagnosticReport::new();
    let reparsed = parse_dsl_document(&formatted, None, &mut diag2);
    assert!(!diag2.has_errors(), "re-parse errors: {:?}", diag2.items);
    assert_eq!(reparsed.decls.len(), 1);
    assert_eq!(
        reparsed.trailing_comments,
        vec!["# Комментарий в конце файла"]
    );
}

#[test]
fn create_entity_document_for_all_kinds_compiles_with_zero_errors() {
    let root = workspace_root();
    let mut diag = DiagnosticReport::new();
    let vfs = VfsRoot::from_project_dir(&root, &[], &mut diag).expect("mount project VFS");
    assert!(!diag.has_errors());

    let mut overlay: BTreeMap<String, Option<String>> = BTreeMap::new();

    // Good
    let good_fields = default_fields_for_entity(EntityKind::Good, "test_copper", 99);
    let good_doc = create_entity_document(EntityKind::Good, "test_copper", &good_fields);
    overlay.insert(
        entity_default_rel_path(EntityKind::Good, "test_copper").expect("valid path"),
        Some(format_dsl_document(&good_doc)),
    );

    // Country (unused map_owner_id = 99)
    let country_fields = default_fields_for_entity(EntityKind::Country, "c99", 99);
    let country_doc = create_entity_document(EntityKind::Country, "c99", &country_fields);
    overlay.insert(
        entity_default_rel_path(EntityKind::Country, "c99").expect("valid path"),
        Some(format_dsl_document(&country_doc)),
    );

    // Modifier
    let mod_fields = default_fields_for_entity(EntityKind::Modifier, "mod_test_bonus", 99);
    let mod_doc = create_entity_document(EntityKind::Modifier, "mod_test_bonus", &mod_fields);
    overlay.insert(
        entity_default_rel_path(EntityKind::Modifier, "mod_test_bonus").expect("valid path"),
        Some(format_dsl_document(&mod_doc)),
    );

    // PopType
    let pop_fields = default_fields_for_entity(EntityKind::PopType, "pop_scholars", 99);
    let pop_doc = create_entity_document(EntityKind::PopType, "pop_scholars", &pop_fields);
    overlay.insert(
        entity_default_rel_path(EntityKind::PopType, "pop_scholars").expect("valid path"),
        Some(format_dsl_document(&pop_doc)),
    );

    // Mechanic ButtonSet
    let btn_fields = default_fields_for_entity(EntityKind::Mechanic, "mech_test_buttons", 99);
    let btn_doc = create_entity_document(EntityKind::Mechanic, "mech_test_buttons", &btn_fields);
    overlay.insert(
        entity_default_rel_path(EntityKind::Mechanic, "mech_test_buttons").expect("valid path"),
        Some(format_dsl_document(&btn_doc)),
    );

    // Mechanic Gauge
    let mut gauge_fields = default_fields_for_entity(EntityKind::Mechanic, "mech_test_gauge", 99);
    gauge_fields.insert(
        "archetype".to_string(),
        DslValue::String("gauge".to_string()),
    );
    gauge_fields.insert("min".to_string(), DslValue::Fixed(Fixed64::ZERO));
    gauge_fields.insert("max".to_string(), DslValue::Fixed(Fixed64::from_int(100)));
    gauge_fields.insert(
        "initial".to_string(),
        DslValue::Fixed(Fixed64::from_int(50)),
    );
    gauge_fields.insert(
        "monthly_drift".to_string(),
        DslValue::Fixed(Fixed64::from_raw(5_000)),
    );
    gauge_fields.insert(
        "thresholds".to_string(),
        DslValue::List(vec![DslValue::Block(vec![
            DslField {
                leading_comments: Vec::new(),
                key: "id".to_string(),
                value: DslValue::String("low".to_string()),
                span: Span::default(),
            },
            DslField {
                leading_comments: Vec::new(),
                key: "name_ru".to_string(),
                value: DslValue::String("Низкий".to_string()),
                span: Span::default(),
            },
            DslField {
                leading_comments: Vec::new(),
                key: "min".to_string(),
                value: DslValue::Fixed(Fixed64::ZERO),
                span: Span::default(),
            },
            DslField {
                leading_comments: Vec::new(),
                key: "max".to_string(),
                value: DslValue::Fixed(Fixed64::from_int(25)),
                span: Span::default(),
            },
        ])]),
    );
    let gauge_doc = create_entity_document(EntityKind::Mechanic, "mech_test_gauge", &gauge_fields);
    overlay.insert(
        entity_default_rel_path(EntityKind::Mechanic, "mech_test_gauge").expect("valid path"),
        Some(format_dsl_document(&gauge_doc)),
    );

    let mut cat_diag = DiagnosticReport::new();
    let catalog = compile_catalog_from_vfs_with_overlay(&vfs, None, &overlay, &mut cat_diag);
    assert!(
        !cat_diag.has_errors(),
        "expected 0 errors for generated entities, got: {:?}",
        cat_diag.items
    );
    assert!(catalog.good_index.contains_key("test_copper"));
    assert!(catalog.country_index.contains_key("c99"));
    assert!(catalog.modifier_index.contains_key("mod_test_bonus"));
    assert!(catalog.pop_type_index.contains_key("pop_scholars"));
    assert!(catalog.mechanic_index.contains_key("mech_test_buttons"));
    assert!(catalog.mechanic_index.contains_key("mech_test_gauge"));
}

#[test]
fn atomic_write_and_autosave_roundtrip() {
    let dir = temp_test_dir("autosave");

    let target = dir.join("nested").join("sample.dsl");
    atomic_write_text(&target, "first version").expect("first write");
    assert_eq!(fs::read_to_string(&target).expect("read"), "first version");
    atomic_write_text(&target, "second version").expect("overwrite");
    assert_eq!(
        fs::read_to_string(&target).expect("read2"),
        "second version"
    );

    // Traversal must be rejected.
    assert!(write_autosave(&dir, "../evil.dsl", "nope").is_err());

    write_autosave(&dir, "common/goods/iron.dsl", "good \"iron\" {}").expect("autosave write");
    write_autosave(&dir, "common/defines.dsl", "defines {}").expect("autosave write 2");

    let list = list_autosaves(&dir).expect("list autosaves");
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].rel_path, "common/defines.dsl");
    assert_eq!(list[1].rel_path, "common/goods/iron.dsl");
    assert_eq!(list[1].content, "good \"iron\" {}");

    clear_autosave(&dir, "common/defines.dsl").expect("clear one");
    let list_after = list_autosaves(&dir).expect("list after clear");
    assert_eq!(list_after.len(), 1);

    clear_all_autosaves(&dir).expect("clear all");
    assert!(list_autosaves(&dir).expect("list empty").is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn overlay_delete_catches_broken_reference_before_disk_write() {
    let root = workspace_root();
    let mut diag = DiagnosticReport::new();
    let vfs = VfsRoot::from_project_dir(&root, &[], &mut diag).expect("mount project VFS");
    assert!(!diag.has_errors());

    let mut overlay = BTreeMap::new();
    overlay.insert("common/goods/food.dsl".to_string(), None);

    let mut check = DiagnosticReport::new();
    let _ = compile_catalog_from_vfs_with_overlay(&vfs, None, &overlay, &mut check);
    assert!(
        check.has_errors(),
        "deleting referenced good_food must produce a validation error in overlay"
    );
}
