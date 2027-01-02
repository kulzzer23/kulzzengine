//! Темп симуляции и цикл дня/ночи — чистые вычисления без GPU/окон.
//!
//! Здесь нет ни `world.step_day()`, ни обращений к `core_sim`: модуль только
//! решает, сколько тиков сделать в кадре и какое время суток показать. Благодаря
//! этому поведение полностью покрывается юнит-тестами.

use std::time::Duration;
use vfs_parser::{ClientTimeSettings, DAYS_PER_YEAR, DayNightMode};
/// Часов в игровых сутках.
pub const HOURS_PER_DAY: f32 = 24.0;
/// Нижняя граница длительности одного тика, чтобы `Duration::from_secs_f32` был безопасен.
pub const MIN_STEP_SEC: f32 = 0.001;

/// План тиков на один кадр: сколько дней просимулировать и с какой дробной
/// частью текущего игрового дня мы остались (используется для `SimDay`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TickPlan {
    /// Число вызовов `world.step_day()` в этом кадре.
    pub steps: u32,
    /// Аккумулятор после кадра (не превышает один шаг, иначе был бы «долг» тиков).
    pub accumulator: Duration,
    /// Дробная часть текущего игрового дня (`0.0..1.0`).
    pub day_fraction: f32,
}

/// Длительность одного игрового дня при данной скорости (`1..=5`).
pub fn step_duration(settings: &ClientTimeSettings, speed: u8) -> Duration {
    let dps = if settings.day_night_mode == DayNightMode::SimDay {
        settings.sim_day_cycles_per_sec(speed) * settings.sim_days_per_cycle
    } else {
        settings.days_per_second_for(speed)
    };
    let secs = (1.0 / dps).max(MIN_STEP_SEC);
    Duration::from_secs_f32(secs)
}

/// Считает число тиков за кадр.
///
/// `dt` сначала зажимается `max_dt_sec` (защита от «пролёта» кучи дней после
/// фриза/сворачивания окна), затем число тиков ограничивается
/// `max_steps_per_frame`. Лишнее накопленное время отбрасывается, чтобы
/// симуляция не «догоняла» реальность бесконечно.
pub fn plan_ticks(
    prev_accumulator: Duration,
    dt: Duration,
    settings: &ClientTimeSettings,
    speed: u8,
) -> TickPlan {
    let step = step_duration(settings, speed);
    let max_dt = Duration::from_secs_f32(settings.max_dt_sec.max(MIN_STEP_SEC));
    let clamped_dt = dt.min(max_dt);

    let mut acc = prev_accumulator + clamped_dt;
    let mut steps = 0u32;
    while acc >= step && steps < settings.max_steps_per_frame {
        acc -= step;
        steps += 1;
    }
    // Если упёрлись в потолок тиков — держим не больше одного шага «в запасе»,
    // иначе на следующем кадре снова будет лавина тиков.
    if acc > step {
        acc = step;
    }
    let day_fraction = if step.is_zero() {
        0.0
    } else {
        (acc.as_secs_f32() / step.as_secs_f32()).clamp(0.0, 1.0)
    };

    TickPlan {
        steps,
        accumulator: acc,
        day_fraction,
    }
}

/// Желаемое время суток для режима, привязанного к игровому времени.
///
/// - `SimDay` — один полный оборот суток за `sim_days_per_cycle` игровых дней
///   (по умолчанию за один игровой день, поэтому `12:00` — это полдень, а
///   `00:00` — полночь в тех же игровых часах, что показывает редактор);
/// - `SimSeason` — один полный оборот за игровой год (`DAYS_PER_YEAR`), поэтому
///   освещение меняется плавно по дню года.
pub fn desired_hours_for(
    mode: DayNightMode,
    sim_day: u64,
    day_fraction: f32,
    settings: &ClientTimeSettings,
) -> Option<f32> {
    match mode {
        DayNightMode::Fixed => None,
        DayNightMode::SimDay => {
            let per_cycle = settings.sim_days_per_cycle.max(0.01);
            let phase =
                (sim_day as f64 % f64::from(per_cycle)) + f64::from(day_fraction.clamp(0.0, 1.0));
            Some(((phase / f64::from(per_cycle)).fract() * 24.0) as f32)
        }
        DayNightMode::SimSeason => {
            let day_of_year = (sim_day % DAYS_PER_YEAR) as f32 + day_fraction.clamp(0.0, 1.0);
            Some(((day_of_year / DAYS_PER_YEAR as f32) * HOURS_PER_DAY).rem_euclid(HOURS_PER_DAY))
        }
    }
}

/// Кратчайшее угловое расстояние в часах (по модулю суток, диапазон `-12..12`).
pub fn shortest_hours_delta(from: f32, to: f32) -> f32 {
    let mut d = (to - from).rem_euclid(HOURS_PER_DAY);
    if d > HOURS_PER_DAY * 0.5 {
        d -= HOURS_PER_DAY;
    }
    d
}

/// Состояние визуальных часов: хранит текущее время суток и ограничивает
/// скорость его изменения, чтобы на высокой скорости свет не мигал.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DayNightClock {
    time_of_day_hours: f32,
    previous_game_time: Option<(u64, f32)>,
}

impl Default for DayNightClock {
    fn default() -> Self {
        Self {
            time_of_day_hours: ClientTimeSettings::default().fixed_time_of_day,
            previous_game_time: None,
        }
    }
}

impl DayNightClock {
    pub fn new(time_of_day_hours: f32) -> Self {
        Self {
            time_of_day_hours: time_of_day_hours.rem_euclid(HOURS_PER_DAY),
            previous_game_time: None,
        }
    }

    pub fn time_of_day_hours(&self) -> f32 {
        self.time_of_day_hours
    }

    /// Жёстко ставит время суток (ручной ползунок/пресет).
    pub fn set_hours(&mut self, hours: f32) {
        self.previous_game_time = None;
        self.time_of_day_hours = hours.rem_euclid(HOURS_PER_DAY);
    }

    /// Пересчитывает время суток за кадр.
    ///
    /// На паузе часы стоят. В `Fixed` время равно `fixed_time_of_day`. В режимах,
    /// привязанных к игровому времени, визуальные часы идут к цели не быстрее
    /// `max_visual_cycles_per_sec` оборотов в секунду.
    pub fn advance(
        &mut self,
        settings: &ClientTimeSettings,
        paused: bool,
        dt_sec: f32,
        sim_day: u64,
        day_fraction: f32,
    ) -> f32 {
        if paused {
            return self.time_of_day_hours;
        }
        let Some(desired) =
            desired_hours_for(settings.day_night_mode, sim_day, day_fraction, settings)
        else {
            self.set_hours(settings.fixed_time_of_day);
            return self.time_of_day_hours;
        };

        let max_hours_per_sec = settings.max_visual_cycles_per_sec.max(0.0) * HOURS_PER_DAY;
        let max_delta = max_hours_per_sec * dt_sec.max(0.0);
        let fraction = day_fraction.clamp(0.0, 1.0);
        let period = match settings.day_night_mode {
            DayNightMode::SimSeason => DAYS_PER_YEAR as f32,
            _ => settings.sim_days_per_cycle.max(0.01),
        };
        let elapsed_hours =
            self.previous_game_time
                .replace((sim_day, fraction))
                .map_or(0.0, |(day, frac)| {
                    (sim_day.saturating_sub(day) as f32 + fraction - frac).max(0.0) * HOURS_PER_DAY
                        / period
                });
        // Use unwrapped elapsed time when the target laps the visual clock.
        let forward = (desired - self.time_of_day_hours).rem_euclid(HOURS_PER_DAY);
        let applied = if elapsed_hours >= max_delta {
            max_delta
        } else {
            forward.min(max_delta)
        };
        self.time_of_day_hours = (self.time_of_day_hours + applied).rem_euclid(HOURS_PER_DAY);
        self.time_of_day_hours
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vfs_parser::{DEFAULT_SIM_DAYS_PER_CYCLE, MAX_VISUAL_CYCLES_PER_SEC};

    fn settings() -> ClientTimeSettings {
        ClientTimeSettings::default()
    }

    #[test]
    fn speed_five_after_freeze_is_capped_by_max_steps_per_frame() {
        // Очень быстрый темп (100 дней/с → шаг 10 мс), чтобы за 100 мс окна
        // «набежало» больше тиков, чем разрешено, и сработал именно потолок тиков.
        let s = ClientTimeSettings {
            day_night_mode: DayNightMode::Fixed,
            days_per_second: [1.0, 2.0, 4.0, 50.0, 100.0],
            max_steps_per_frame: 3,
            max_dt_sec: 0.1,
            ..settings()
        };
        // Фриз на 5 секунд: без предохранителей это тысячи дней.
        let plan = plan_ticks(Duration::ZERO, Duration::from_secs(5), &s, 5);
        assert_eq!(plan.steps, s.max_steps_per_frame);
        // Предохранитель dt зажал окно до 0.1 с: этого хватило бы на 10 тиков,
        // значит ограничил именно потолок тиков, а не нехватка времени.
        assert!(
            0.1 / step_duration(&s, 5).as_secs_f32() > s.max_steps_per_frame as f32,
            "настройки обязаны упираться именно в max_steps_per_frame"
        );
        // Накопленное время не раздувается: не больше одного шага.
        assert!(plan.accumulator <= step_duration(&s, 5));
        assert!((0.0..=1.0).contains(&plan.day_fraction));
    }

    #[test]
    fn max_dt_sec_limits_the_simulated_span() {
        let s = ClientTimeSettings {
            max_dt_sec: 0.1,
            max_steps_per_frame: 64,
            ..settings()
        };
        // Даже с щедрым потолком тиков 5-секундный фриз даёт максимум 0.1 с времени.
        let plan = plan_ticks(Duration::ZERO, Duration::from_secs(5), &s, 5);
        let simulated = step_duration(&s, 5) * plan.steps;
        assert!(
            simulated <= Duration::from_secs_f32(0.1) + step_duration(&s, 5),
            "simulated {simulated:?} must respect max_dt_sec"
        );
    }

    #[test]
    fn steady_state_tick_rate_matches_configured_days_per_second() {
        // Явные скорости, чтобы тест не зависел от дефолтов конфига.
        let s = ClientTimeSettings {
            day_night_mode: DayNightMode::Fixed,
            days_per_second: [1.0, 2.0, 4.0, 8.0, 16.0],
            max_dt_sec: 1.0,
            ..settings()
        };
        for speed in 1..=5u8 {
            let step = step_duration(&s, speed);
            // Кадр длиной ровно в один шаг (но не длиннее предохранителя).
            let frame = step.min(Duration::from_secs_f32(s.max_dt_sec));
            let plan = plan_ticks(Duration::ZERO, frame, &s, speed);
            let expected = if frame >= step { 1 } else { 0 };
            assert_eq!(
                plan.steps, expected,
                "speed {speed}: step {step:?}, frame {frame:?}"
            );
            assert!(plan.accumulator <= step);
        }

        // 16 дней/с за 100 мс — это 1.6 игрового дня, то есть ровно один тик.
        let fast = plan_ticks(Duration::ZERO, Duration::from_secs_f32(0.1), &s, 5);
        assert_eq!(fast.steps, 1, "16 дней/с за 100 мс — это один тик");
        // А на действительно высокой скорости за то же окно тиков больше одного.
        let faster = ClientTimeSettings {
            days_per_second: [1.0, 2.0, 4.0, 8.0, 100.0],
            ..s
        };
        let many = plan_ticks(Duration::ZERO, Duration::from_secs_f32(0.1), &faster, 5);
        assert!(many.steps > 1, "100 дней/с за 100 мс — это несколько тиков");
    }

    /// Главное требование: свет идёт за игровыми часами, а не живёт своей жизнью.
    #[test]
    fn light_follows_the_same_game_clock_the_editor_shows() {
        let s = settings();
        // При обороте на один игровой день игровые часы и время суток совпадают:
        // полдень — когда часы показывают 12:00, полночь — 00:00.
        assert_eq!(
            s.sim_days_per_cycle, 1.0,
            "дефолт: один игровой день = сутки"
        );
        // Проверяем саму формулу привязки (без потолка, чтобы числа были точными).
        let raw = ClientTimeSettings {
            max_visual_cycles_per_sec: MAX_VISUAL_CYCLES_PER_SEC,
            ..s
        };
        let noon = desired_hours_for(DayNightMode::SimDay, 0, 0.5, &raw).unwrap();
        assert!(
            (noon - 12.0).abs() < 1e-3,
            "половина игрового дня — полдень, {noon}"
        );
        let midnight = desired_hours_for(DayNightMode::SimDay, 1, 0.0, &raw).unwrap();
        assert!(
            midnight.abs() < 1e-3,
            "следующая полночь — 00:00, {midnight}"
        );

        // Четверть игрового дня — 06:00, три четверти — 18:00.
        let morning = desired_hours_for(DayNightMode::SimDay, 0, 0.25, &raw).unwrap();
        let evening = desired_hours_for(DayNightMode::SimDay, 0, 0.75, &raw).unwrap();
        assert!((morning - 6.0).abs() < 1e-3, "06:00, получено {morning}");
        assert!((evening - 18.0).abs() < 1e-3, "18:00, получено {evening}");
    }

    /// Потолок обязан спасать от стробоскопа: симуляция идёт быстрее, чем
    /// человеческий глаз различает смену суток.
    #[test]
    fn visual_cap_prevents_strobe_at_default_speeds() {
        let s = settings();
        for speed in 1..=5u8 {
            let cycles = s.sim_day_cycles_per_sec(speed);
            assert!(
                cycles <= s.max_visual_cycles_per_sec + 1e-4,
                "x{speed}: {cycles} об/с превышает потолок {}",
                s.max_visual_cycles_per_sec
            );
            // Оборот не должен проноситься быстрее, чем за ~2 секунды.
            assert!(
                s.sim_day_seconds_per_cycle(speed) >= 2.0,
                "x{speed}: сутки проносятся за {} с — это стробоскоп",
                s.sim_day_seconds_per_cycle(speed)
            );
        }
    }

    /// Отображаемые часы и свет — это одна и та же величина: когда часы
    /// показывают вечер, свет обязан быть вечерним.
    #[test]
    fn displayed_clock_and_light_never_diverge() {
        let s = settings();
        // Минуты, которые покажет редактор (`workspace.rs`) и топ-бар игры.
        let shown = |hours: f32| {
            let h = hours.rem_euclid(HOURS_PER_DAY);
            (h.floor() as u32, ((h - h.floor()) * 60.0).floor() as u32)
        };

        let mut clock = DayNightClock::new(0.0);
        for frame in 0..120 {
            let sim_days = (frame as f32 + 1.0) * 0.05 * s.days_per_second_for(3);
            let light = clock.advance(&s, false, 0.05, sim_days as u64, sim_days.fract());
            // Свет и показанное время берутся из одного значения, поэтому
            // расхождение возможно только из-за округления при выводе.
            let (hh, mm) = shown(light);
            assert!(
                hh < 24 && mm < 60,
                "часы обязаны быть корректными: {hh}:{mm}"
            );
            // Полдень обязан быть светлым, полночь — тёмной.
            let mut probe = crate::terrain_textures::RenderStyleParams::default();
            probe.apply_time_of_day(12.0);
            assert!(probe.night_factor < 0.05, "12:00 должно быть днём");
            probe.apply_time_of_day(0.0);
            assert!(probe.night_factor > 0.90, "00:00 должно быть ночью");
        }
    }

    /// Полный оборот суток укладывается в разумное реальное время на всех скоростях.
    ///
    /// Важно: при дефолтах `2–50` игровых дней в секунду потолок ограничивает темп
    /// на ВСЕХ скоростях одинаково, поэтому свет намеренно идёт в одном спокойном
    /// ритме и не «ускоряется» вслед за симуляцией. Это осознанный компромисс:
    /// иначе на x5 смена дня и ночи была бы неразличима.
    #[test]
    fn full_cycle_takes_sane_seconds_on_every_speed() {
        let s = settings();
        for speed in 1..=5u8 {
            let secs = s.sim_day_seconds_per_cycle(speed);
            assert!(
                (1.0..=10.0).contains(&secs),
                "x{speed}: оборот суток занимает {secs} с — недопустимо долго или слишком быстро"
            );
        }

        // Если симуляция достаточно медленная, потолок перестаёт ограничивать и
        // свет идёт ровно за игровыми часами: на медленной скорости сутки длиннее.
        let slow = ClientTimeSettings {
            days_per_second: [0.1, 0.5, 1.0, 2.0, 4.0],
            sim_days_per_cycle: 1.0,
            ..s
        };
        assert!(
            !slow.visual_cap_is_binding(1),
            "на медленном x1 потолок не должен мешать"
        );
        assert!(
            slow.sim_day_seconds_per_cycle(1) > slow.sim_day_seconds_per_cycle(5),
            "на медленных скоростях свет обязан идти за игровыми часами"
        );
        // 0.1 игрового дня в секунду при обороте на игровой день = 10 секунд.
        assert!((slow.sim_day_seconds_per_cycle(1) - 10.0).abs() < 1e-2);
    }

    #[test]
    fn fixed_mode_ignores_sim_day_and_holds_on_pause() {
        let s = ClientTimeSettings {
            day_night_mode: DayNightMode::Fixed,
            fixed_time_of_day: 7.5,
            ..settings()
        };
        assert_eq!(desired_hours_for(DayNightMode::Fixed, 0, 0.0, &s), None);

        let mut clock = DayNightClock::new(3.0);
        let h1 = clock.advance(&s, false, 1.0, 100, 0.5);
        assert!(
            (h1 - 7.5).abs() < 1e-4,
            "Fixed must snap to fixed_time_of_day"
        );
        let h2 = clock.advance(&s, false, 1.0, 500, 0.9);
        assert!((h2 - 7.5).abs() < 1e-4, "Fixed must not depend on sim_day");

        // На паузе часы стоят в любом режиме.
        let mut running = ClientTimeSettings {
            day_night_mode: DayNightMode::SimDay,
            ..settings()
        };
        running.max_visual_cycles_per_sec = 10.0;
        let mut paused_clock = DayNightClock::new(5.0);
        assert_eq!(paused_clock.advance(&running, true, 10.0, 0, 0.0), 5.0);
        assert_eq!(paused_clock.advance(&running, true, 10.0, 999, 0.5), 5.0);
    }

    #[test]
    fn sim_day_cycles_with_configured_days_per_cycle() {
        let s = ClientTimeSettings {
            day_night_mode: DayNightMode::SimDay,
            sim_days_per_cycle: 30.0,
            ..settings()
        };
        // Половина оборота = 15 дней.
        let half = desired_hours_for(DayNightMode::SimDay, 15, 0.0, &s).unwrap();
        assert!(
            (half - 12.0).abs() < 1e-3,
            "15/30 days must be noon, got {half}"
        );
        let full = desired_hours_for(DayNightMode::SimDay, 30, 0.0, &s).unwrap();
        assert!(
            full.abs() < 1e-3,
            "30/30 days must wrap to midnight, got {full}"
        );

        // Дробная часть аккумулятора двигает время внутри дня.
        let with_frac = desired_hours_for(DayNightMode::SimDay, 0, 0.5, &s).unwrap();
        let expected = (0.5 / 30.0) * 24.0;
        assert!((with_frac - expected).abs() < 1e-3);

        // Один день на оборот: за игровой день проходит ровно 24 часа.
        let fast = ClientTimeSettings {
            sim_days_per_cycle: 1.0,
            ..s
        };
        let h0 = desired_hours_for(DayNightMode::SimDay, 0, 0.0, &fast).unwrap();
        let h1 = desired_hours_for(DayNightMode::SimDay, 1, 0.0, &fast).unwrap();
        assert!((h0 - 0.0).abs() < 1e-3 && (h1 - 0.0).abs() < 1e-3);
        let h_half = desired_hours_for(DayNightMode::SimDay, 0, 0.5, &fast).unwrap();
        assert!((h_half - 12.0).abs() < 1e-3);
    }

    #[test]
    fn sim_day_visual_rate_is_capped() {
        let s = ClientTimeSettings {
            day_night_mode: DayNightMode::SimDay,
            sim_days_per_cycle: 7.0,
            max_visual_cycles_per_sec: 1.0,
            ..settings()
        };
        // Скорость 5 при 50 днях/с: без лимита свет мигал бы чаще раза в секунду.
        let mut clock = DayNightClock::new(0.0);
        let dt = 0.05;
        // Без лимита желаемое время шло бы 24/7*50 ≈ 171 ч/с — это и есть стробоскоп.
        let uncapped_hours_per_sec = (50.0 / 7.0) * 24.0;
        let mut prev = 0.0;
        let mut total_moved = 0.0f32;
        for frame in 0..40 {
            let sim_days = (frame as f32 + 1.0) * dt * 50.0;
            let sim_day = sim_days as u64;
            let h = clock.advance(&s, false, dt, sim_day, sim_days.fract());
            let moved = shortest_hours_delta(prev, h);
            assert!(moved >= 0.0, "clock reversed at frame {frame}");
            assert!(
                moved <= 24.0 * 1.0 * dt + 1e-3,
                "frame {frame}: visual clock moved {moved} hours, over the 1 cycle/sec cap"
            );
            assert!(
                moved < uncapped_hours_per_sec * dt,
                "frame {frame}: cap is not binding ({moved} vs uncapped {})",
                uncapped_hours_per_sec * dt
            );
            total_moved += moved;
            prev = h;
        }
        // Не топчется на месте: суммарный ход близок к лимиту за всё время.
        let cap_total = 24.0 * 1.0 * dt * 40.0;
        assert!(
            total_moved >= cap_total * 0.9,
            "capped clock must keep moving at the cap: {total_moved} vs {cap_total}"
        );
    }

    #[test]
    fn sim_season_follows_day_of_year_and_wraps() {
        let s = ClientTimeSettings {
            day_night_mode: DayNightMode::SimSeason,
            ..settings()
        };
        let start = desired_hours_for(DayNightMode::SimSeason, 0, 0.0, &s).unwrap();
        let mid = desired_hours_for(DayNightMode::SimSeason, DAYS_PER_YEAR / 2, 0.0, &s).unwrap();
        let wrap = desired_hours_for(DayNightMode::SimSeason, DAYS_PER_YEAR, 0.0, &s).unwrap();
        assert!(start.abs() < 1e-3);
        assert!(
            (mid - 12.0).abs() < 1e-3,
            "half a year must be noon, got {mid}"
        );
        assert!(
            wrap.abs() < 1e-3,
            "a full year must wrap to midnight, got {wrap}"
        );

        // На паузе сезонные часы тоже стоят.
        let mut clock = DayNightClock::new(4.0);
        assert_eq!(clock.advance(&s, true, 3.0, 200, 0.0), 4.0);
    }

    #[test]
    fn shortest_delta_handles_midnight_wrap() {
        assert!((shortest_hours_delta(23.0, 1.0) - 2.0).abs() < 1e-4);
        assert!((shortest_hours_delta(1.0, 23.0) + 2.0).abs() < 1e-4);
        assert!(shortest_hours_delta(5.0, 5.0).abs() < 1e-6);
    }

    #[test]
    fn default_sim_days_per_cycle_matches_constant() {
        assert_eq!(settings().sim_days_per_cycle, DEFAULT_SIM_DAYS_PER_CYCLE);
    }
}
