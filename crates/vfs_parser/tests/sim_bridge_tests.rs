use core_sim::{CsrGraph, Fixed64, WorldState};
use std::collections::BTreeMap;
use std::path::PathBuf;
use vfs_parser::{
    DiagnosticReport, VfsRoot, build_sim_rules, compile_catalog_from_vfs,
    compile_catalog_from_vfs_with_overlay, configure_world_from_catalog, load_map_from_vfs,
};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn build_sim_rules_base_project_and_smoke_12_months() {
    let mut report = DiagnosticReport::new();
    let vfs = VfsRoot::from_project_dir(&workspace_root(), &[], &mut report)
        .expect("workspace VFS should mount");
    let entry_map = vfs.manifest.simulation.entry_map.clone();
    let map = load_map_from_vfs(&vfs, &entry_map, &mut report).expect("mirror_basin should load");
    let catalog = compile_catalog_from_vfs(&vfs, Some(&map), &mut report);
    let rules = build_sim_rules(&catalog, &mut report);

    assert!(
        !report.has_errors(),
        "unexpected errors: {:?}",
        report.items
    );
    assert!(
        !report.has_warnings(),
        "unexpected warnings: {:?}",
        report.items
    );
    assert_eq!(rules.defines.days_per_month, 30);
    assert_eq!(rules.goods.len(), 3);
    assert_eq!(rules.pop_types.len(), 3);
    assert_eq!(rules.modifiers.len(), 3);
    assert_eq!(rules.mechanics.len(), 5);
    assert_eq!(rules.events.len(), 2);
    assert_eq!(rules.dynamic_vars.len(), 2);
    assert_eq!(rules.unit_types.len(), 3);
    assert_eq!(rules.tactics.len(), 3);

    // Deterministic hash
    let mut r2 = DiagnosticReport::new();
    let rules2 = build_sim_rules(&catalog, &mut r2);
    assert_eq!(rules.compute_hash(), rules2.compute_hash());

    let edges: Vec<(u32, u32, Fixed64, u32)> = map
        .adjacency_edges
        .iter()
        .map(|e| (e.a, e.b, Fixed64::from_raw(e.cost_raw), e.flags))
        .collect();
    let graph = CsrGraph::from_edges(map.definitions.len(), &edges);
    let owners = map.definitions.iter().map(|d| d.owner_id).collect();
    let taxes = map
        .definitions
        .iter()
        .map(|d| Fixed64::from_raw(d.base_tax))
        .collect();
    let mut world = WorldState::from_map_data(map.definitions.len(), 6, owners, taxes, graph, 42);
    configure_world_from_catalog(&mut world, &map, &catalog, rules).unwrap();

    for _ in 0..360 {
        world.step_day();
    }
    assert_eq!(world.ledger.last_mismatch, None);
    assert_eq!(world.pops.wealth_ledger.last_mismatch, None);
    assert_eq!(world.pops.last_cross_ledger_mismatch, None);
}

#[test]
fn build_sim_rules_with_test_mod_has_four_goods_and_override() {
    let mut report = DiagnosticReport::new();
    let vfs = VfsRoot::from_project_dir(&workspace_root(), &["test_mod".to_string()], &mut report)
        .expect("workspace VFS with test_mod should mount");
    let entry_map = vfs.manifest.simulation.entry_map.clone();
    let map = load_map_from_vfs(&vfs, &entry_map, &mut report).expect("mirror_basin should load");
    let catalog = compile_catalog_from_vfs(&vfs, Some(&map), &mut report);
    let rules = build_sim_rules(&catalog, &mut report);

    assert!(
        !report.has_errors(),
        "unexpected errors: {:?}",
        report.items
    );
    assert_eq!(rules.goods.len(), 4);
    assert_eq!(rules.defines.default_tax_rate, Fixed64::from_raw(3_000));

    let &mod_idx = catalog
        .modifier_index
        .get("mod_stability_high")
        .expect("mod_stability_high must exist");
    let mod_rule = &rules.modifiers[mod_idx as usize];
    assert_eq!(mod_rule.bundle.tax_income_mult, Fixed64::from_raw(2_000));
    assert_eq!(mod_rule.bundle.pop_growth_mult, Fixed64::from_raw(800));
    assert_eq!(mod_rule.bundle.stability_drift, Fixed64::from_raw(4_000));
}

#[test]
fn war_exhaustion_module_config_is_loaded_and_applied() {
    let mut report = DiagnosticReport::new();
    let vfs = VfsRoot::from_project_dir(&workspace_root(), &[], &mut report)
        .expect("workspace VFS should mount");
    let catalog = compile_catalog_from_vfs(&vfs, None, &mut report);
    assert!(
        !report.has_errors(),
        "unexpected errors: {:?}",
        report.items
    );
    let config = catalog
        .module_configs
        .iter()
        .find(|config| config.slug == "war_exhaustion")
        .expect("war_exhaustion module config");
    assert_eq!(config.values.len(), 7);

    let entry_map = vfs.manifest.simulation.entry_map.clone();
    let map = load_map_from_vfs(&vfs, &entry_map, &mut report).expect("map should load");
    let rules = build_sim_rules(&catalog, &mut report);
    let graph = CsrGraph::from_edges(
        map.definitions.len(),
        &map.adjacency_edges
            .iter()
            .map(|edge| (edge.a, edge.b, Fixed64::from_raw(edge.cost_raw), edge.flags))
            .collect::<Vec<_>>(),
    );
    let owners = map.definitions.iter().map(|def| def.owner_id).collect();
    let taxes = map
        .definitions
        .iter()
        .map(|def| Fixed64::from_raw(def.base_tax))
        .collect();
    let mut world = WorldState::from_map_data(map.definitions.len(), 6, owners, taxes, graph, 42);
    configure_world_from_catalog(&mut world, &map, &catalog, rules).unwrap();
    let read = core_sim::sdk::WorldRead::from_core(&world.core);
    let panels = world
        .modules
        .export_all_panels(core_sim::CountryId(1), &read);
    let panel = panels
        .iter()
        .find(|panel| panel.slug == "war_exhaustion")
        .expect("panel");
    let button_cost = panel
        .items
        .iter()
        .find_map(|item| match item {
            core_sim::sdk::UiModuleItem::Button { cost_text, .. } => Some(cost_text.as_str()),
            _ => None,
        })
        .unwrap_or("");
    assert!(button_cost.contains("25"));
}

#[test]
fn invalid_module_config_reports_without_panic() {
    let mut report = DiagnosticReport::new();
    let vfs = VfsRoot::from_project_dir(&workspace_root(), &[], &mut report)
        .expect("workspace VFS should mount");
    let mut overlay = BTreeMap::new();
    overlay.insert(
        "common/modules/war_exhaustion.dsl".to_string(),
        Some("module \"war_exhaustion\" { monthly_decay = 101.0 unknown_field = 1 }".to_string()),
    );
    let catalog = compile_catalog_from_vfs_with_overlay(&vfs, None, &overlay, &mut report);
    assert!(!catalog.module_configs.is_empty());
    assert!(
        report
            .items
            .iter()
            .any(|diagnostic| diagnostic.code == "MODULE_FIELD_RANGE"
                || diagnostic.code == "MODULE_UNKNOWN_FIELD")
    );
}
