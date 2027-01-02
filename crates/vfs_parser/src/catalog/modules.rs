use super::defs::ModuleConfigDef;
use crate::diagnostics::DiagnosticReport;
use crate::dsl::{DslDecl, DslValue, parse_dsl_document};
use crate::vfs::VfsRoot;
use core_sim::sdk::{ConfigValue, FieldKind, ModuleHost};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub(super) fn compile_module_configs(
    vfs: &VfsRoot,
    overlay: &BTreeMap<String, Option<String>>,
    report: &mut DiagnosticReport,
) -> Vec<ModuleConfigDef> {
    let mut host = ModuleHost::default();
    if core_sim::modules::register_all_modules(&mut host).is_err() {
        report.push_error(
            "MODULE_INIT_FAILED",
            "Не удалось зарегистрировать модули",
            None,
        );
        return Vec::new();
    }

    let mut files: BTreeMap<String, (String, PathBuf, Option<String>)> = BTreeMap::new();
    for entry in vfs.list_dir("common/modules") {
        if entry.rel_path.ends_with(".dsl") {
            files.insert(
                entry.rel_path.clone(),
                (entry.layer.clone(), entry.physical_path.clone(), None),
            );
        }
    }
    for (raw_rel, change) in overlay {
        let Some(norm) = crate::vfs::normalize_rel_path(raw_rel) else {
            continue;
        };
        if !norm.starts_with("common/modules/") || !norm.ends_with(".dsl") {
            continue;
        }
        match change {
            None => {
                files.remove(&norm);
            }
            Some(text) => {
                let (layer, physical) = files
                    .get(&norm)
                    .map(|(l, p, _)| (l.clone(), p.clone()))
                    .unwrap_or_else(|| ("base".to_string(), vfs.project_root.join(&norm)));
                files.insert(norm.clone(), (layer, physical, Some(text.clone())));
            }
        }
    }

    let mut configs = Vec::new();
    for manifest in host.manifests() {
        let rel = format!("common/modules/{}.dsl", manifest.slug);
        let Some((_layer, physical, override_text)) = files.get(&rel).cloned() else {
            continue;
        };
        let text = match override_text {
            Some(text) => text,
            None => match vfs.read_string(&rel) {
                Ok(text) => text,
                Err(err) => {
                    report.push_error(
                        "VFS_READ_FAILED",
                        format!("Не удалось прочитать '{}': {}", rel, err),
                        Some(physical),
                    );
                    continue;
                }
            },
        };
        let doc = parse_dsl_document(&text, Some(&physical), report);
        let mut values = Vec::new();
        let mut found_decl = false;
        for decl in doc.decls {
            if decl.kind != "module" {
                report.push_error_at(
                    "MODULE_UNKNOWN_DECL",
                    format!("В '{}' допустимы только module-декларации", rel),
                    Some(physical.to_path_buf()),
                    Some(decl.span.line),
                    Some(decl.span.column),
                    Some("Используйте module \"slug\" { ... }.".to_string()),
                );
                continue;
            }
            let Some(id) = decl.id.as_deref() else {
                report.push_error_at(
                    "MODULE_MISSING_SLUG",
                    "module без slug",
                    Some(physical.to_path_buf()),
                    Some(decl.span.line),
                    Some(decl.span.column),
                    None,
                );
                continue;
            };
            if id != manifest.slug {
                report.push_error_at(
                    "MODULE_WRONG_SLUG",
                    format!("Ожидался slug '{}', получен '{}'", manifest.slug, id),
                    Some(physical.to_path_buf()),
                    Some(decl.span.line),
                    Some(decl.span.column),
                    None,
                );
                continue;
            }
            found_decl = true;
            values = parse_module_decl(&decl, manifest.slug, &host, &physical, report);
        }
        if found_decl {
            configs.push(ModuleConfigDef {
                slug: manifest.slug.to_string(),
                source_path: rel,
                values,
            });
        }
    }
    configs
}

fn parse_module_decl(
    decl: &DslDecl,
    slug: &str,
    host: &ModuleHost,
    physical: &Path,
    report: &mut DiagnosticReport,
) -> Vec<ConfigValue> {
    let Some(schema) = host.config_schema_by_slug(slug) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(schema.len());
    for spec in schema {
        let field = decl.fields.iter().find(|field| field.key == spec.name);
        let value = match (&spec.kind, field.map(|field| &field.value)) {
            (FieldKind::Bool { default: _ }, Some(DslValue::Bool(v))) => ConfigValue::Bool(*v),
            (FieldKind::Bool { default }, None) => ConfigValue::Bool(*default),
            (FieldKind::Bool { .. }, Some(_value)) => {
                report.push_error_at(
                    "MODULE_FIELD_TYPE",
                    format!("{}: ожидалось bool", spec.name),
                    Some(physical.to_path_buf()),
                    field.map(|f| f.span.line),
                    field.map(|f| f.span.column),
                    None,
                );
                ConfigValue::Bool(false)
            }
            (FieldKind::Int { min, max, default }, Some(DslValue::Int(v)))
                if (*min..=*max).contains(v) =>
            {
                ConfigValue::Int(*v)
            }
            (FieldKind::Int { min, max, default }, Some(DslValue::Int(_))) => {
                report.push_error_at(
                    "MODULE_FIELD_RANGE",
                    format!("{}: значение вне [{}; {}]", spec.name, min, max),
                    Some(physical.to_path_buf()),
                    field.map(|f| f.span.line),
                    field.map(|f| f.span.column),
                    None,
                );
                ConfigValue::Int(*default)
            }
            (FieldKind::Int { default, .. }, None) => ConfigValue::Int(*default),
            (FieldKind::Int { default, .. }, Some(_)) => {
                report.push_error_at(
                    "MODULE_FIELD_TYPE",
                    format!("{}: ожидалось целое число", spec.name),
                    Some(physical.to_path_buf()),
                    field.map(|f| f.span.line),
                    field.map(|f| f.span.column),
                    None,
                );
                ConfigValue::Int(*default)
            }
            (FieldKind::Fixed { min, max, default }, Some(DslValue::Fixed(v)))
                if (*min..=*max).contains(v) =>
            {
                ConfigValue::Fixed(*v)
            }
            (FieldKind::Fixed { min, max, default }, Some(DslValue::Fixed(_))) => {
                report.push_error_at(
                    "MODULE_FIELD_RANGE",
                    format!(
                        "{}: значение вне [{}; {}]",
                        spec.name,
                        format_fixed(*min),
                        format_fixed(*max)
                    ),
                    Some(physical.to_path_buf()),
                    field.map(|f| f.span.line),
                    field.map(|f| f.span.column),
                    None,
                );
                ConfigValue::Fixed(*default)
            }
            (FieldKind::Fixed { default, .. }, None) => ConfigValue::Fixed(*default),
            (FieldKind::Fixed { default, .. }, Some(_)) => {
                report.push_error_at(
                    "MODULE_FIELD_TYPE",
                    format!("{}: ожидалось Fixed64", spec.name),
                    Some(physical.to_path_buf()),
                    field.map(|f| f.span.line),
                    field.map(|f| f.span.column),
                    None,
                );
                ConfigValue::Fixed(*default)
            }
            (FieldKind::Text { default: _ }, Some(DslValue::String(v))) => {
                ConfigValue::Text(v.clone())
            }
            (FieldKind::Text { default }, None) => ConfigValue::Text((*default).to_string()),
            (FieldKind::Text { default, .. }, Some(_)) => {
                report.push_error_at(
                    "MODULE_FIELD_TYPE",
                    format!("{}: ожидалась строка", spec.name),
                    Some(physical.to_path_buf()),
                    field.map(|f| f.span.line),
                    field.map(|f| f.span.column),
                    None,
                );
                ConfigValue::Text((*default).to_string())
            }
            (FieldKind::Enum { variants, default }, Some(DslValue::String(v)))
                if variants.contains(&v.as_str()) =>
            {
                ConfigValue::Enum(v.clone())
            }
            (
                FieldKind::Enum {
                    variants: _,
                    default,
                },
                Some(DslValue::String(_)),
            ) => {
                report.push_error_at(
                    "MODULE_FIELD_RANGE",
                    format!("{}: недопустимое enum-значение", spec.name),
                    Some(physical.to_path_buf()),
                    field.map(|f| f.span.line),
                    field.map(|f| f.span.column),
                    None,
                );
                ConfigValue::Enum((*default).to_string())
            }
            (FieldKind::Enum { default, .. }, None) => ConfigValue::Enum((*default).to_string()),
            (FieldKind::Enum { default, .. }, Some(_)) => {
                report.push_error_at(
                    "MODULE_FIELD_TYPE",
                    format!("{}: enum задаётся строкой", spec.name),
                    Some(physical.to_path_buf()),
                    field.map(|f| f.span.line),
                    field.map(|f| f.span.column),
                    None,
                );
                ConfigValue::Enum((*default).to_string())
            }
        };
        out.push(value);
    }
    for field in &decl.fields {
        if !schema.iter().any(|spec| spec.name == field.key) {
            report.push_error_at(
                "MODULE_UNKNOWN_FIELD",
                format!("Неизвестное поле модуля '{}'", field.key),
                Some(physical.to_path_buf()),
                Some(field.span.line),
                Some(field.span.column),
                None,
            );
        }
    }
    out
}

fn format_fixed(v: core_sim::Fixed64) -> String {
    crate::dsl::format_fixed64(v)
}
