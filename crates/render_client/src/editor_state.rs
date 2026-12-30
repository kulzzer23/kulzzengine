//! `DirtyQueue`, буфер несохранённых правок, конфликты диска и логика `.autosave/`.
//!
//! Компилируется строго за фичей `editor`.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use vfs_parser::EntityKind;

/// Интервал автоматического резервного сохранения несохранённых правок в `.autosave/`.
pub const AUTOSAVE_INTERVAL: Duration = Duration::from_secs(30);

/// Одна несохранённая правка/создание/удаление файла контента.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirtyEntry {
    pub rel_path: String,
    pub target_layer: String,
    pub disk_base_hash: Option<u64>,
    pub pending_content: String,
    pub entity_kind: Option<EntityKind>,
    pub entity_id: Option<String>,
    pub is_new: bool,
    pub is_delete: bool,
    pub conflict_on_disk: bool,
}

/// Очередь несохранённых изменений (ключ — нормализованный `rel_path`).
#[derive(Clone, Debug)]
pub struct DirtyQueue {
    entries: BTreeMap<String, DirtyEntry>,
    last_autosave: Instant,
}

impl Default for DirtyQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl DirtyQueue {
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
            last_autosave: Instant::now(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn get(&self, rel_path: &str) -> Option<&DirtyEntry> {
        self.entries.get(rel_path)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &DirtyEntry)> {
        self.entries.iter()
    }

    pub fn entries(&self) -> &BTreeMap<String, DirtyEntry> {
        &self.entries
    }

    pub fn contains(&self, rel_path: &str) -> bool {
        self.entries.contains_key(rel_path)
    }

    pub fn stage(&mut self, entry: DirtyEntry) {
        let key = entry.rel_path.clone();
        self.entries.insert(key, entry);
    }

    pub fn remove(&mut self, rel_path: &str) -> Option<DirtyEntry> {
        self.entries.remove(rel_path)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.last_autosave = Instant::now();
    }

    /// Помечает запись конфликтующей, если файл был изменён снаружи при несохранённом черновике.
    /// Не перезаписывает буфер пользователя!
    pub fn mark_conflict(&mut self, rel_path: &str) -> bool {
        if let Some(entry) = self.entries.get_mut(rel_path) {
            entry.conflict_on_disk = true;
            true
        } else {
            false
        }
    }

    pub fn clear_conflict(&mut self, rel_path: &str) -> bool {
        if let Some(entry) = self.entries.get_mut(rel_path) {
            entry.conflict_on_disk = false;
            true
        } else {
            false
        }
    }

    /// Собирает карту оверлея для in-memory валидации `compile_catalog_from_vfs_with_overlay`.
    pub fn to_vfs_overlay(&self) -> BTreeMap<String, Option<String>> {
        let mut map = BTreeMap::new();
        for (rel, entry) in &self.entries {
            if entry.is_delete {
                map.insert(rel.clone(), None);
            } else {
                map.insert(rel.clone(), Some(entry.pending_content.clone()));
            }
        }
        map
    }

    pub fn should_autosave(&self) -> bool {
        !self.entries.is_empty() && self.last_autosave.elapsed() >= AUTOSAVE_INTERVAL
    }

    pub fn mark_autosaved(&mut self) {
        self.last_autosave = Instant::now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::EngineSession;
    use std::fs;
    use std::path::PathBuf;

    fn copy_dir_recursive(src: &std::path::Path, dst: &std::path::Path) {
        fs::create_dir_all(dst).expect("mkdir");
        for item in fs::read_dir(src).expect("read_dir") {
            let entry = item.expect("entry");
            let p = entry.path();
            let target = dst.join(entry.file_name());
            if p.is_dir() {
                copy_dir_recursive(&p, &target);
            } else {
                fs::copy(&p, &target).expect("copy");
            }
        }
    }

    #[test]
    fn dirty_queue_conflict_never_overwrites_buffer() {
        let mut q = DirtyQueue::new();
        q.stage(DirtyEntry {
            rel_path: "common/goods/food.dsl".to_string(),
            target_layer: "base".to_string(),
            disk_base_hash: Some(123),
            pending_content: "good \"good_food\" { name_ru = \"Черновик\" }".to_string(),
            entity_kind: Some(EntityKind::Good),
            entity_id: Some("good_food".to_string()),
            is_new: false,
            is_delete: false,
            conflict_on_disk: false,
        });

        assert!(q.mark_conflict("common/goods/food.dsl"));
        let entry = q.get("common/goods/food.dsl").expect("entry exists");
        assert!(entry.conflict_on_disk);
        assert!(entry.pending_content.contains("Черновик"));
    }

    #[test]
    fn hot_reload_keeps_last_valid_catalog_on_syntax_error() {
        let src_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let tmp_root = std::env::temp_dir().join(format!(
            "kulzzengine_hotreload_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_root);
        fs::create_dir_all(&tmp_root).expect("create tmp_root");
        fs::copy(src_root.join("project.toml"), tmp_root.join("project.toml"))
            .expect("copy project.toml");
        copy_dir_recursive(&src_root.join("game"), &tmp_root.join("game"));

        let mut session =
            EngineSession::load_from_project_dir(&tmp_root).expect("load temp project");
        let prev_rev = session.catalog.revision;
        let prev_day = session.world.day;
        let prev_goods = session.catalog.goods.len();

        // Inject broken syntax into a DSL file on disk.
        let bad_file = tmp_root.join("game/common/goods/food.dsl");
        fs::write(&bad_file, "good \"good_food\" { name_ru = \"unterminated").expect("write bad dsl");

        assert!(!session.reload_catalog_from_disk());
        assert!(session.diagnostics.has_errors());
        assert_eq!(session.catalog.revision, prev_rev);
        assert_eq!(session.catalog.goods.len(), prev_goods);
        assert_eq!(session.world.day, prev_day);

        let _ = fs::remove_dir_all(&tmp_root);
    }
}
