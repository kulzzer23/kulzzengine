//! Lossless-редактирование AST `.dsl`, создание новых сущностей, атомарная запись и `.autosave/`.
//!
//! Строго Zero-Panic, без `f32`/`f64`, без `wgpu`/`winit`/`egui`, с защитой от path traversal.

use crate::dsl::{DslDecl, DslDocument, DslField, DslValue, Span};
use crate::map_data::MapDefinitionsFile;
use crate::schema::{EntityKind, SchemaRegistry};
use crate::vfs::normalize_rel_path;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use xxhash_rust::xxh3::xxh3_64;

/// Детерминированный XXH3-хэш байтов (для защиты от self-trigger в `notify`).
pub fn bytes_hash(bytes: &[u8]) -> u64 {
    xxh3_64(bytes)
}

/// Детерминированный XXH3-хэш текстового содержимого (для защиты от self-trigger в `notify`).
pub fn content_hash(text: &str) -> u64 {
    bytes_hash(text.as_bytes())
}

/// Имя подкаталога для несохранённых автосохранений внутри папки проекта.
pub const AUTOSAVE_DIR_NAME: &str = ".autosave";

const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Запись, прочитанная из `<project_root>/.autosave/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutosaveEntry {
    /// Нормализованный относительный путь внутри проекта (разделитель `/`).
    pub rel_path: String,
    /// Сохранённое текстовое содержимое черновика.
    pub content: String,
}

/// Проверяет идентификатор новой сущности/файла.
///
/// Допустимы только символы `[a-z0-9_]`, длина `1..=64`, запрещены `..`, `/`, `\`,
/// пробелы и зарезервированные имена устройств Windows (`CON`, `NUL`, `COM1`, ...).
pub fn validate_entity_id(id: &str) -> Result<(), String> {
    if id.is_empty() {
        return Err("ID не может быть пустым".to_string());
    }
    if id.len() > 64 {
        return Err("ID не должен превышать 64 символа".to_string());
    }
    if id.contains("..") || id.contains('/') || id.contains('\\') {
        return Err("ID не должен содержать '..', '/' или '\\'".to_string());
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err("ID может содержать только строчные латинские буквы, цифры и '_'".to_string());
    }
    let upper = id.to_ascii_uppercase();
    if WINDOWS_RESERVED_NAMES.contains(&upper.as_str()) {
        return Err(format!("ID '{}' зарезервирован в Windows", id));
    }
    Ok(())
}

/// Возвращает стандартную папку категории внутри `game/` (или `mods/<id>/`).
pub const fn entity_default_folder(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Defines => "common",
        EntityKind::Country => "common/countries",
        EntityKind::Good => "common/goods",
        EntityKind::PopType => "common/pop_types",
        EntityKind::Modifier => "common/modifiers",
        EntityKind::Mechanic => "common/mechanics",
        EntityKind::Building => "common/buildings",
    }
}

/// Возвращает стандартный относительный путь (`common/<folder>/<id>.dsl`) для новой сущности.
pub fn entity_default_rel_path(kind: EntityKind, id: &str) -> Result<String, String> {
    if kind.is_singleton() {
        return Ok("common/defines.dsl".to_string());
    }
    validate_entity_id(id)?;
    Ok(format!("{}/{}.dsl", entity_default_folder(kind), id))
}

/// Применяет патч полей к указанной сущности в `DslDocument` без потери комментариев и порядка.
///
/// - Существующие поля обновляются **на месте** с сохранением `leading_comments`.
/// - Поля из `remove_keys` удаляются.
/// - Новые поля из `updates` добавляются в конец блока в детерминированном порядке ключей.
/// - Все остальные объявления и `trailing_comments` документа сохраняются без изменений.
pub fn patch_dsl_entity(
    doc: &DslDocument,
    kind: EntityKind,
    id: &str,
    updates: &BTreeMap<String, DslValue>,
    remove_keys: &BTreeSet<String>,
) -> Result<DslDocument, String> {
    let mut patched = doc.clone();
    let target_kind = kind.as_str();

    let Some(decl) = patched.decls.iter_mut().find(|d| {
        if d.kind != target_kind {
            return false;
        }
        if kind.is_singleton() {
            true
        } else {
            d.id.as_deref() == Some(id)
        }
    }) else {
        return Err(format!(
            "Сущность {} '{}' не найдена в документе",
            target_kind, id
        ));
    };

    let mut applied_keys: BTreeSet<String> = BTreeSet::new();
    let mut next_fields: Vec<DslField> = Vec::with_capacity(decl.fields.len() + updates.len());

    for mut field in decl.fields.drain(..) {
        if remove_keys.contains(&field.key) {
            continue;
        }
        if let Some(new_val) = updates.get(&field.key) {
            field.value = new_val.clone();
            applied_keys.insert(field.key.clone());
        }
        next_fields.push(field);
    }

    for (key, value) in updates {
        if !remove_keys.contains(key) && !applied_keys.contains(key) {
            next_fields.push(DslField {
                leading_comments: Vec::new(),
                key: key.clone(),
                value: value.clone(),
                span: Span::default(),
            });
        }
    }

    decl.fields = next_fields;
    Ok(patched)
}

/// Собирает новый `.dsl`-документ (`1 сущность = 1 файл`) по порядку полей из `SchemaRegistry`.
pub fn create_entity_document(
    kind: EntityKind,
    id: &str,
    fields: &BTreeMap<String, DslValue>,
) -> DslDocument {
    let registry = SchemaRegistry::builtin();
    let mut ordered_fields = Vec::with_capacity(fields.len());
    let mut placed: BTreeSet<&str> = BTreeSet::new();

    if let Some(spec) = registry.entity_schema(kind) {
        for field_spec in spec.fields {
            if let Some(value) = fields.get(field_spec.key) {
                ordered_fields.push(DslField {
                    leading_comments: Vec::new(),
                    key: field_spec.key.to_string(),
                    value: value.clone(),
                    span: Span::default(),
                });
                placed.insert(field_spec.key);
            }
        }
    }

    for (key, value) in fields {
        if !placed.contains(key.as_str()) {
            ordered_fields.push(DslField {
                leading_comments: Vec::new(),
                key: key.clone(),
                value: value.clone(),
                span: Span::default(),
            });
        }
    }

    let header = if kind.is_singleton() {
        format!("# {}", kind.label_ru())
    } else {
        format!("# {}: {}", kind.label_ru(), id)
    };

    DslDocument {
        decls: vec![DslDecl {
            leading_comments: vec![header],
            kind: kind.as_str().to_string(),
            id: if kind.is_singleton() {
                None
            } else {
                Some(id.to_string())
            },
            fields: ordered_fields,
            span: Span::default(),
        }],
        trailing_comments: Vec::new(),
    }
}

/// Возвращает стартовый набор полей для создания новой сущности выбранной категории.
pub fn default_fields_for_entity(
    kind: EntityKind,
    id: &str,
    next_map_owner_id: u16,
) -> BTreeMap<String, DslValue> {
    use core_sim::Fixed64;

    let mut m = BTreeMap::new();
    match kind {
        EntityKind::Defines => {
            m.insert("days_per_month".to_string(), DslValue::Int(30));
            m.insert(
                "default_tax_rate".to_string(),
                DslValue::Fixed(Fixed64::from_raw(2_500)),
            );
            m.insert("max_tax_rate".to_string(), DslValue::Fixed(Fixed64::ONE));
            m.insert(
                "starting_treasury".to_string(),
                DslValue::Fixed(Fixed64::from_int(100)),
            );
        }
        EntityKind::Country => {
            let oid = next_map_owner_id.max(1);
            let r = ((((oid as u32).wrapping_mul(97)).wrapping_add(41)) % 180 + 48) as i64;
            let g = ((((oid as u32).wrapping_mul(151)).wrapping_add(89)) % 180 + 48) as i64;
            let b = ((((oid as u32).wrapping_mul(211)).wrapping_add(137)) % 180 + 48) as i64;
            m.insert("map_owner_id".to_string(), DslValue::Int(oid as i64));
            m.insert("name_ru".to_string(), DslValue::String(id.to_string()));
            m.insert(
                "color".to_string(),
                DslValue::List(vec![DslValue::Int(r), DslValue::Int(g), DslValue::Int(b)]),
            );
            m.insert(
                "starting_treasury".to_string(),
                DslValue::Fixed(Fixed64::from_int(100)),
            );
            m.insert(
                "tax_rate".to_string(),
                DslValue::Fixed(Fixed64::from_raw(3_000)),
            );
        }
        EntityKind::Good => {
            m.insert("name_ru".to_string(), DslValue::String(id.to_string()));
            m.insert(
                "category".to_string(),
                DslValue::String("basic".to_string()),
            );
            m.insert("base_price".to_string(), DslValue::Fixed(Fixed64::ONE));
            m.insert("depletable".to_string(), DslValue::Bool(false));
        }
        EntityKind::PopType => {
            m.insert("name_ru".to_string(), DslValue::String(id.to_string()));
            m.insert("strata".to_string(), DslValue::String("lower".to_string()));
            m.insert(
                "color".to_string(),
                DslValue::List(vec![
                    DslValue::Int(120),
                    DslValue::Int(150),
                    DslValue::Int(180),
                ]),
            );
            m.insert(
                "political_weight".to_string(),
                DslValue::Fixed(Fixed64::ONE),
            );
            m.insert(
                "literacy_base".to_string(),
                DslValue::Fixed(Fixed64::from_raw(2_000)),
            );
            m.insert("tax_efficiency".to_string(), DslValue::Fixed(Fixed64::ONE));
            m.insert("needs".to_string(), DslValue::Block(Vec::new()));
            m.insert("can_promote_to".to_string(), DslValue::List(Vec::new()));
        }
        EntityKind::Modifier => {
            m.insert("name_ru".to_string(), DslValue::String(id.to_string()));
            m.insert(
                "effects".to_string(),
                DslValue::Block(vec![DslField {
                    leading_comments: Vec::new(),
                    key: "tax_income_mult".to_string(),
                    value: DslValue::Fixed(Fixed64::from_raw(500)),
                    span: Span::default(),
                }]),
            );
        }
        EntityKind::Mechanic => {
            m.insert(
                "archetype".to_string(),
                DslValue::String("button_set".to_string()),
            );
            m.insert("name_ru".to_string(), DslValue::String(id.to_string()));
            m.insert(
                "enabled_for".to_string(),
                DslValue::String("all".to_string()),
            );
            m.insert(
                "ui_slot".to_string(),
                DslValue::String("country.mechanics_tab".to_string()),
            );
            m.insert("actions".to_string(), DslValue::List(Vec::new()));
        }
        EntityKind::Building => {
            m.insert("name_ru".to_string(), DslValue::String(id.to_string()));
            m.insert(
                "category".to_string(),
                DslValue::String("extraction".to_string()),
            );
            m.insert(
                "build_cost_treasury".to_string(),
                DslValue::Fixed(Fixed64::from_int(20)),
            );
            m.insert("build_cost_goods".to_string(), DslValue::Block(Vec::new()));
            m.insert("inputs".to_string(), DslValue::Block(Vec::new()));
            m.insert("outputs".to_string(), DslValue::Block(Vec::new()));
            m.insert(
                "upkeep_treasury".to_string(),
                DslValue::Fixed(Fixed64::ZERO),
            );
            m.insert("max_level".to_string(), DslValue::Int(5));
        }
    }
    m
}

/// Атомарно записывает бинарный файл через временный файл `<name>.tmp.<pid>` + `sync_all()` + безопасный `rename`.
pub fn atomic_write_bytes(path: &Path, data: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Invalid target filename"))?;
    let pid = std::process::id();
    let tmp_path = parent.join(format!("{}.tmp.{}", file_name, pid));

    {
        let mut file = File::create(&tmp_path)?;
        if let Err(err) = file.write_all(data) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
        if let Err(err) = file.sync_all() {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
    }

    match rename_with_retry(&tmp_path, path) {
        Ok(()) => Ok(()),
        Err(rename_err) => {
            if !path.exists() {
                let _ = fs::remove_file(&tmp_path);
                return Err(rename_err);
            }
            let backup_path = parent.join(format!("{}.bak.{}", file_name, pid));
            let _ = fs::remove_file(&backup_path);
            if let Err(bak_err) = rename_with_retry(path, &backup_path) {
                let _ = fs::remove_file(&tmp_path);
                return Err(bak_err);
            }
            if let Err(swap_err) = rename_with_retry(&tmp_path, path) {
                let _ = rename_with_retry(&backup_path, path);
                let _ = fs::remove_file(&tmp_path);
                return Err(swap_err);
            }
            let _ = fs::remove_file(&backup_path);
            Ok(())
        }
    }
}

/// Атомарно записывает текстовый файл через временный файл `<name>.tmp.<pid>` + `sync_all()` + `rename`.
pub fn atomic_write_text(path: &Path, content: &str) -> io::Result<()> {
    atomic_write_bytes(path, content.as_bytes())
}

/// Выполняет `fs::rename` с коротким retry при временной блокировке файла на Windows
/// (например, антивирусом или индексатором/`notify`).
fn rename_with_retry(from: &Path, to: &Path) -> io::Result<()> {
    let mut last_err = None;
    for attempt in 0..4u32 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(err) => {
                let retryable = matches!(
                    err.kind(),
                    io::ErrorKind::PermissionDenied | io::ErrorKind::WouldBlock
                );
                last_err = Some(err);
                if !retryable || attempt == 3 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        }
    }
    Err(last_err.unwrap_or_else(|| io::Error::other("rename failed")))
}

/// Нормализует относительный путь и возвращает безопасный путь внутри `<project_root>/.autosave/`.
fn resolve_autosave_path(project_root: &Path, rel_path: &str) -> io::Result<(String, PathBuf)> {
    let norm = normalize_rel_path(rel_path)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Unsafe autosave relative path: {}", rel_path),
            )
        })?;
    let autosave_root = project_root.join(AUTOSAVE_DIR_NAME);
    let mut full = autosave_root;
    for seg in norm.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." || seg.contains(':') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Unsafe autosave path segment: {}", seg),
            ));
        }
        full.push(seg);
    }
    Ok((norm, full))
}

/// Сохраняет черновик файла в `<project_root>/.autosave/<rel_path>`.
pub fn write_autosave(project_root: &Path, rel_path: &str, content: &str) -> io::Result<()> {
    let (_, target) = resolve_autosave_path(project_root, rel_path)?;
    atomic_write_text(&target, content)
}

/// Возвращает отсортированный список всех файлов, найденных в `<project_root>/.autosave/`.
pub fn list_autosaves(project_root: &Path) -> io::Result<Vec<AutosaveEntry>> {
    let autosave_root = project_root.join(AUTOSAVE_DIR_NAME);
    if !autosave_root.is_dir() {
        return Ok(Vec::new());
    }

    let mut entries = Vec::new();
    let mut stack = vec![autosave_root.clone()];

    while let Some(dir) = stack.pop() {
        let mut children = Vec::new();
        for item in fs::read_dir(&dir)? {
            children.push(item?.path());
        }
        children.sort();
        for path in children {
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                let Ok(rel) = path.strip_prefix(&autosave_root) else {
                    continue;
                };
                let rel_raw = rel.to_string_lossy();
                let Some(norm) = normalize_rel_path(&rel_raw) else {
                    continue;
                };
                if norm.is_empty() || norm.contains(".tmp.") || norm.contains(".bak.") {
                    continue;
                }
                let content = fs::read_to_string(&path)?;
                entries.push(AutosaveEntry {
                    rel_path: norm,
                    content,
                });
            }
        }
    }

    entries.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    Ok(entries)
}

/// Удаляет один файл автосохранения из `<project_root>/.autosave/`.
pub fn clear_autosave(project_root: &Path, rel_path: &str) -> io::Result<()> {
    let (_, target) = resolve_autosave_path(project_root, rel_path)?;
    if target.is_file() {
        fs::remove_file(&target)?;
    }
    Ok(())
}

/// Удаляет все автосохранения внутри `<project_root>/.autosave/`.
pub fn clear_all_autosaves(project_root: &Path) -> io::Result<()> {
    let autosave_root = project_root.join(AUTOSAVE_DIR_NAME);
    if autosave_root.is_dir() {
        fs::remove_dir_all(&autosave_root)?;
    }
    Ok(())
}

/// Применяет патчи `owner_id` и `base_tax` к содержимому `definitions.toml` и возвращает обновлённый TOML.
pub fn patch_definitions_toml(
    source: &str,
    owner_updates: &BTreeMap<u16, u16>,
    tax_updates: &BTreeMap<u16, i64>,
) -> Result<String, String> {
    let mut parsed: MapDefinitionsFile =
        toml::from_str(source).map_err(|e| format!("Ошибка разбора definitions.toml: {}", e))?;

    for prov in &mut parsed.provinces {
        if let Some(&new_owner) = owner_updates.get(&prov.id) {
            prov.owner_id = new_owner;
        }
        if let Some(&new_tax) = tax_updates.get(&prov.id) {
            if new_tax < 0 {
                return Err(format!(
                    "Отрицательный base_tax для провинции #{} недопустим",
                    prov.id
                ));
            }
            prov.base_tax = new_tax;
        }
    }

    toml::to_string_pretty(&parsed)
        .map_err(|e| format!("Ошибка сериализации definitions.toml: {}", e))
}
