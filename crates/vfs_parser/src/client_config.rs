//! Клиентские настройки презентации: темп симуляции (`скорости 1..=5`) и режим
//! цикла дня/ночи. Живут отдельно от `core_sim`/`SimRules`, поэтому не влияют на
//! `simulation_checksum` (файл лежит в `game/config/`, то есть вне `common/`,
//! `events/`, `history/` и `map/`).
//!
//! Модуль намеренно не тянет `wgpu`/`winit`/`notify`: `editor_ui` получает
//! структуру через снимок, а файловый ввод-вывод делает `render_client`.

use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

/// Относительный путь к файлу настроек внутри каталога базовой игры (`game/`).
pub const CLIENT_TIME_SETTINGS_REL_PATH: &str = "config/time_settings.toml";

/// Абсолютный путь к `game/config/time_settings.toml`.
pub fn client_time_settings_path(project_root: &Path, base_game_dir: &str) -> PathBuf {
    project_root
        .join(base_game_dir)
        .join(CLIENT_TIME_SETTINGS_REL_PATH)
}

/// Режим цикла дня и ночи.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DayNightMode {
    /// Фиксированное время суток (ручной ползунок и пресеты света).
    Fixed,
    /// Привязка к игровому дню: `sim_day` + дробная часть аккумулятора тиков.
    #[default]
    SimDay,
    /// Плавное освещение по дню года (`day_of_year`).
    SimSeason,
}

impl DayNightMode {
    pub const ALL: [Self; 3] = [Self::Fixed, Self::SimDay, Self::SimSeason];

    pub const fn label_ru(self) -> &'static str {
        match self {
            Self::Fixed => "Фиксированное",
            Self::SimDay => "По игровому дню",
            Self::SimSeason => "По сезону",
        }
    }

    /// Крутится ли цикл сам (в `Fixed` время стоит на месте).
    pub const fn is_running(self) -> bool {
        !matches!(self, Self::Fixed)
    }
}

/// Сколько игровых дней проходит за одну реальную секунду на каждой скорости `1..=5`.
///
/// Это темп СИМУЛЯЦИИ (налоги, стройка, механики считаются по игровым дням),
/// а не темп света, поэтому значения сохранены как рабочие:
/// `500/250/100/40/20` мс на день = `2/4/10/25/50` дней за секунду.
pub const DEFAULT_DAYS_PER_SECOND: [f32; 5] = [2.0, 4.0, 10.0, 25.0, 50.0];
pub const DEFAULT_MAX_DT_SEC: f32 = 0.1;
pub const DEFAULT_MAX_STEPS_PER_FRAME: u32 = 4;
/// Один игровой день = один полный оборот суток.
///
/// Именно это связывает свет с игровым временем, которое показывает редактор
/// (`17:00`): полдень — когда часы показывают `12:00`, полночь — `00:00`.
/// Прежний дефолт `30` означал, что полдень наступает через 15 игровых дней —
/// то есть «день» длился полмесяца, что и выглядело как поломка.
pub const DEFAULT_SIM_DAYS_PER_CYCLE: f32 = 1.0;
/// Потолок визуальных оборотов суток в секунду: `0.25` = оборот за 4 секунды.
///
/// Симуляция идёт на `2–50` игровых дней в секунду, поэтому «честные» сутки на
/// каждый игровой день дали бы `2–50` оборотов в секунду — стробоскоп, в котором
/// смену дня и ночи не разглядеть. Потолок превращает это в спокойные ~4 секунды
/// на полный оборот: день сменяется ночью примерно за 2 секунды.
///
/// Где потолок не ограничивает (например, при больших `sim_days_per_cycle`),
/// свет идёт ровно за игровыми часами; где ограничивает — интерфейс говорит об
/// этом прямо, чтобы ползунок «дней на оборот» не выглядел мёртвым.
pub const DEFAULT_MAX_VISUAL_CYCLES_PER_SEC: f32 = 0.25;
pub const DEFAULT_FIXED_TIME_OF_DAY: f32 = 10.5;
/// Игровых дней в году (календарь проекта: 12 месяцев по 30 дней).
pub const DAYS_PER_YEAR: u64 = 360;

pub const MIN_DAYS_PER_SECOND: f32 = 0.01;
pub const MAX_DAYS_PER_SECOND: f32 = 10_000.0;
pub const MIN_MAX_DT_SEC: f32 = 0.001;
pub const MAX_MAX_DT_SEC: f32 = 1.0;
pub const MIN_MAX_STEPS_PER_FRAME: u32 = 1;
pub const MAX_MAX_STEPS_PER_FRAME: u32 = 64;
pub const MIN_SIM_DAYS_PER_CYCLE: f32 = 0.05;
pub const MAX_SIM_DAYS_PER_CYCLE: f32 = 3650.0;
pub const MIN_VISUAL_CYCLES_PER_SEC: f32 = 0.01;
pub const MAX_VISUAL_CYCLES_PER_SEC: f32 = 100.0;
pub const MAX_TIME_OF_DAY: f32 = 24.0;

/// Настраиваемый темп симуляции и цикл дня/ночи.
///
/// Все значения прогоняются через [`ClientTimeSettings::sanitized`], поэтому
/// битый или враждебный TOML не может привести к панике (NaN/отрицательный шаг).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClientTimeSettings {
    /// Дней симуляции за реальную секунду для скоростей `1..=5`.
    pub days_per_second: [f32; 5],
    /// Предохранитель от «пролёта» кучи дней после фриза/сворачивания окна.
    pub max_dt_sec: f32,
    /// Потолок числа тиков за один кадр.
    pub max_steps_per_frame: u32,
    /// Режим цикла дня и ночи.
    pub day_night_mode: DayNightMode,
    /// Сколько игровых дней занимает один полный оборот суток (`SimDay`).
    pub sim_days_per_cycle: f32,
    /// Потолок визуальных оборотов в секунду (чтобы свет не мигал на скорости 5).
    pub max_visual_cycles_per_sec: f32,
    /// Ручное время суток для режима `Fixed`.
    pub fixed_time_of_day: f32,
}

impl Default for ClientTimeSettings {
    fn default() -> Self {
        Self {
            days_per_second: DEFAULT_DAYS_PER_SECOND,
            max_dt_sec: DEFAULT_MAX_DT_SEC,
            max_steps_per_frame: DEFAULT_MAX_STEPS_PER_FRAME,
            day_night_mode: DayNightMode::default(),
            sim_days_per_cycle: DEFAULT_SIM_DAYS_PER_CYCLE,
            max_visual_cycles_per_sec: DEFAULT_MAX_VISUAL_CYCLES_PER_SEC,
            fixed_time_of_day: DEFAULT_FIXED_TIME_OF_DAY,
        }
    }
}

/// Обёртка файла: `[time]` — единственная секция, чтобы позже можно было
/// добавить другие клиентские настройки в тот же файл.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct ClientTimeFile {
    time: ClientTimeSettings,
}

/// Зажимает значение в диапазон, подменяя `NaN`/`inf` на безопасный дефолт.
fn sanitize_f32(value: f32, lo: f32, hi: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(lo, hi)
    } else {
        fallback
    }
}

impl ClientTimeSettings {
    /// Приводит настройки к безопасным диапазонам (идемпотентно).
    pub fn sanitized(mut self) -> Self {
        let d = Self::default();
        for (i, v) in self.days_per_second.iter_mut().enumerate() {
            *v = sanitize_f32(
                *v,
                MIN_DAYS_PER_SECOND,
                MAX_DAYS_PER_SECOND,
                d.days_per_second[i],
            );
        }
        self.max_dt_sec = sanitize_f32(
            self.max_dt_sec,
            MIN_MAX_DT_SEC,
            MAX_MAX_DT_SEC,
            DEFAULT_MAX_DT_SEC,
        );
        self.max_steps_per_frame = self
            .max_steps_per_frame
            .clamp(MIN_MAX_STEPS_PER_FRAME, MAX_MAX_STEPS_PER_FRAME);
        self.sim_days_per_cycle = sanitize_f32(
            self.sim_days_per_cycle,
            MIN_SIM_DAYS_PER_CYCLE,
            MAX_SIM_DAYS_PER_CYCLE,
            DEFAULT_SIM_DAYS_PER_CYCLE,
        );
        self.max_visual_cycles_per_sec = sanitize_f32(
            self.max_visual_cycles_per_sec,
            MIN_VISUAL_CYCLES_PER_SEC,
            MAX_VISUAL_CYCLES_PER_SEC,
            DEFAULT_MAX_VISUAL_CYCLES_PER_SEC,
        );
        self.fixed_time_of_day = sanitize_f32(
            self.fixed_time_of_day,
            0.0,
            MAX_TIME_OF_DAY,
            DEFAULT_FIXED_TIME_OF_DAY,
        )
        .rem_euclid(MAX_TIME_OF_DAY);
        self
    }

    /// Дней за секунду для скорости `1..=5` (значение вне диапазона зажимается).
    pub fn days_per_second_for(&self, speed: u8) -> f32 {
        let idx = speed.clamp(1, 5) as usize - 1;
        sanitize_f32(
            self.days_per_second[idx],
            MIN_DAYS_PER_SECOND,
            MAX_DAYS_PER_SECOND,
            DEFAULT_DAYS_PER_SECOND[idx],
        )
    }

    /// Естественный темп суток в режиме `SimDay`: оборотов в секунду без учёта потолка.
    fn natural_cycles_per_sec(&self, speed: u8) -> f32 {
        self.days_per_second_for(speed)
            / sanitize_f32(
                self.sim_days_per_cycle,
                MIN_SIM_DAYS_PER_CYCLE,
                MAX_SIM_DAYS_PER_CYCLE,
                DEFAULT_SIM_DAYS_PER_CYCLE,
            )
    }

    /// Потолок визуальных оборотов в секунду (защита от мигания света).
    fn visual_cap_per_sec(&self) -> f32 {
        sanitize_f32(
            self.max_visual_cycles_per_sec,
            MIN_VISUAL_CYCLES_PER_SEC,
            MAX_VISUAL_CYCLES_PER_SEC,
            DEFAULT_MAX_VISUAL_CYCLES_PER_SEC,
        )
    }

    /// Сколько оборотов суток реально проходит за секунду в режиме `SimDay`.
    ///
    /// Естественный темп (`дни/с ÷ дней на оборот`) ограничен потолком
    /// `max_visual_cycles_per_sec`, поэтому свет не мигает ни на одной скорости.
    pub fn sim_day_cycles_per_sec(&self, speed: u8) -> f32 {
        self.natural_cycles_per_sec(speed)
            .min(self.visual_cap_per_sec())
    }

    /// Длительность полного оборота суток в реальных секундах (режим `SimDay`).
    pub fn sim_day_seconds_per_cycle(&self, speed: u8) -> f32 {
        1.0 / self.sim_day_cycles_per_sec(speed).max(1e-6)
    }

    /// Задаётся ли темп потолком визуальной скорости, а не отношением «дней на оборот».
    ///
    /// Если `true`, ползунок «дней на оборот» в этом диапазоне ничего не меняет —
    /// интерфейс обязан сказать об этом прямо, иначе настройка выглядит мёртвой.
    pub fn visual_cap_is_binding(&self, speed: u8) -> bool {
        self.natural_cycles_per_sec(speed) > self.visual_cap_per_sec()
    }

    /// Длительность игрового года в реальных секундах (режим `SimSeason`).
    ///
    /// Сезонный свет идёт ровно за игровым календарём и потолком не ограничивается:
    /// за секунду проходит `дни/с` дней из `DAYS_PER_YEAR`.
    pub fn sim_season_seconds_per_year(&self, speed: u8) -> f32 {
        DAYS_PER_YEAR as f32 / self.days_per_second_for(speed)
    }

    /// Читает файл настроек. Отсутствие файла — это не ошибка (тихий дефолт),
    /// а вот нечитаемый/битый файл даёт предупреждение и безопасный откат.
    pub fn load_or_default(path: &Path) -> (Self, Option<String>) {
        let raw = match std::fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                return (Self::default(), None);
            }
            Err(err) => {
                return (
                    Self::default(),
                    Some(format!(
                        "Не удалось прочитать настройки времени '{}': {err}. Взяты значения по умолчанию.",
                        path.display()
                    )),
                );
            }
        };
        match toml::from_str::<ClientTimeFile>(&raw) {
            Ok(file) => (file.time.sanitized(), None),
            Err(err) => (
                Self::default(),
                Some(format!(
                    "Файл настроек времени '{}' повреждён ({err}). Взяты значения по умолчанию.",
                    path.display()
                )),
            ),
        }
    }

    /// Атомарно пишет настройки в TOML.
    pub fn save_to_path(&self, path: &Path) -> io::Result<()> {
        let file = ClientTimeFile {
            time: self.sanitized(),
        };
        let text = toml::to_string_pretty(&file)
            .map_err(|err| io::Error::other(format!("TOML serialize failed: {err}")))?;
        crate::writer::atomic_write_text(path, &text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kulzzengine_time_cfg_{}_{}",
            tag,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn defaults_are_within_sanitized_ranges() {
        let d = ClientTimeSettings::default();
        assert_eq!(d.sanitized(), d);
        assert!(d.days_per_second.iter().all(|v| v.is_finite() && *v > 0.0));
        assert_eq!(d.days_per_second_for(1), d.days_per_second[0]);
        assert_eq!(d.days_per_second_for(5), d.days_per_second[4]);
        // Скорость вне диапазона зажимается, а не паникует.
        assert_eq!(d.days_per_second_for(0), d.days_per_second[0]);
        assert_eq!(d.days_per_second_for(200), d.days_per_second[4]);
    }

    #[test]
    fn sanitize_rejects_nan_and_out_of_range() {
        let broken = ClientTimeSettings {
            days_per_second: [f32::NAN, -5.0, 0.0, f32::INFINITY, 1e30],
            max_dt_sec: f32::NAN,
            max_steps_per_frame: 0,
            day_night_mode: DayNightMode::Fixed,
            sim_days_per_cycle: -1.0,
            max_visual_cycles_per_sec: f32::NAN,
            fixed_time_of_day: 99.0,
        }
        .sanitized();
        assert!(
            broken
                .days_per_second
                .iter()
                .all(|v| v.is_finite() && *v > 0.0)
        );
        assert_eq!(broken.max_dt_sec, DEFAULT_MAX_DT_SEC);
        assert_eq!(broken.max_steps_per_frame, MIN_MAX_STEPS_PER_FRAME);
        assert_eq!(broken.sim_days_per_cycle, MIN_SIM_DAYS_PER_CYCLE);
        assert_eq!(
            broken.max_visual_cycles_per_sec,
            DEFAULT_MAX_VISUAL_CYCLES_PER_SEC
        );
        assert!((0.0..24.0).contains(&broken.fixed_time_of_day));
    }

    #[test]
    fn missing_file_falls_back_to_defaults_silently() {
        let dir = temp_dir("missing");
        let path = client_time_settings_path(&dir, "game");
        let (cfg, warn) = ClientTimeSettings::load_or_default(&path);
        assert_eq!(cfg, ClientTimeSettings::default());
        assert!(warn.is_none(), "missing file must not warn: {warn:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_file_falls_back_with_warning_and_no_panic() {
        let dir = temp_dir("corrupt");
        let path = client_time_settings_path(&dir, "game");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "time = [ этот файл не TOML").unwrap();
        let (cfg, warn) = ClientTimeSettings::load_or_default(&path);
        assert_eq!(cfg, ClientTimeSettings::default());
        assert!(warn.is_some(), "corrupt file must produce a warning");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn round_trip_preserves_values_and_creates_directories() {
        let dir = temp_dir("roundtrip");
        let path = client_time_settings_path(&dir, "game");
        assert!(!path.exists());

        let cfg = ClientTimeSettings {
            days_per_second: [1.5, 3.0, 8.0, 20.0, 20.0],
            max_dt_sec: 0.12,
            max_steps_per_frame: 6,
            day_night_mode: DayNightMode::SimSeason,
            sim_days_per_cycle: 12.5,
            max_visual_cycles_per_sec: 2.5,
            fixed_time_of_day: 18.25,
        };
        cfg.save_to_path(&path).expect("save settings");
        assert!(path.is_file(), "save must create nested directories");

        let (loaded, warn) = ClientTimeSettings::load_or_default(&path);
        assert!(
            warn.is_none(),
            "clean save must load without warning: {warn:?}"
        );
        assert_eq!(loaded, cfg);

        // Повторная запись перезаписывает файл и не ломает парсинг.
        let second = ClientTimeSettings {
            day_night_mode: DayNightMode::Fixed,
            ..cfg
        };
        second.save_to_path(&path).expect("overwrite settings");
        assert_eq!(ClientTimeSettings::load_or_default(&path).0, second);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn partial_file_keeps_other_fields_at_defaults() {
        let dir = temp_dir("partial");
        let path = client_time_settings_path(&dir, "game");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            "[time]\nday_night_mode = \"sim_season\"\nmax_steps_per_frame = 9\n",
        )
        .unwrap();
        let (cfg, warn) = ClientTimeSettings::load_or_default(&path);
        assert!(warn.is_none(), "partial file must parse: {warn:?}");
        assert_eq!(cfg.day_night_mode, DayNightMode::SimSeason);
        assert_eq!(cfg.max_steps_per_frame, 9);
        assert_eq!(cfg.days_per_second, DEFAULT_DAYS_PER_SECOND);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
