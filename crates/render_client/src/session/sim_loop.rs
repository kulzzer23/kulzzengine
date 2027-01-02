use core_sim::{Command, CommandOutcome};
use std::time::{Duration, Instant};

impl super::EngineSession {
    pub(super) fn day_fraction(&self) -> f64 {
        let step = crate::time_clock::step_duration(&self.client_time, self.speed);
        (self.accumulator.as_secs_f64() / step.as_secs_f64()).clamp(0.0, 1.0)
    }

    pub fn update_simulation(&mut self) {
        let now = Instant::now();
        let dt = now.saturating_duration_since(self.last_tick);
        self.last_tick = now;

        self.advance_simulation(dt);
    }

    pub fn update_army_render_progress(&mut self, dt: Duration) {
        if self.paused {
            return;
        }
        let blend = 1.0 - (-8.0 * dt.as_secs_f32().clamp(0.0, 0.05)).exp();
        let ids: Vec<core_sim::ArmyId> = self.world.military.armies.keys().copied().collect();
        for id in ids {
            if let Some(army) = self.world.military.armies.get(&id)
                && !army.path.is_empty()
            {
                let target = (army.move_progress.raw() as f32 / core_sim::Fixed64::SCALE as f32)
                    .clamp(0.0, 1.0);
                let current = self
                    .army_render_progress
                    .get(&id)
                    .copied()
                    .unwrap_or(target);
                self.army_render_progress
                    .insert(id, current + (target - current) * blend);
            } else {
                self.army_render_progress.remove(&id);
            }
        }
    }

    pub fn army_render_progress(&self, id: core_sim::ArmyId) -> f32 {
        self.army_render_progress
            .get(&id)
            .copied()
            .unwrap_or_else(|| {
                self.world
                    .military
                    .armies
                    .get(&id)
                    .map(|army| {
                        (army.move_progress.raw() as f32 / core_sim::Fixed64::SCALE as f32)
                            .clamp(0.0, 1.0)
                    })
                    .unwrap_or(0.0)
            })
    }

    pub(super) fn advance_simulation(&mut self, dt: Duration) {
        if self.paused {
            return;
        }

        let settings = self.client_time.sanitized();
        let plan = crate::time_clock::plan_ticks(self.accumulator, dt, &settings, self.speed);
        self.accumulator = plan.accumulator;

        for _ in 0..plan.steps {
            self.world.step_day();
            self.province_dirty = true;
        }

        // Время суток: `Fixed` держит ручное значение, остальные режимы идут от
        // игрового дня. Ручной ползунок/пресеты переключают флаг `day_night_enabled`,
        // поэтому конфликтующих источников времени не возникает.
        let mode = if self.day_night_enabled {
            settings.day_night_mode
        } else {
            vfs_parser::DayNightMode::Fixed
        };
        let new_hours = if mode == vfs_parser::DayNightMode::Fixed {
            self.time_of_day_hours
                .rem_euclid(crate::time_clock::HOURS_PER_DAY)
        } else {
            crate::time_clock::desired_hours_for(mode, self.world.day, plan.day_fraction, &settings)
                .unwrap_or(self.time_of_day_hours)
        };
        if (new_hours - self.time_of_day_hours).abs() > 1e-4 {
            self.time_of_day_hours = new_hours;
            self.style.apply_time_of_day(new_hours);
            self.style_dirty = true;
        }
    }

    /// Синхронизирует визуальные часы с текущим временем суток (без рывка света).
    pub fn sync_clock(&mut self, hours: f32) {
        self.day_night_clock = crate::time_clock::DayNightClock::new(hours);
    }

    /// Переключает на ручное время суток (`Fixed`) и запоминает его в настройках,
    /// чтобы ползунок и пресеты жили в одном источнике правды.
    pub fn set_fixed_time_of_day(&mut self, hours: f32) {
        let hours = hours.rem_euclid(crate::time_clock::HOURS_PER_DAY);
        self.day_night_enabled = false;
        self.time_of_day_hours = hours;
        let fraction = self.day_fraction();
        self.client_time.day_night_mode = vfs_parser::DayNightMode::Fixed;
        self.accumulator =
            crate::time_clock::step_duration(&self.client_time, self.speed).mul_f64(fraction);
        self.client_time.fixed_time_of_day = hours;
        self.sync_clock(hours);
    }

    /// Живое применение настроек времени: темп, предохранители и режим дня/ночи.
    /// Аккумулятор зажимается под новый шаг, чтобы смена скорости не давала рывка.
    pub fn apply_client_time_settings(&mut self, settings: vfs_parser::ClientTimeSettings) {
        let settings = settings.sanitized();
        let fraction = self.day_fraction();
        self.client_time = settings;
        self.accumulator =
            crate::time_clock::step_duration(&settings, self.speed).mul_f64(fraction);
        self.day_night_enabled = settings.day_night_mode.is_running();
        // В `Fixed` источник правды — само поле времени суток, иначе ползунок
        // в секции настроек не двигал бы свет.
        if !settings.day_night_mode.is_running() {
            self.time_of_day_hours = settings
                .fixed_time_of_day
                .rem_euclid(crate::time_clock::HOURS_PER_DAY);
        }
        self.sync_clock(self.time_of_day_hours);
        self.style.apply_time_of_day(self.time_of_day_hours);
        self.style_dirty = true;
    }

    /// Путь к файлу клиентских настроек времени.
    pub fn time_settings_path(&self) -> std::path::PathBuf {
        vfs_parser::client_time_settings_path(&self.project_dir, &self.vfs.manifest.paths.base_game)
    }

    /// Атомарно сохраняет настройки времени и пишет статус для интерфейса.
    /// Никогда не паникует: ошибка ввода-вывода попадает в статус-строку.
    pub fn save_client_time_settings(&mut self) -> bool {
        let path = self.time_settings_path();
        match self.client_time.sanitized().save_to_path(&path) {
            Ok(()) => {
                self.time_settings_status =
                    Some(format!("Настройки времени сохранены: {}", path.display()));
                true
            }
            Err(err) => {
                self.time_settings_status =
                    Some(format!("Не удалось сохранить настройки времени: {err}"));
                false
            }
        }
    }

    /// Возвращает настройки времени к дефолтам (в памяти, без записи на диск).
    pub fn reset_client_time_settings(&mut self) {
        let defaults = vfs_parser::ClientTimeSettings::default();
        self.day_night_enabled = true;
        self.apply_client_time_settings(defaults);
        self.time_settings_status = Some("Настройки времени сброшены по умолчанию".to_string());
    }

    /// Переключает владельца выбранной сухопутной провинции (`1..country_count`)
    /// для проверки живой перекраски `ProvinceDataBuffer`.
    pub fn cycle_selected_owner(&mut self) {
        let Some(id) = self.selected_province else {
            return;
        };
        let Some(idx) = self.map.index_of_id(id) else {
            return;
        };
        if let Some(def) = self.map.definitions.get(idx)
            && def.is_sea
        {
            return;
        }
        let nation_count = self.world.country_treasuries.len().saturating_sub(1);
        if nation_count == 0 {
            return;
        }
        let cur = self.world.owners[idx];
        let next = if cur == 0 {
            1
        } else {
            ((cur as usize) % nation_count + 1) as u16
        };
        let cmd = Command::SetProvinceOwner {
            province_id: idx as u32,
            new_owner: next,
        };
        match self.world.apply_command(&cmd) {
            Ok(CommandOutcome::Applied) => {
                self.province_dirty = true;
                self.borders_dirty = true;
            }
            Ok(CommandOutcome::NoOp) => {}
            Err(err) => {
                self.diagnostics.push_error(
                    "COMMAND_FAILED",
                    format!("SetProvinceOwner failed: {}", err),
                    None,
                );
            }
        }
    }
}
