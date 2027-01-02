//! Автогенерируемый редактор сущностей из `SchemaRegistry` (`1 сущность = 1 файл`).
//!
//! Строго без `f32`/`f64` для `Fixed64`: все дробные поля редактируются через строковые
//! буферы и `vfs_parser::parse_fixed64`. Правки отправляются в `DirtyQueue`.

use crate::types::{DirtySummaryRow, EntityPatchRequest};
use core_sim::Fixed64;
use std::collections::{BTreeMap, BTreeSet};
use vfs_parser::{
    CompiledCatalog, DeclarativeEffect, DslDecl, DslField, DslValue, EnabledFor, EntityKind,
    FieldKind, FieldSpec, GaugeThresholdDef, MechanicActionDef, MechanicArchetype, SchemaRegistry,
    Span, format_fixed64, parse_fixed64,
};

/// Редактируемый порог шкалы `Gauge`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ThresholdForm {
    id: String,
    name_ru: String,
    min: String,
    max: String,
    modifier: String,
}

/// Редактируемый эффект действия механики.
#[derive(Clone, Debug, PartialEq, Eq)]
struct EffectForm {
    kind: String,
    target: String,
    modifier: String,
    amount: String,
    days: String,
}

/// Редактируемое действие/указ внутри `Gauge` или `ButtonSet`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ActionForm {
    id: String,
    name_ru: String,
    cooldown_days: String,
    cost: Vec<(String, String)>,
    effects: Vec<EffectForm>,
}

/// Внутреннее состояние формы одной выбранной сущности.
#[derive(Clone, Debug, Default)]
pub struct EntityFormState {
    loaded_key: Option<(EntityKind, String)>,
    loaded_revision: u64,
    pub rel_path: String,
    pub source_layer: String,
    strings: BTreeMap<String, String>,
    bools: BTreeMap<String, bool>,
    colors: BTreeMap<String, [u8; 3]>,
    ref_lists: BTreeMap<String, Vec<String>>,
    enabled_for_all: bool,
    maps: BTreeMap<String, Vec<(String, String)>>,
    map_add_key: BTreeMap<String, String>,
    ref_add_val: BTreeMap<String, String>,
    thresholds: Vec<ThresholdForm>,
    actions: Vec<ActionForm>,
    pub dirty: bool,
    pub validation_error: Option<String>,
}

impl EntityFormState {
    pub fn reset_loaded(&mut self) {
        self.loaded_key = None;
        self.dirty = false;
        self.validation_error = None;
    }

    fn ensure_loaded(
        &mut self,
        kind: EntityKind,
        id: &str,
        catalog: &CompiledCatalog,
        catalog_revision: u64,
    ) {
        let key = (kind, id.to_string());
        if self.loaded_key.as_ref() == Some(&key)
            && (self.dirty || self.loaded_revision == catalog_revision)
        {
            return;
        }
        *self = Self::from_catalog(kind, id, catalog, catalog_revision);
    }

    fn from_catalog(
        kind: EntityKind,
        id: &str,
        catalog: &CompiledCatalog,
        catalog_revision: u64,
    ) -> Self {
        let mut s = Self {
            loaded_key: Some((kind, id.to_string())),
            loaded_revision: catalog_revision,
            enabled_for_all: true,
            ..Default::default()
        };

        match kind {
            EntityKind::Defines => {
                let d = &catalog.defines;
                s.rel_path = if d.source_path.is_empty() {
                    "common/defines.dsl".to_string()
                } else {
                    d.source_path.clone()
                };
                s.source_layer = d.source_layer.clone();
                s.strings
                    .insert("days_per_month".to_string(), d.days_per_month.to_string());
                s.strings.insert(
                    "default_tax_rate".to_string(),
                    format_fixed64(d.default_tax_rate),
                );
                s.strings
                    .insert("max_tax_rate".to_string(), format_fixed64(d.max_tax_rate));
                s.strings.insert(
                    "starting_treasury".to_string(),
                    format_fixed64(d.starting_treasury),
                );
            }
            EntityKind::Building => {
                if let Some(b) = catalog.buildings.iter().find(|b| b.id == id) {
                    s.rel_path = b.source_path.clone();
                    s.source_layer = b.source_layer.clone();
                    s.strings.insert("name_ru".to_string(), b.name_ru.clone());
                    s.strings.insert("category".to_string(), b.category.clone());
                    s.strings.insert(
                        "build_cost_treasury".to_string(),
                        format_fixed64(b.build_cost_treasury),
                    );
                    s.strings.insert(
                        "upkeep_treasury".to_string(),
                        format_fixed64(b.upkeep_treasury),
                    );
                    s.strings
                        .insert("max_level".to_string(), b.max_level.to_string());
                    s.maps.insert(
                        "build_cost_goods".to_string(),
                        b.build_cost_goods
                            .iter()
                            .map(|(k, v)| (k.clone(), format_fixed64(*v)))
                            .collect(),
                    );
                    s.maps.insert(
                        "inputs".to_string(),
                        b.inputs
                            .iter()
                            .map(|(k, v)| (k.clone(), format_fixed64(*v)))
                            .collect(),
                    );
                    s.maps.insert(
                        "outputs".to_string(),
                        b.outputs
                            .iter()
                            .map(|(k, v)| (k.clone(), format_fixed64(*v)))
                            .collect(),
                    );
                }
            }
            EntityKind::Country => {
                if let Some(c) = catalog.countries.iter().find(|c| c.id == id) {
                    s.rel_path = c.source_path.clone();
                    s.source_layer = c.source_layer.clone();
                    s.strings
                        .insert("map_owner_id".to_string(), c.map_owner_id.to_string());
                    s.strings.insert("name_ru".to_string(), c.name_ru.clone());
                    s.colors.insert("color".to_string(), c.color);
                    s.strings.insert(
                        "starting_treasury".to_string(),
                        format_fixed64(c.starting_treasury),
                    );
                    s.strings
                        .insert("tax_rate".to_string(), format_fixed64(c.tax_rate));
                }
            }
            EntityKind::Good => {
                if let Some(g) = catalog.goods.iter().find(|g| g.id == id) {
                    s.rel_path = g.source_path.clone();
                    s.source_layer = g.source_layer.clone();
                    s.strings.insert("name_ru".to_string(), g.name_ru.clone());
                    s.strings.insert("category".to_string(), g.category.clone());
                    s.strings
                        .insert("base_price".to_string(), format_fixed64(g.base_price));
                    s.bools.insert("depletable".to_string(), g.depletable);
                }
            }
            EntityKind::PopType => {
                if let Some(p) = catalog.pop_types.iter().find(|p| p.id == id) {
                    s.rel_path = p.source_path.clone();
                    s.source_layer = p.source_layer.clone();
                    s.strings.insert("name_ru".to_string(), p.name_ru.clone());
                    s.strings.insert("strata".to_string(), p.strata.clone());
                    s.colors.insert("color".to_string(), p.color);
                    s.strings.insert(
                        "political_weight".to_string(),
                        format_fixed64(p.political_weight),
                    );
                    s.strings
                        .insert("literacy_base".to_string(), format_fixed64(p.literacy_base));
                    s.strings.insert(
                        "tax_efficiency".to_string(),
                        format_fixed64(p.tax_efficiency),
                    );
                    s.maps.insert(
                        "needs".to_string(),
                        p.needs
                            .iter()
                            .map(|(k, v)| (k.clone(), format_fixed64(*v)))
                            .collect(),
                    );
                    s.ref_lists
                        .insert("can_promote_to".to_string(), p.can_promote_to.clone());
                    s.strings.insert(
                        "modifier_when_happy".to_string(),
                        p.modifier_when_happy.clone().unwrap_or_default(),
                    );
                }
            }
            EntityKind::Modifier => {
                if let Some(m) = catalog.modifiers.iter().find(|m| m.id == id) {
                    s.rel_path = m.source_path.clone();
                    s.source_layer = m.source_layer.clone();
                    s.strings.insert("name_ru".to_string(), m.name_ru.clone());
                    s.maps.insert(
                        "effects".to_string(),
                        m.effects
                            .iter()
                            .map(|(k, v)| (k.clone(), format_fixed64(*v)))
                            .collect(),
                    );
                }
            }
            EntityKind::Mechanic => {
                if let Some(m) = catalog.mechanics.iter().find(|m| m.id == id) {
                    s.rel_path = m.source_path.clone();
                    s.source_layer = m.source_layer.clone();
                    s.strings.insert("name_ru".to_string(), m.name_ru.clone());
                    s.strings.insert("ui_slot".to_string(), m.ui_slot.clone());
                    match &m.enabled_for {
                        EnabledFor::All => {
                            s.enabled_for_all = true;
                            s.ref_lists.insert("enabled_for".to_string(), Vec::new());
                        }
                        EnabledFor::Countries(list) => {
                            s.enabled_for_all = false;
                            s.ref_lists.insert("enabled_for".to_string(), list.clone());
                        }
                    }
                    match &m.archetype {
                        MechanicArchetype::Gauge {
                            min,
                            max,
                            initial,
                            monthly_drift,
                            thresholds,
                            actions,
                        } => {
                            s.strings
                                .insert("archetype".to_string(), "gauge".to_string());
                            s.strings.insert("min".to_string(), format_fixed64(*min));
                            s.strings.insert("max".to_string(), format_fixed64(*max));
                            s.strings
                                .insert("initial".to_string(), format_fixed64(*initial));
                            s.strings.insert(
                                "monthly_drift".to_string(),
                                format_fixed64(*monthly_drift),
                            );
                            s.thresholds = thresholds.iter().map(threshold_to_form).collect();
                            s.actions = actions.iter().map(action_to_form).collect();
                        }
                        MechanicArchetype::Pool {
                            min,
                            max,
                            initial,
                            monthly_income,
                            actions,
                        } => {
                            s.strings
                                .insert("archetype".to_string(), "pool".to_string());
                            s.strings.insert("min".to_string(), format_fixed64(*min));
                            s.strings.insert("max".to_string(), format_fixed64(*max));
                            s.strings
                                .insert("initial".to_string(), format_fixed64(*initial));
                            s.strings.insert(
                                "monthly_income".to_string(),
                                format_fixed64(*monthly_income),
                            );
                            s.actions = actions.iter().map(action_to_form).collect();
                        }
                        MechanicArchetype::ButtonSet { actions } => {
                            s.strings
                                .insert("archetype".to_string(), "button_set".to_string());
                            s.actions = actions.iter().map(action_to_form).collect();
                        }
                        MechanicArchetype::Council {
                            initial_influence,
                            initial_loyalty,
                            actions,
                            ..
                        } => {
                            s.strings
                                .insert("archetype".to_string(), "council".to_string());
                            s.strings.insert(
                                "initial_influence".to_string(),
                                format_fixed64(*initial_influence),
                            );
                            s.strings.insert(
                                "initial_loyalty".to_string(),
                                format_fixed64(*initial_loyalty),
                            );
                            s.actions = actions.iter().map(action_to_form).collect();
                        }
                        MechanicArchetype::Situation {
                            min,
                            max,
                            initial,
                            monthly_drift,
                            actions,
                            auto_complete,
                            auto_complete_at,
                            ..
                        } => {
                            s.strings
                                .insert("archetype".to_string(), "situation".to_string());
                            s.strings.insert("min".to_string(), format_fixed64(*min));
                            s.strings.insert("max".to_string(), format_fixed64(*max));
                            s.strings
                                .insert("initial".to_string(), format_fixed64(*initial));
                            s.strings.insert(
                                "monthly_drift".to_string(),
                                format_fixed64(*monthly_drift),
                            );
                            s.bools.insert("auto_complete".to_string(), *auto_complete);
                            if let Some(at) = auto_complete_at {
                                s.strings
                                    .insert("auto_complete_at".to_string(), format_fixed64(*at));
                            }
                            s.actions = actions.iter().map(action_to_form).collect();
                        }
                    }
                }
            }
        }
        s
    }

    fn build_patch(&self, kind: EntityKind, id: &str) -> Result<EntityPatchRequest, String> {
        let registry = SchemaRegistry::builtin();
        let spec = registry
            .entity_schema(kind)
            .ok_or_else(|| format!("Схема для {} не найдена", kind.as_str()))?;

        let mut updates: BTreeMap<String, DslValue> = BTreeMap::new();
        let mut remove_keys: BTreeSet<String> = BTreeSet::new();

        let mechanic_archetype = if kind == EntityKind::Mechanic {
            self.strings
                .get("archetype")
                .cloned()
                .unwrap_or_else(|| "gauge".to_string())
        } else {
            String::new()
        };

        for field_spec in spec.fields {
            if kind == EntityKind::Mechanic
                && !mechanic_field_applies_to(&mechanic_archetype, field_spec.key)
            {
                remove_keys.insert(field_spec.key.to_string());
                continue;
            }

            match field_spec.kind {
                FieldKind::String | FieldKind::LocKey | FieldKind::Enum(_) => {
                    let val = self
                        .strings
                        .get(field_spec.key)
                        .cloned()
                        .unwrap_or_default();
                    updates.insert(field_spec.key.to_string(), DslValue::String(val));
                }
                FieldKind::Ref(_) => {
                    let val = self
                        .strings
                        .get(field_spec.key)
                        .cloned()
                        .unwrap_or_default();
                    if val.trim().is_empty() && !field_spec.required {
                        remove_keys.insert(field_spec.key.to_string());
                    } else {
                        updates.insert(field_spec.key.to_string(), DslValue::String(val));
                    }
                }
                FieldKind::Int { min, max } => {
                    let raw = self
                        .strings
                        .get(field_spec.key)
                        .map(String::as_str)
                        .unwrap_or("0")
                        .trim();
                    let parsed = raw.parse::<i64>().map_err(|_| {
                        format!("Поле '{}': нецелое число '{}'", field_spec.label_ru, raw)
                    })?;
                    if let Some(lo) = min
                        && parsed < lo
                    {
                        return Err(format!(
                            "Поле '{}': {} < минимума {}",
                            field_spec.label_ru, parsed, lo
                        ));
                    }
                    if let Some(hi) = max
                        && parsed > hi
                    {
                        return Err(format!(
                            "Поле '{}': {} > максимума {}",
                            field_spec.label_ru, parsed, hi
                        ));
                    }
                    updates.insert(field_spec.key.to_string(), DslValue::Int(parsed));
                }
                FieldKind::Fixed { min_raw, max_raw } => {
                    let raw = self
                        .strings
                        .get(field_spec.key)
                        .map(String::as_str)
                        .unwrap_or("0")
                        .trim();
                    // Пустое необязательное поле не пишем в `.dsl` вовсе.
                    if raw.is_empty() && !field_spec.required {
                        remove_keys.insert(field_spec.key.to_string());
                        continue;
                    }
                    let parsed = parse_fixed64(raw).map_err(|err| {
                        format!(
                            "Поле '{}': некорректный Fixed64 '{}': {}",
                            field_spec.label_ru, raw, err
                        )
                    })?;
                    if let Some(lo) = min_raw
                        && parsed.raw() < lo
                    {
                        return Err(format!(
                            "Поле '{}': {} < минимума {}",
                            field_spec.label_ru,
                            format_fixed64(parsed),
                            format_fixed64(Fixed64::from_raw(lo))
                        ));
                    }
                    if let Some(hi) = max_raw
                        && parsed.raw() > hi
                    {
                        return Err(format!(
                            "Поле '{}': {} > максимума {}",
                            field_spec.label_ru,
                            format_fixed64(parsed),
                            format_fixed64(Fixed64::from_raw(hi))
                        ));
                    }
                    updates.insert(field_spec.key.to_string(), DslValue::Fixed(parsed));
                }
                FieldKind::Bool => {
                    let b = self.bools.get(field_spec.key).copied().unwrap_or(false);
                    updates.insert(field_spec.key.to_string(), DslValue::Bool(b));
                }
                FieldKind::ColorRgb => {
                    let rgb = self
                        .colors
                        .get(field_spec.key)
                        .copied()
                        .unwrap_or([120, 120, 120]);
                    updates.insert(
                        field_spec.key.to_string(),
                        DslValue::List(vec![
                            DslValue::Int(rgb[0] as i64),
                            DslValue::Int(rgb[1] as i64),
                            DslValue::Int(rgb[2] as i64),
                        ]),
                    );
                }
                FieldKind::RefList(_) => {
                    if field_spec.key == "enabled_for" && self.enabled_for_all {
                        updates.insert(
                            field_spec.key.to_string(),
                            DslValue::String("all".to_string()),
                        );
                    } else {
                        let list = self
                            .ref_lists
                            .get(field_spec.key)
                            .cloned()
                            .unwrap_or_default();
                        updates.insert(
                            field_spec.key.to_string(),
                            DslValue::List(list.into_iter().map(DslValue::String).collect()),
                        );
                    }
                }
                FieldKind::MapRefToFixed { .. } => {
                    let rows = self
                        .maps
                        .get(field_spec.key)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]);
                    let mut fields = Vec::with_capacity(rows.len());
                    for (k, v_str) in rows {
                        let kt = k.trim();
                        if kt.is_empty() {
                            continue;
                        }
                        let val = parse_fixed64(v_str.trim()).map_err(|err| {
                            format!(
                                "В '{}' ключ '{}': некорректный Fixed64 '{}': {}",
                                field_spec.label_ru, kt, v_str, err
                            )
                        })?;
                        fields.push(DslField {
                            leading_comments: Vec::new(),
                            key: kt.to_string(),
                            value: DslValue::Fixed(val),
                            span: Span::default(),
                        });
                    }
                    updates.insert(field_spec.key.to_string(), DslValue::Block(fields));
                }
                FieldKind::NestedBlock => {
                    if field_spec.key == "thresholds" {
                        let mut list = Vec::with_capacity(self.thresholds.len());
                        for t in &self.thresholds {
                            list.push(threshold_from_form(t)?);
                        }
                        updates.insert("thresholds".to_string(), DslValue::List(list));
                    } else if field_spec.key == "actions" {
                        let mut list = Vec::with_capacity(self.actions.len());
                        for a in &self.actions {
                            list.push(action_from_form(a)?);
                        }
                        updates.insert("actions".to_string(), DslValue::List(list));
                    }
                }
            }
        }

        // Проверяем через SchemaRegistry в памяти перед постановкой в DirtyQueue.
        let mut decl_fields = Vec::new();
        for (k, v) in &updates {
            decl_fields.push(DslField {
                leading_comments: Vec::new(),
                key: k.clone(),
                value: v.clone(),
                span: Span::default(),
            });
        }
        let dummy_decl = DslDecl {
            leading_comments: Vec::new(),
            kind: kind.as_str().to_string(),
            id: if kind.is_singleton() {
                None
            } else {
                Some(id.to_string())
            },
            fields: decl_fields,
            span: Span::default(),
        };
        let mut diag = vfs_parser::DiagnosticReport::new();
        registry.validate_decl(&dummy_decl, None, &mut diag);
        if let Some(first_err) = diag
            .items
            .iter()
            .find(|d| d.severity == vfs_parser::Severity::Error)
        {
            return Err(first_err.message.clone());
        }

        Ok(EntityPatchRequest {
            kind,
            id: id.to_string(),
            rel_path: self.rel_path.clone(),
            updates,
            remove_keys,
            is_new: false,
        })
    }
}

/// Действия, возвращённые панелью `Редактор сущностей`.
#[derive(Default)]
pub struct EntityEditorOutput {
    pub stage_patch: Option<EntityPatchRequest>,
    pub stage_delete: Option<(EntityKind, String, String)>,
    pub reset_mod_override: Option<(EntityKind, String, String)>,
}

/// Отрисовывает авто-форму выбранной сущности.
pub fn draw_entity_editor(
    ui: &mut egui::Ui,
    state: &mut EntityFormState,
    selected: Option<(EntityKind, String)>,
    catalog: &CompiledCatalog,
    catalog_revision: u64,
    dirty_entries: &[DirtySummaryRow],
) -> EntityEditorOutput {
    let mut out = EntityEditorOutput::default();
    let Some((kind, id)) = selected else {
        ui.vertical_centered(|ui| {
            ui.add_space(32.0);
            ui.heading("Выберите сущность в навигаторе слева");
            ui.label("Или нажмите «+ Создать» для добавления нового файла (1 сущность = 1 файл).");
        });
        return out;
    };

    state.ensure_loaded(kind, &id, catalog, catalog_revision);

    let registry = SchemaRegistry::builtin();
    let Some(spec) = registry.entity_schema(kind) else {
        ui.label("Схема для выбранного типа сущности не найдена.");
        return out;
    };

    let is_mod_override = state.source_layer != "base"
        && state.source_layer != "builtin"
        && !state.source_layer.is_empty();
    let has_dirty_draft = dirty_entries.iter().any(|d| d.rel_path == state.rel_path);

    // Заголовок и источник.
    ui.horizontal_wrapped(|ui| {
        ui.heading(format!("{} «{}»", spec.label_ru, id));
        let layer_color = if is_mod_override {
            egui::Color32::from_rgb(235, 185, 80)
        } else {
            egui::Color32::from_rgb(130, 190, 235)
        };
        ui.label(
            egui::RichText::new(format!("[{}]", state.source_layer))
                .color(layer_color)
                .monospace(),
        );
        if has_dirty_draft {
            ui.label(
                egui::RichText::new("● есть черновик в очереди")
                    .color(egui::Color32::from_rgb(240, 190, 80)),
            );
        }
    });
    ui.label(
        egui::RichText::new(format!("Файл: {}", state.rel_path))
            .monospace()
            .color(egui::Color32::from_gray(170)),
    );
    ui.label(spec.description_ru);

    // Кнопки управления черновиком сущности.
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        let btn_label = if state.dirty {
            "Применить в черновик ●"
        } else {
            "Применить в черновик"
        };
        if ui.button(btn_label).clicked() {
            match state.build_patch(kind, &id) {
                Ok(patch) => {
                    state.validation_error = None;
                    state.dirty = false;
                    out.stage_patch = Some(patch);
                }
                Err(err) => {
                    state.validation_error = Some(err);
                }
            }
        }
        if ui.button("Сбросить форму").clicked() {
            *state = EntityFormState::from_catalog(kind, &id, catalog, catalog_revision);
        }
        if is_mod_override && ui.button("Сбросить к базе").clicked() {
            out.reset_mod_override = Some((kind, id.clone(), state.rel_path.clone()));
        }
        if !kind.is_singleton() && ui.button("Удалить").clicked() {
            out.stage_delete = Some((kind, id.clone(), state.rel_path.clone()));
        }
    });

    if let Some(err) = &state.validation_error {
        ui.colored_label(
            egui::Color32::from_rgb(240, 100, 100),
            format!("Ошибка: {err}"),
        );
    }

    let refs = find_incoming_references(kind, &id, catalog);
    if !refs.is_empty() && !kind.is_singleton() {
        ui.colored_label(
            egui::Color32::from_rgb(230, 185, 95),
            format!("На сущность ссылаются: {}", refs.join(", ")),
        );
    }

    ui.separator();

    let mechanic_archetype = if kind == EntityKind::Mechanic {
        state
            .strings
            .get("archetype")
            .cloned()
            .unwrap_or_else(|| "gauge".to_string())
    } else {
        String::new()
    };

    egui::ScrollArea::vertical()
        .id_salt("entity_editor_scroll")
        .show(ui, |ui| {
            for field_spec in spec.fields {
                if kind == EntityKind::Mechanic
                    && !mechanic_field_applies_to(&mechanic_archetype, field_spec.key)
                {
                    continue;
                }
                draw_field_control(ui, state, field_spec, catalog, &registry);
                ui.add_space(4.0);
            }
        });

    out
}

fn draw_field_control(
    ui: &mut egui::Ui,
    state: &mut EntityFormState,
    spec: &FieldSpec,
    catalog: &CompiledCatalog,
    registry: &SchemaRegistry,
) {
    let label = if spec.required {
        format!("{} *", spec.label_ru)
    } else {
        spec.label_ru.to_string()
    };

    match spec.kind {
        FieldKind::String | FieldKind::LocKey => {
            ui.horizontal(|ui| {
                ui.label(&label).on_hover_text(spec.description_ru);
                let buf = state.strings.entry(spec.key.to_string()).or_default();
                if ui.text_edit_singleline(buf).changed() {
                    state.dirty = true;
                }
            });
        }
        FieldKind::Int { .. } => {
            ui.horizontal(|ui| {
                ui.label(&label).on_hover_text(spec.description_ru);
                let buf = state.strings.entry(spec.key.to_string()).or_default();
                if ui
                    .add(egui::TextEdit::singleline(buf).desired_width(140.0))
                    .changed()
                {
                    state.dirty = true;
                }
            });
        }
        FieldKind::Fixed { .. } => {
            ui.horizontal(|ui| {
                ui.label(&label).on_hover_text(spec.description_ru);
                let buf = state.strings.entry(spec.key.to_string()).or_default();
                if ui
                    .add(egui::TextEdit::singleline(buf).desired_width(140.0))
                    .changed()
                {
                    state.dirty = true;
                }
                // Пустое необязательное поле — это «не задано», а не ошибка формата.
                if !(buf.trim().is_empty() && !spec.required) && parse_fixed64(buf.trim()).is_err()
                {
                    ui.colored_label(egui::Color32::from_rgb(240, 100, 100), "неверный Fixed64");
                }
            });
        }
        FieldKind::Bool => {
            let val = state.bools.entry(spec.key.to_string()).or_default();
            if ui
                .checkbox(val, &label)
                .on_hover_text(spec.description_ru)
                .changed()
            {
                state.dirty = true;
            }
        }
        FieldKind::ColorRgb => {
            ui.horizontal(|ui| {
                ui.label(&label).on_hover_text(spec.description_ru);
                let rgb = state
                    .colors
                    .entry(spec.key.to_string())
                    .or_insert([120, 120, 120]);
                if ui.color_edit_button_srgb(rgb).changed() {
                    state.dirty = true;
                }
                ui.monospace(format!("[{}, {}, {}]", rgb[0], rgb[1], rgb[2]));
            });
        }
        FieldKind::Enum(options) => {
            ui.horizontal(|ui| {
                ui.label(&label).on_hover_text(spec.description_ru);
                let cur = state.strings.entry(spec.key.to_string()).or_default();
                egui::ComboBox::from_id_salt(("enum", spec.key))
                    .selected_text(cur.as_str())
                    .show_ui(ui, |ui| {
                        for &opt in options {
                            if ui.selectable_label(cur == opt, opt).clicked() {
                                *cur = opt.to_string();
                                state.dirty = true;
                            }
                        }
                    });
            });
        }
        FieldKind::Ref(target_kind) => {
            let candidates = catalog_ids(catalog, target_kind);
            ui.horizontal(|ui| {
                ui.label(&label).on_hover_text(spec.description_ru);
                let cur = state.strings.entry(spec.key.to_string()).or_default();
                let preview = if cur.is_empty() {
                    "(не задано)"
                } else {
                    cur.as_str()
                };
                egui::ComboBox::from_id_salt(("ref", spec.key))
                    .selected_text(preview)
                    .show_ui(ui, |ui| {
                        if !spec.required && ui.selectable_label(cur.is_empty(), "(нет)").clicked()
                        {
                            cur.clear();
                            state.dirty = true;
                        }
                        for cid in &candidates {
                            if ui.selectable_label(cur == cid, cid).clicked() {
                                *cur = cid.clone();
                                state.dirty = true;
                            }
                        }
                    });
            });
        }
        FieldKind::RefList(target_kind) => {
            let candidates = catalog_ids(catalog, target_kind);
            ui.group(|ui| {
                ui.label(&label).on_hover_text(spec.description_ru);
                if spec.key == "enabled_for"
                    && ui
                        .checkbox(&mut state.enabled_for_all, "Все державы (\"all\")")
                        .changed()
                {
                    state.dirty = true;
                }
                if !(spec.key == "enabled_for" && state.enabled_for_all) {
                    let list = state.ref_lists.entry(spec.key.to_string()).or_default();
                    let mut remove_idx = None;
                    for (idx, item) in list.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.monospace(item);
                            if ui.small_button("×").clicked() {
                                remove_idx = Some(idx);
                            }
                        });
                    }
                    if let Some(idx) = remove_idx {
                        list.remove(idx);
                        state.dirty = true;
                    }
                    ui.horizontal(|ui| {
                        let add_buf = state.ref_add_val.entry(spec.key.to_string()).or_default();
                        egui::ComboBox::from_id_salt(("reflist_add", spec.key))
                            .selected_text(if add_buf.is_empty() {
                                "выбрать..."
                            } else {
                                add_buf.as_str()
                            })
                            .show_ui(ui, |ui| {
                                for cid in &candidates {
                                    if ui.selectable_label(add_buf == cid, cid).clicked() {
                                        *add_buf = cid.clone();
                                    }
                                }
                            });
                        if ui.button("+ Добавить").clicked()
                            && !add_buf.is_empty()
                            && !list.contains(add_buf)
                        {
                            list.push(add_buf.clone());
                            state.dirty = true;
                        }
                    });
                }
            });
        }
        FieldKind::MapRefToFixed { target, .. } => {
            let suggestions: Vec<String> = if spec.key == "effects" {
                vec![
                    "tax_income_mult".to_string(),
                    "pop_growth_mult".to_string(),
                    "stability_drift".to_string(),
                ]
            } else {
                catalog_ids(catalog, target)
            };
            ui.group(|ui| {
                ui.label(&label).on_hover_text(spec.description_ru);
                let rows = state.maps.entry(spec.key.to_string()).or_default();
                let mut remove_idx = None;
                for (idx, (k, v)) in rows.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.monospace(k.as_str());
                        if ui
                            .add(egui::TextEdit::singleline(v).desired_width(110.0))
                            .changed()
                        {
                            state.dirty = true;
                        }
                        if parse_fixed64(v.trim()).is_err() {
                            ui.colored_label(egui::Color32::from_rgb(240, 100, 100), "!");
                        }
                        if ui.small_button("×").clicked() {
                            remove_idx = Some(idx);
                        }
                    });
                }
                if let Some(idx) = remove_idx {
                    rows.remove(idx);
                    state.dirty = true;
                }
                ui.horizontal(|ui| {
                    let add_k = state.map_add_key.entry(spec.key.to_string()).or_default();
                    ui.add(
                        egui::TextEdit::singleline(add_k)
                            .desired_width(150.0)
                            .hint_text("ключ"),
                    );
                    egui::ComboBox::from_id_salt(("map_sug", spec.key))
                        .selected_text("▾")
                        .width(60.0)
                        .show_ui(ui, |ui| {
                            for sg in &suggestions {
                                if ui.selectable_label(add_k == sg, sg).clicked() {
                                    *add_k = sg.clone();
                                }
                            }
                        });
                    if ui.button("+ Строка").clicked() {
                        let k = add_k.trim().to_string();
                        if !k.is_empty() && !rows.iter().any(|(rk, _)| rk == &k) {
                            rows.push((k, "0.0".to_string()));
                            add_k.clear();
                            state.dirty = true;
                        }
                    }
                });
            });
        }
        FieldKind::NestedBlock => {
            if spec.key == "thresholds" {
                draw_thresholds_editor(ui, state, catalog, spec);
            } else if spec.key == "actions" {
                draw_actions_editor(ui, state, catalog, registry, spec);
            }
        }
    }
}

fn draw_thresholds_editor(
    ui: &mut egui::Ui,
    state: &mut EntityFormState,
    catalog: &CompiledCatalog,
    spec: &FieldSpec,
) {
    let mod_ids = catalog_ids(catalog, EntityKind::Modifier);
    egui::CollapsingHeader::new(spec.label_ru)
        .default_open(true)
        .show(ui, |ui| {
            let mut remove_idx = None;
            for (idx, t) in state.thresholds.iter_mut().enumerate() {
                ui.group(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(format!("Порог #{}", idx + 1));
                        if ui.small_button("Удалить").clicked() {
                            remove_idx = Some(idx);
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label("ID:");
                        if ui
                            .add(egui::TextEdit::singleline(&mut t.id).desired_width(100.0))
                            .changed()
                        {
                            state.dirty = true;
                        }
                        ui.label("Название:");
                        if ui
                            .add(egui::TextEdit::singleline(&mut t.name_ru).desired_width(130.0))
                            .changed()
                        {
                            state.dirty = true;
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Мин:");
                        if ui
                            .add(egui::TextEdit::singleline(&mut t.min).desired_width(70.0))
                            .changed()
                        {
                            state.dirty = true;
                        }
                        ui.label("Макс:");
                        if ui
                            .add(egui::TextEdit::singleline(&mut t.max).desired_width(70.0))
                            .changed()
                        {
                            state.dirty = true;
                        }
                        ui.label("Модификатор:");
                        egui::ComboBox::from_id_salt(("thresh_mod", idx))
                            .selected_text(if t.modifier.is_empty() {
                                "(нет)"
                            } else {
                                t.modifier.as_str()
                            })
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(t.modifier.is_empty(), "(нет)")
                                    .clicked()
                                {
                                    t.modifier.clear();
                                    state.dirty = true;
                                }
                                for mid in &mod_ids {
                                    if ui.selectable_label(&t.modifier == mid, mid).clicked() {
                                        t.modifier = mid.clone();
                                        state.dirty = true;
                                    }
                                }
                            });
                    });
                });
            }
            if let Some(idx) = remove_idx {
                state.thresholds.remove(idx);
                state.dirty = true;
            }
            if ui.button("+ Добавить порог").clicked() {
                state.thresholds.push(ThresholdForm {
                    id: format!("threshold_{}", state.thresholds.len() + 1),
                    name_ru: "Новый порог".to_string(),
                    min: "0.0".to_string(),
                    max: "50.0".to_string(),
                    modifier: String::new(),
                });
                state.dirty = true;
            }
        });
}

fn draw_actions_editor(
    ui: &mut egui::Ui,
    state: &mut EntityFormState,
    catalog: &CompiledCatalog,
    registry: &SchemaRegistry,
    spec: &FieldSpec,
) {
    let mod_ids = catalog_ids(catalog, EntityKind::Modifier);
    let good_ids = catalog_ids(catalog, EntityKind::Good);
    let gauge_ids: Vec<String> = catalog
        .mechanics
        .iter()
        .filter(|m| matches!(m.archetype, MechanicArchetype::Gauge { .. }))
        .map(|m| m.id.clone())
        .collect();
    let pool_ids: Vec<String> = catalog
        .mechanics
        .iter()
        .filter(|m| matches!(m.archetype, MechanicArchetype::Pool { .. }))
        .map(|m| m.id.clone())
        .collect();
    let situation_ids: Vec<String> = catalog
        .mechanics
        .iter()
        .filter(|m| matches!(m.archetype, MechanicArchetype::Situation { .. }))
        .map(|m| m.id.clone())
        .collect();
    let council_ids: Vec<String> = catalog
        .mechanics
        .iter()
        .filter(|m| matches!(m.archetype, MechanicArchetype::Council { .. }))
        .map(|m| m.id.clone())
        .collect();
    let var_ids: Vec<String> = catalog.dynamic_vars.iter().map(|v| v.id.clone()).collect();

    egui::CollapsingHeader::new(spec.label_ru)
        .default_open(true)
        .show(ui, |ui| {
            let mut remove_action = None;
            for (a_idx, act) in state.actions.iter_mut().enumerate() {
                ui.group(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(format!("Действие #{}", a_idx + 1));
                        if ui.small_button("Удалить действие").clicked() {
                            remove_action = Some(a_idx);
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label("ID:");
                        if ui
                            .add(egui::TextEdit::singleline(&mut act.id).desired_width(140.0))
                            .changed()
                        {
                            state.dirty = true;
                        }
                        ui.label("Название:");
                        if ui
                            .add(egui::TextEdit::singleline(&mut act.name_ru).desired_width(160.0))
                            .changed()
                        {
                            state.dirty = true;
                        }
                        ui.label("Кулдаун (дн.):");
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut act.cooldown_days)
                                    .desired_width(60.0),
                            )
                            .changed()
                        {
                            state.dirty = true;
                        }
                    });

                    // Стоимости.
                    ui.label("Стоимость:");
                    let mut rem_cost = None;
                    for (c_idx, (ck, cv)) in act.cost.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            egui::ComboBox::from_id_salt(("act_cost_k", a_idx, c_idx))
                                .selected_text(ck.as_str())
                                .show_ui(ui, |ui| {
                                    if ui.selectable_label(ck == "treasury", "treasury").clicked() {
                                        *ck = "treasury".to_string();
                                        state.dirty = true;
                                    }
                                    for gid in &good_ids {
                                        if ui.selectable_label(ck == gid, gid).clicked() {
                                            *ck = gid.clone();
                                            state.dirty = true;
                                        }
                                    }
                                });
                            if ui
                                .add(egui::TextEdit::singleline(cv).desired_width(80.0))
                                .changed()
                            {
                                state.dirty = true;
                            }
                            if ui.small_button("×").clicked() {
                                rem_cost = Some(c_idx);
                            }
                        });
                    }
                    if let Some(c_idx) = rem_cost {
                        act.cost.remove(c_idx);
                        state.dirty = true;
                    }
                    if ui.small_button("+ Стоимость").clicked() {
                        act.cost.push(("treasury".to_string(), "10.0".to_string()));
                        state.dirty = true;
                    }

                    // Эффекты с живым предпросмотром по `display_template_ru`.
                    ui.label("Эффекты:");
                    let mut rem_eff = None;
                    for (e_idx, eff) in act.effects.iter_mut().enumerate() {
                        ui.horizontal_wrapped(|ui| {
                            egui::ComboBox::from_id_salt(("eff_kind", a_idx, e_idx))
                                .selected_text(eff.kind.as_str())
                                .show_ui(ui, |ui| {
                                    for tpl in registry.effects {
                                        if ui
                                            .selectable_label(eff.kind == tpl.key, tpl.key)
                                            .clicked()
                                        {
                                            eff.kind = tpl.key.to_string();
                                            state.dirty = true;
                                        }
                                    }
                                });

                            match eff.kind.as_str() {
                                "add_treasury" => {
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut eff.amount)
                                                .desired_width(75.0),
                                        )
                                        .changed()
                                    {
                                        state.dirty = true;
                                    }
                                }
                                "add_mechanic_value" => {
                                    egui::ComboBox::from_id_salt(("eff_target", a_idx, e_idx))
                                        .selected_text(eff.target.as_str())
                                        .show_ui(ui, |ui| {
                                            for gid in &gauge_ids {
                                                if ui
                                                    .selectable_label(&eff.target == gid, gid)
                                                    .clicked()
                                                {
                                                    eff.target = gid.clone();
                                                    state.dirty = true;
                                                }
                                            }
                                        });
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut eff.amount)
                                                .desired_width(75.0),
                                        )
                                        .changed()
                                    {
                                        state.dirty = true;
                                    }
                                }
                                "add_modifier" => {
                                    egui::ComboBox::from_id_salt(("eff_mod", a_idx, e_idx))
                                        .selected_text(eff.modifier.as_str())
                                        .show_ui(ui, |ui| {
                                            for mid in &mod_ids {
                                                if ui
                                                    .selectable_label(&eff.modifier == mid, mid)
                                                    .clicked()
                                                {
                                                    eff.modifier = mid.clone();
                                                    state.dirty = true;
                                                }
                                            }
                                        });
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut eff.days)
                                                .desired_width(55.0),
                                        )
                                        .changed()
                                    {
                                        state.dirty = true;
                                    }
                                    ui.label("дн.");
                                }
                                "add_var" | "set_var" => {
                                    egui::ComboBox::from_id_salt(("eff_var", a_idx, e_idx))
                                        .selected_text(eff.target.as_str())
                                        .show_ui(ui, |ui| {
                                            for vid in &var_ids {
                                                if ui
                                                    .selectable_label(&eff.target == vid, vid)
                                                    .clicked()
                                                {
                                                    eff.target = vid.clone();
                                                    state.dirty = true;
                                                }
                                            }
                                        });
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut eff.amount)
                                                .desired_width(75.0),
                                        )
                                        .changed()
                                    {
                                        state.dirty = true;
                                    }
                                }
                                "add_pool" | "add_situation" => {
                                    let candidates = if eff.kind == "add_pool" {
                                        &pool_ids
                                    } else {
                                        &situation_ids
                                    };
                                    egui::ComboBox::from_id_salt(("eff_mech", a_idx, e_idx))
                                        .selected_text(eff.target.as_str())
                                        .show_ui(ui, |ui| {
                                            for mid in candidates {
                                                if ui
                                                    .selectable_label(&eff.target == mid, mid)
                                                    .clicked()
                                                {
                                                    eff.target = mid.clone();
                                                    state.dirty = true;
                                                }
                                            }
                                        });
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut eff.amount)
                                                .desired_width(75.0),
                                        )
                                        .changed()
                                    {
                                        state.dirty = true;
                                    }
                                }
                                "add_council" | "add_council_influence" | "add_council_loyalty" => {
                                    egui::ComboBox::from_id_salt(("eff_council", a_idx, e_idx))
                                        .selected_text(eff.target.as_str())
                                        .show_ui(ui, |ui| {
                                            for cid in &council_ids {
                                                if ui
                                                    .selectable_label(&eff.target == cid, cid)
                                                    .clicked()
                                                {
                                                    eff.target = cid.clone();
                                                    state.dirty = true;
                                                }
                                            }
                                        });
                                    if eff.kind == "add_council" {
                                        // Место совета (пусто = все места).
                                        egui::ComboBox::from_id_salt(("eff_seat", a_idx, e_idx))
                                            .selected_text(if eff.modifier.is_empty() {
                                                "все места"
                                            } else {
                                                eff.modifier.as_str()
                                            })
                                            .show_ui(ui, |ui| {
                                                if ui
                                                    .selectable_label(
                                                        eff.modifier.is_empty(),
                                                        "все места",
                                                    )
                                                    .clicked()
                                                {
                                                    eff.modifier.clear();
                                                    state.dirty = true;
                                                }
                                                for seat in council_seat_ids(catalog, &eff.target) {
                                                    if ui
                                                        .selectable_label(
                                                            eff.modifier == seat,
                                                            seat.as_str(),
                                                        )
                                                        .clicked()
                                                    {
                                                        eff.modifier = seat;
                                                        state.dirty = true;
                                                    }
                                                }
                                            });
                                        // Влияние.
                                        if ui
                                            .add(
                                                egui::TextEdit::singleline(&mut eff.amount)
                                                    .desired_width(65.0),
                                            )
                                            .changed()
                                        {
                                            state.dirty = true;
                                        }
                                        ui.label("влияние");
                                        // Лояльность.
                                        if ui
                                            .add(
                                                egui::TextEdit::singleline(&mut eff.days)
                                                    .desired_width(65.0),
                                            )
                                            .changed()
                                        {
                                            state.dirty = true;
                                        }
                                        ui.label("лояльность");
                                    } else {
                                        if ui
                                            .add(
                                                egui::TextEdit::singleline(&mut eff.amount)
                                                    .desired_width(75.0),
                                            )
                                            .changed()
                                        {
                                            state.dirty = true;
                                        }
                                    }
                                }
                                _ => {}
                            }

                            if ui.small_button("×").clicked() {
                                rem_eff = Some(e_idx);
                            }

                            let preview = format_effect_preview(registry, eff);
                            ui.label(
                                egui::RichText::new(format!("→ {preview}"))
                                    .italics()
                                    .color(egui::Color32::from_rgb(160, 215, 165)),
                            );
                        });
                    }
                    if let Some(e_idx) = rem_eff {
                        act.effects.remove(e_idx);
                        state.dirty = true;
                    }
                    if ui.small_button("+ Эффект").clicked() {
                        act.effects.push(EffectForm {
                            kind: "add_treasury".to_string(),
                            target: gauge_ids.first().cloned().unwrap_or_default(),
                            modifier: mod_ids.first().cloned().unwrap_or_default(),
                            amount: "10.0".to_string(),
                            days: "180".to_string(),
                        });
                        state.dirty = true;
                    }
                });
            }
            if let Some(a_idx) = remove_action {
                state.actions.remove(a_idx);
                state.dirty = true;
            }
            if ui.button("+ Добавить действие").clicked() {
                state.actions.push(ActionForm {
                    id: format!("action_{}", state.actions.len() + 1),
                    name_ru: "Новое действие".to_string(),
                    cooldown_days: "90".to_string(),
                    cost: vec![("treasury".to_string(), "10.0".to_string())],
                    effects: Vec::new(),
                });
                state.dirty = true;
            }
        });
}

/// Возвращает `true`, если поле механики относится к выбранному архетипу.
///
/// Поля, не принадлежащие архетипу, не показываются и не пишутся в `.dsl`,
/// чтобы пустое опциональное поле не подсвечивалось как «неверный Fixed64».
fn mechanic_field_applies_to(archetype: &str, key: &str) -> bool {
    let scale = |a: &str| matches!(a, "gauge" | "pool" | "situation");
    match key {
        "min" | "max" | "initial" => scale(archetype),
        "monthly_drift" => matches!(archetype, "gauge" | "situation"),
        "monthly_income" => archetype == "pool",
        "thresholds" => archetype == "gauge",
        "seats" | "initial_influence" | "initial_loyalty" => archetype == "council",
        "phases" | "auto_complete" | "auto_complete_at" => archetype == "situation",
        _ => true,
    }
}

fn format_effect_preview(registry: &SchemaRegistry, eff: &EffectForm) -> String {
    let tpl = registry
        .effect_template(&eff.kind)
        .map(|t| t.display_template_ru)
        .unwrap_or("{amount}");
    tpl.replace("{amount}", &eff.amount)
        .replace("{target}", &eff.target)
        .replace("{modifier}", &eff.modifier)
        .replace("{days}", &eff.days)
}

fn threshold_to_form(t: &GaugeThresholdDef) -> ThresholdForm {
    ThresholdForm {
        id: t.id.clone(),
        name_ru: t.name_ru.clone(),
        min: format_fixed64(t.min),
        max: format_fixed64(t.max),
        modifier: t.modifier.clone().unwrap_or_default(),
    }
}

fn threshold_from_form(t: &ThresholdForm) -> Result<DslValue, String> {
    let min = parse_fixed64(t.min.trim())
        .map_err(|e| format!("Порог '{}': неверный min '{}': {}", t.id, t.min, e))?;
    let max = parse_fixed64(t.max.trim())
        .map_err(|e| format!("Порог '{}': неверный max '{}': {}", t.id, t.max, e))?;
    let mut fields = vec![
        DslField {
            leading_comments: Vec::new(),
            key: "id".to_string(),
            value: DslValue::String(t.id.clone()),
            span: Span::default(),
        },
        DslField {
            leading_comments: Vec::new(),
            key: "name_ru".to_string(),
            value: DslValue::String(t.name_ru.clone()),
            span: Span::default(),
        },
        DslField {
            leading_comments: Vec::new(),
            key: "min".to_string(),
            value: DslValue::Fixed(min),
            span: Span::default(),
        },
        DslField {
            leading_comments: Vec::new(),
            key: "max".to_string(),
            value: DslValue::Fixed(max),
            span: Span::default(),
        },
    ];
    if !t.modifier.trim().is_empty() {
        fields.push(DslField {
            leading_comments: Vec::new(),
            key: "modifier".to_string(),
            value: DslValue::String(t.modifier.clone()),
            span: Span::default(),
        });
    }
    Ok(DslValue::Block(fields))
}

fn action_to_form(a: &MechanicActionDef) -> ActionForm {
    ActionForm {
        id: a.id.clone(),
        name_ru: a.name_ru.clone(),
        cooldown_days: a.cooldown_days.to_string(),
        cost: a
            .cost
            .iter()
            .map(|(k, v)| (k.clone(), format_fixed64(*v)))
            .collect(),
        effects: a
            .effects
            .iter()
            .map(|e| match e {
                DeclarativeEffect::AddTreasury { amount } => EffectForm {
                    kind: "add_treasury".to_string(),
                    target: String::new(),
                    modifier: String::new(),
                    amount: format_fixed64(*amount),
                    days: "180".to_string(),
                },
                DeclarativeEffect::AddMechanicValue { target, amount } => EffectForm {
                    kind: "add_mechanic_value".to_string(),
                    target: target.clone(),
                    modifier: String::new(),
                    amount: format_fixed64(*amount),
                    days: "180".to_string(),
                },
                DeclarativeEffect::AddModifier { modifier, days } => EffectForm {
                    kind: "add_modifier".to_string(),
                    target: String::new(),
                    modifier: modifier.clone(),
                    amount: "0.0".to_string(),
                    days: days.to_string(),
                },
                DeclarativeEffect::AddVar { var, amount } => EffectForm {
                    kind: "add_var".to_string(),
                    target: var.clone(),
                    modifier: String::new(),
                    amount: format_fixed64(*amount),
                    days: "180".to_string(),
                },
                DeclarativeEffect::SetVar { var, value } => EffectForm {
                    kind: "set_var".to_string(),
                    target: var.clone(),
                    modifier: String::new(),
                    amount: format_fixed64(*value),
                    days: "180".to_string(),
                },
                DeclarativeEffect::AddPool { target, amount } => EffectForm {
                    kind: "add_pool".to_string(),
                    target: target.clone(),
                    modifier: String::new(),
                    amount: format_fixed64(*amount),
                    days: "180".to_string(),
                },
                DeclarativeEffect::AddSituation { target, amount } => EffectForm {
                    kind: "add_situation".to_string(),
                    target: target.clone(),
                    modifier: String::new(),
                    amount: format_fixed64(*amount),
                    days: "180".to_string(),
                },
                DeclarativeEffect::AddCouncil {
                    target,
                    seat,
                    influence,
                    loyalty,
                } => EffectForm {
                    kind: "add_council".to_string(),
                    target: target.clone(),
                    modifier: seat.clone().unwrap_or_default(),
                    amount: format_fixed64(*influence),
                    days: format_fixed64(*loyalty),
                },
            })
            .collect(),
    }
}

fn action_from_form(a: &ActionForm) -> Result<DslValue, String> {
    let cd = a.cooldown_days.trim().parse::<i64>().map_err(|_| {
        format!(
            "Действие '{}': неверный cooldown '{}'",
            a.id, a.cooldown_days
        )
    })?;

    let mut cost_fields = Vec::new();
    for (k, v_str) in &a.cost {
        let v = parse_fixed64(v_str.trim())
            .map_err(|e| format!("Действие '{}', стоимость '{}': {}", a.id, k, e))?;
        cost_fields.push(DslField {
            leading_comments: Vec::new(),
            key: k.clone(),
            value: DslValue::Fixed(v),
            span: Span::default(),
        });
    }

    let mut eff_items = Vec::new();
    for eff in &a.effects {
        let inner = match eff.kind.as_str() {
            "add_treasury" => {
                let amount = parse_fixed64(eff.amount.trim())
                    .map_err(|e| format!("Действие '{}', add_treasury: {}", a.id, e))?;
                DslField {
                    leading_comments: Vec::new(),
                    key: "add_treasury".to_string(),
                    value: DslValue::Block(vec![DslField {
                        leading_comments: Vec::new(),
                        key: "amount".to_string(),
                        value: DslValue::Fixed(amount),
                        span: Span::default(),
                    }]),
                    span: Span::default(),
                }
            }
            "add_mechanic_value" => {
                let amount = parse_fixed64(eff.amount.trim())
                    .map_err(|e| format!("Действие '{}', add_mechanic_value: {}", a.id, e))?;
                DslField {
                    leading_comments: Vec::new(),
                    key: "add_mechanic_value".to_string(),
                    value: DslValue::Block(vec![
                        DslField {
                            leading_comments: Vec::new(),
                            key: "target".to_string(),
                            value: DslValue::String(eff.target.clone()),
                            span: Span::default(),
                        },
                        DslField {
                            leading_comments: Vec::new(),
                            key: "amount".to_string(),
                            value: DslValue::Fixed(amount),
                            span: Span::default(),
                        },
                    ]),
                    span: Span::default(),
                }
            }
            "add_modifier" => {
                let days = eff.days.trim().parse::<i64>().map_err(|_| {
                    format!("Действие '{}', add_modifier days: '{}'", a.id, eff.days)
                })?;
                DslField {
                    leading_comments: Vec::new(),
                    key: "add_modifier".to_string(),
                    value: DslValue::Block(vec![
                        DslField {
                            leading_comments: Vec::new(),
                            key: "modifier".to_string(),
                            value: DslValue::String(eff.modifier.clone()),
                            span: Span::default(),
                        },
                        DslField {
                            leading_comments: Vec::new(),
                            key: "days".to_string(),
                            value: DslValue::Int(days),
                            span: Span::default(),
                        },
                    ]),
                    span: Span::default(),
                }
            }
            "add_var" => {
                let amount = parse_fixed64(eff.amount.trim())
                    .map_err(|e| format!("Действие '{}', add_var: {}", a.id, e))?;
                DslField {
                    leading_comments: Vec::new(),
                    key: "add_var".to_string(),
                    value: DslValue::Block(vec![
                        DslField {
                            leading_comments: Vec::new(),
                            key: "var".to_string(),
                            value: DslValue::String(eff.target.clone()),
                            span: Span::default(),
                        },
                        DslField {
                            leading_comments: Vec::new(),
                            key: "amount".to_string(),
                            value: DslValue::Fixed(amount),
                            span: Span::default(),
                        },
                    ]),
                    span: Span::default(),
                }
            }
            "set_var" => {
                let value = parse_fixed64(eff.amount.trim())
                    .map_err(|e| format!("Действие '{}', set_var: {}", a.id, e))?;
                DslField {
                    leading_comments: Vec::new(),
                    key: "set_var".to_string(),
                    value: DslValue::Block(vec![
                        DslField {
                            leading_comments: Vec::new(),
                            key: "var".to_string(),
                            value: DslValue::String(eff.target.clone()),
                            span: Span::default(),
                        },
                        DslField {
                            leading_comments: Vec::new(),
                            key: "value".to_string(),
                            value: DslValue::Fixed(value),
                            span: Span::default(),
                        },
                    ]),
                    span: Span::default(),
                }
            }
            "add_pool" | "add_situation" => {
                let amount = parse_fixed64(eff.amount.trim())
                    .map_err(|e| format!("Действие '{}', {}: {}", a.id, eff.kind, e))?;
                DslField {
                    leading_comments: Vec::new(),
                    key: eff.kind.clone(),
                    value: DslValue::Block(vec![
                        DslField {
                            leading_comments: Vec::new(),
                            key: "target".to_string(),
                            value: DslValue::String(eff.target.clone()),
                            span: Span::default(),
                        },
                        DslField {
                            leading_comments: Vec::new(),
                            key: "amount".to_string(),
                            value: DslValue::Fixed(amount),
                            span: Span::default(),
                        },
                    ]),
                    span: Span::default(),
                }
            }
            "add_council" => {
                let influence = parse_fixed64(eff.amount.trim())
                    .map_err(|e| format!("Действие '{}', add_council влияние: {}", a.id, e))?;
                let loyalty = parse_fixed64(eff.days.trim())
                    .map_err(|e| format!("Действие '{}', add_council лояльность: {}", a.id, e))?;
                let mut fields = vec![DslField {
                    leading_comments: Vec::new(),
                    key: "target".to_string(),
                    value: DslValue::String(eff.target.clone()),
                    span: Span::default(),
                }];
                if !eff.modifier.trim().is_empty() {
                    fields.push(DslField {
                        leading_comments: Vec::new(),
                        key: "seat".to_string(),
                        value: DslValue::String(eff.modifier.clone()),
                        span: Span::default(),
                    });
                }
                if influence.raw() != 0 {
                    fields.push(DslField {
                        leading_comments: Vec::new(),
                        key: "influence".to_string(),
                        value: DslValue::Fixed(influence),
                        span: Span::default(),
                    });
                }
                if loyalty.raw() != 0 {
                    fields.push(DslField {
                        leading_comments: Vec::new(),
                        key: "loyalty".to_string(),
                        value: DslValue::Fixed(loyalty),
                        span: Span::default(),
                    });
                }
                DslField {
                    leading_comments: Vec::new(),
                    key: "add_council".to_string(),
                    value: DslValue::Block(fields),
                    span: Span::default(),
                }
            }
            "add_council_influence" | "add_council_loyalty" => {
                let amount = parse_fixed64(eff.amount.trim())
                    .map_err(|e| format!("Действие '{}', {}: {}", a.id, eff.kind, e))?;
                let mut fields = vec![DslField {
                    leading_comments: Vec::new(),
                    key: "target".to_string(),
                    value: DslValue::String(eff.target.clone()),
                    span: Span::default(),
                }];
                if !eff.modifier.trim().is_empty() {
                    fields.push(DslField {
                        leading_comments: Vec::new(),
                        key: "seat".to_string(),
                        value: DslValue::String(eff.modifier.clone()),
                        span: Span::default(),
                    });
                }
                fields.push(DslField {
                    leading_comments: Vec::new(),
                    key: "amount".to_string(),
                    value: DslValue::Fixed(amount),
                    span: Span::default(),
                });
                DslField {
                    leading_comments: Vec::new(),
                    key: eff.kind.clone(),
                    value: DslValue::Block(fields),
                    span: Span::default(),
                }
            }
            other => return Err(format!("Неизвестный эффект '{}'", other)),
        };
        eff_items.push(DslValue::Block(vec![inner]));
    }

    Ok(DslValue::Block(vec![
        DslField {
            leading_comments: Vec::new(),
            key: "id".to_string(),
            value: DslValue::String(a.id.clone()),
            span: Span::default(),
        },
        DslField {
            leading_comments: Vec::new(),
            key: "name_ru".to_string(),
            value: DslValue::String(a.name_ru.clone()),
            span: Span::default(),
        },
        DslField {
            leading_comments: Vec::new(),
            key: "cooldown_days".to_string(),
            value: DslValue::Int(cd),
            span: Span::default(),
        },
        DslField {
            leading_comments: Vec::new(),
            key: "cost".to_string(),
            value: DslValue::Block(cost_fields),
            span: Span::default(),
        },
        DslField {
            leading_comments: Vec::new(),
            key: "effects".to_string(),
            value: DslValue::List(eff_items),
            span: Span::default(),
        },
    ]))
}

/// Возвращает id мест совета для указанной механики-совета (пустой список, если её нет).
fn council_seat_ids(catalog: &CompiledCatalog, council_id: &str) -> Vec<String> {
    catalog
        .mechanics
        .iter()
        .find(|m| m.id == council_id)
        .and_then(|m| match &m.archetype {
            MechanicArchetype::Council { seats, .. } => {
                Some(seats.iter().map(|s| s.id.clone()).collect())
            }
            _ => None,
        })
        .unwrap_or_default()
}

fn catalog_ids(catalog: &CompiledCatalog, kind: EntityKind) -> Vec<String> {
    match kind {
        EntityKind::Defines => vec!["defines".to_string()],
        EntityKind::Country => catalog.countries.iter().map(|c| c.id.clone()).collect(),
        EntityKind::Good => catalog.goods.iter().map(|g| g.id.clone()).collect(),
        EntityKind::PopType => catalog.pop_types.iter().map(|p| p.id.clone()).collect(),
        EntityKind::Modifier => catalog.modifiers.iter().map(|m| m.id.clone()).collect(),
        EntityKind::Mechanic => catalog.mechanics.iter().map(|m| m.id.clone()).collect(),
        EntityKind::Building => catalog.buildings.iter().map(|b| b.id.clone()).collect(),
    }
}

fn find_incoming_references(kind: EntityKind, id: &str, catalog: &CompiledCatalog) -> Vec<String> {
    let mut refs = Vec::new();
    match kind {
        EntityKind::Good => {
            for p in &catalog.pop_types {
                if p.needs.contains_key(id) {
                    refs.push(format!("pop_type:{}", p.id));
                }
            }
            for m in &catalog.mechanics {
                let acts = m.archetype.actions();
                if acts.iter().any(|a| a.cost.contains_key(id)) {
                    refs.push(format!("mechanic:{}", m.id));
                }
            }
            for b in &catalog.buildings {
                if b.build_cost_goods.contains_key(id)
                    || b.inputs.contains_key(id)
                    || b.outputs.contains_key(id)
                {
                    refs.push(format!("building:{}", b.id));
                }
            }
        }
        EntityKind::Modifier => {
            for p in &catalog.pop_types {
                if p.modifier_when_happy.as_deref() == Some(id) {
                    refs.push(format!("pop_type:{}", p.id));
                }
            }
            for m in &catalog.mechanics {
                let hit_thresh = match &m.archetype {
                    MechanicArchetype::Gauge { thresholds, .. } => {
                        thresholds.iter().any(|t| t.modifier.as_deref() == Some(id))
                    }
                    MechanicArchetype::Pool { .. } | MechanicArchetype::ButtonSet { .. } => false,
                    MechanicArchetype::Council { seats, .. } => seats.iter().any(|s| {
                        s.high_loyalty_modifier.as_deref() == Some(id)
                            || s.low_loyalty_modifier.as_deref() == Some(id)
                    }),
                    MechanicArchetype::Situation { phases, .. } => {
                        phases.iter().any(|p| p.modifier.as_deref() == Some(id))
                    }
                };
                let acts = m.archetype.actions();
                let hit_act = acts.iter().any(|a| {
                    a.effects.iter().any(|e| {
                        matches!(e, DeclarativeEffect::AddModifier { modifier, .. } if modifier == id)
                    })
                });
                if hit_thresh || hit_act {
                    refs.push(format!("mechanic:{}", m.id));
                }
            }
        }
        EntityKind::PopType => {
            for p in &catalog.pop_types {
                if p.can_promote_to.iter().any(|t| t == id) {
                    refs.push(format!("pop_type:{}", p.id));
                }
            }
        }
        EntityKind::Mechanic => {
            for m in &catalog.mechanics {
                let acts = m.archetype.actions();
                if acts.iter().any(|a| {
                    a.effects.iter().any(|e| {
                        matches!(e, DeclarativeEffect::AddMechanicValue { target, .. } if target == id)
                    })
                }) {
                    refs.push(format!("mechanic:{}", m.id));
                }
            }
        }
        _ => {}
    }
    refs
}
