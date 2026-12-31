//! Состояние игрового HUD (`PlayerHudState`) и утилиты форматирования чисел/дат.

use crate::types::PlayerDrawerTab;

/// Долгоживущее состояние интерфейса в режиме игрока (`F10`).
#[derive(Clone, Debug, Default)]
pub struct PlayerHudState {
    pub active_tab: Option<PlayerDrawerTab>,
    pub country_picker_open: bool,
    pub outliner_collapsed: bool,
    pub outliner_provinces_open: bool,
    pub outliner_mechanics_open: bool,
    pub goods_overflow_open: bool,
}

impl PlayerHudState {
    pub fn new() -> Self {
        Self {
            active_tab: None,
            country_picker_open: false,
            outliner_collapsed: false,
            outliner_provinces_open: true,
            outliner_mechanics_open: true,
            goods_overflow_open: false,
        }
    }

    pub fn toggle_tab(&mut self, tab: PlayerDrawerTab) {
        if self.active_tab == Some(tab) {
            self.active_tab = None;
        } else {
            self.active_tab = Some(tab);
        }
    }
}

/// Компактное форматирование населения (`249.0 тыс.`, `1.42 млн`, `842`).
pub fn format_compact_pop(pop: i64) -> String {
    let abs = pop.abs();
    if abs >= 1_000_000 {
        format!("{:.2} млн", pop as f64 / 1_000_000.0)
    } else if abs >= 10_000 {
        format!("{:.1} тыс.", pop as f64 / 1_000.0)
    } else if abs >= 1_000 {
        format!("{:.2} тыс.", pop as f64 / 1_000.0)
    } else {
        format!("{pop}")
    }
}

/// Форматирует `Fixed64` чисто без `.0000`:
/// целые без дробной части (`120`), иначе 1–2 знака (`1.8`, `0.25`).
pub fn format_fixed_2(raw: i64) -> String {
    let sign = if raw < 0 { "-" } else { "" };
    let abs = (raw as i128).abs();
    let rounded_100 = (abs + 50) / 100; // в сотых
    let whole = rounded_100 / 100;
    let frac = rounded_100 % 100;
    if frac == 0 {
        format!("{sign}{whole}")
    } else if frac % 10 == 0 {
        format!("{sign}{whole}.{}", frac / 10)
    } else if whole >= 1 {
        let rounded_10 = (abs + 500) / 1_000;
        let w10 = rounded_10 / 10;
        let f10 = rounded_10 % 10;
        if f10 == 0 {
            format!("{sign}{w10}")
        } else {
            format!("{sign}{w10}.{f10}")
        }
    } else {
        format!("{sign}{whole}.{frac:02}")
    }
}

/// Форматирует `Fixed64` со знаком (`+6`, `-1.5`, `+0.25`).
pub fn format_signed_2(raw: i64) -> String {
    if raw == 0 {
        return "0".to_string();
    }
    let body = format_fixed_2(raw.abs());
    if raw > 0 {
        format!("+{body}")
    } else {
        format!("-{body}")
    }
}

/// Форматирует `Fixed64` как процент (`+15%`, `-10%`).
pub fn format_signed_percent(raw: i64) -> String {
    let sign = if raw > 0 {
        "+"
    } else if raw < 0 {
        "-"
    } else {
        ""
    };
    let abs = (raw as i128).abs();
    let pct_x10 = (abs * 1000 + 5_000) / 10_000;
    if pct_x10 % 10 == 0 {
        format!("{}{}%", sign, pct_x10 / 10)
    } else {
        format!("{}{}.{}%", sign, pct_x10 / 10, pct_x10 % 10)
    }
}

/// Форматирует игровой день в календарную дату (`Год 1 · Мес 2 · Д 14`).
pub fn format_game_date(day: u64) -> String {
    let year = 1 + day / 360;
    let month = 1 + (day % 360) / 30;
    let d = 1 + (day % 30);
    format!("Год {year} · Мес {month:02} · Д {d:02}")
}
