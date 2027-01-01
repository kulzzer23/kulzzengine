//! Наблюдатель за файловой системой (`notify 9.0.1`) с debounce ~200 мс и защитой от self-trigger.
//!
//! Компилируется строго за фичей `editor`. Все операции выполняются без блокировки рендер-потока
//! через `std::sync::mpsc`.

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};
use vfs_parser::{bytes_hash, normalize_rel_path};

const DEBOUNCE_WINDOW: Duration = Duration::from_millis(200);
const SELF_WRITE_TTL: Duration = Duration::from_secs(3);

/// Менеджер Hot-Reload для `game/common/`, `<entry_map>/` и активных `mods/*/common/`.
pub struct HotReloadWatcher {
    _watcher: RecommendedWatcher,
    rx: Receiver<notify::Result<Event>>,
    watch_roots: Vec<(PathBuf, String)>,
    pending_paths: BTreeMap<String, PathBuf>,
    last_event_at: Option<Instant>,
    recent_self_writes: BTreeMap<String, (u64, Instant)>,
}

impl HotReloadWatcher {
    /// Создаёт рекурсивный наблюдатель для `game/common/`, папки карты `entry_map` и активных модов.
    pub fn start(
        project_root: &Path,
        base_game_dir: &str,
        entry_map: &str,
        mods_dir: &str,
        active_mods: &[String],
    ) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let mut watcher =
            notify::recommended_watcher(tx).map_err(|e| format!("notify init failed: {e}"))?;

        let mut watch_roots = Vec::new();
        let base_root = project_root.join(base_game_dir);
        let mut watched_base = false;

        let base_common = base_root.join("common");
        if base_common.is_dir() {
            watcher
                .watch(&base_common, RecursiveMode::Recursive)
                .map_err(|e| format!("watch {} failed: {e}", base_common.display()))?;
            watched_base = true;
        }

        for sub in ["gui", "gfx/ui"] {
            let sub_dir = base_root.join(sub);
            if sub_dir.is_dir() {
                if let Err(err) = watcher.watch(&sub_dir, RecursiveMode::Recursive) {
                    tracing::warn!("Hot-reload watch skipped for {}: {err}", sub_dir.display());
                } else {
                    watched_base = true;
                }
            }
        }

        if let Some(norm_map) = normalize_rel_path(entry_map)
            && !norm_map.is_empty()
        {
            let map_dir = base_root.join(&norm_map);
            if map_dir.is_dir() {
                if let Err(err) = watcher.watch(&map_dir, RecursiveMode::NonRecursive) {
                    tracing::warn!("Hot-reload watch skipped for {}: {err}", map_dir.display());
                } else {
                    watched_base = true;
                }
            }
        }

        if watched_base {
            watch_roots.push((base_root, "base".to_string()));
        }

        for mod_id in active_mods {
            let mod_root = project_root.join(mods_dir).join(mod_id);
            let mod_common = mod_root.join("common");
            if mod_common.is_dir() {
                if let Err(err) = watcher.watch(&mod_common, RecursiveMode::Recursive) {
                    tracing::warn!("Hot-reload watch skipped for {}: {err}", mod_common.display());
                } else {
                    watch_roots.push((mod_root, mod_id.clone()));
                }
            }
        }

        Ok(Self {
            _watcher: watcher,
            rx,
            watch_roots,
            pending_paths: BTreeMap::new(),
            last_event_at: None,
            recent_self_writes: BTreeMap::new(),
        })
    }

    /// Регистрирует собственную запись файла (`Ctrl+S`), чтобы игнорировать echo-события `notify`.
    pub fn record_self_write(&mut self, rel_path: &str, hash: u64) {
        if let Some(norm) = normalize_rel_path(rel_path) {
            self.recent_self_writes.insert(norm, (hash, Instant::now()));
        }
    }

    /// Неблокирующе опрашивает канал `notify` и возвращает список изменённых относительных путей,
    /// как только истечёт окно debounce (~200 мс).
    pub fn poll_debounced(&mut self) -> Vec<String> {
        let now = Instant::now();
        self.recent_self_writes
            .retain(|_, (_, ts)| now.saturating_duration_since(*ts) <= SELF_WRITE_TTL);

        while let Ok(res) = self.rx.try_recv() {
            let Ok(event) = res else {
                continue;
            };
            if event.kind.is_access() {
                continue;
            }
            for path in event.paths {
                let ext_ok = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| {
                        e.eq_ignore_ascii_case("dsl")
                            || e.eq_ignore_ascii_case("toml")
                            || e.eq_ignore_ascii_case("png")
                            || e.eq_ignore_ascii_case("gui")
                            || e.eq_ignore_ascii_case("svg")
                    });
                if !ext_ok {
                    continue;
                }
                if let Some(rel) = self.to_rel_path(&path) {
                    self.pending_paths.insert(rel, path);
                    self.last_event_at = Some(now);
                }
            }
        }

        let Some(last) = self.last_event_at else {
            return Vec::new();
        };
        if now.saturating_duration_since(last) < DEBOUNCE_WINDOW {
            return Vec::new();
        }

        self.last_event_at = None;
        let drained = std::mem::take(&mut self.pending_paths);
        let mut ready = BTreeSet::new();

        for (rel, abs_path) in drained {
            if let Some((expected_hash, _)) = self.recent_self_writes.get(&rel)
                && let Ok(bytes) = fs::read(&abs_path)
                && bytes_hash(&bytes) == *expected_hash
            {
                continue;
            }
            ready.insert(rel);
        }

        ready.into_iter().collect()
    }

    fn to_rel_path(&self, abs_path: &Path) -> Option<String> {
        for (root, _layer) in &self.watch_roots {
            if let Ok(rel) = abs_path.strip_prefix(root) {
                let rel_str = rel.to_string_lossy();
                if let Some(norm) = normalize_rel_path(&rel_str)
                    && !norm.is_empty()
                {
                    return Some(norm);
                }
            }
        }
        None
    }
}
