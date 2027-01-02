use crate::sdk::{
    BinReader, BinWriter, ConfigValue, FieldKind, FieldSpec, GameSignal, IdRemapView, ModifierSink,
    ModifierSlot, ModuleCmd, ModuleDiag, ModuleId, ModuleLoadError, ModuleManifest, OpId, OpSpec,
    ParamSpec, TickMask, UiModuleItem, UiModulePanel, UiTone, WorldCtx, WorldRead,
};
use crate::{CommandError, CommandOutcome, Fixed64};
use xxhash_rust::xxh3::Xxh3;

pub const SLUG: &str = "war_exhaustion";
pub const MANIFEST_ID: u32 = crate::sdk::module_id_from_slug(SLUG);

#[derive(Clone, Debug)]
pub struct WarExhaustion {
    pub exhaustion: Vec<Fixed64>,
    pub last_propaganda_day: Vec<u32>,
    pub monthly_decay: Fixed64,
    pub war_drift: Fixed64,
    pub battle_loss_gain: Fixed64,
    pub capture_gain: Fixed64,
    pub propaganda_cost: Fixed64,
    pub propaganda_relief: Fixed64,
    pub propaganda_cooldown_days: u32,
}

impl Default for WarExhaustion {
    fn default() -> Self {
        Self {
            exhaustion: Vec::new(),
            last_propaganda_day: Vec::new(),
            monthly_decay: Fixed64::from_raw(100),
            war_drift: Fixed64::from_raw(50),
            battle_loss_gain: Fixed64::from_raw(500),
            capture_gain: Fixed64::from_raw(1_000),
            propaganda_cost: Fixed64::from_int(10),
            propaganda_relief: Fixed64::from_raw(2_000),
            propaganda_cooldown_days: 30,
        }
    }
}

impl WarExhaustion {
    fn ensure_country_count(&mut self, count: usize) {
        if self.exhaustion.len() < count {
            self.exhaustion.resize(count, Fixed64::ZERO);
            self.last_propaganda_day.resize(count, 0);
        }
    }
    fn clamp_add(raw: i64, delta: i64) -> Fixed64 {
        Fixed64::from_raw((raw as i128 + delta as i128).clamp(0, 1_000_000) as i64)
    }
    fn format_fixed(v: Fixed64) -> String {
        let raw = v.raw() as i128;
        let whole = raw / Fixed64::SCALE as i128;
        let frac = (raw % Fixed64::SCALE as i128).abs();
        format!("{}.{frac:04}", whole)
    }
}

static PARAMS: &[ParamSpec] = &[ParamSpec {
    name: "none",
    label_ru: "Без параметров",
}];
static OPS: &[OpSpec] = &[OpSpec {
    op: OpId(1),
    name: "propaganda",
    label_ru: "Военная пропаганда",
    params: PARAMS,
}];

static FIELDS: &[FieldSpec] = &[
    FieldSpec {
        name: "monthly_decay",
        label_ru: "Месячное снижение усталости",
        kind: FieldKind::Fixed {
            min: Fixed64::ZERO,
            max: Fixed64::from_int(100),
            default: Fixed64::from_raw(100),
        },
    },
    FieldSpec {
        name: "war_drift",
        label_ru: "Рост усталости в войне",
        kind: FieldKind::Fixed {
            min: Fixed64::ZERO,
            max: Fixed64::from_int(100),
            default: Fixed64::from_raw(50),
        },
    },
    FieldSpec {
        name: "battle_loss_gain",
        label_ru: "Рост усталости после боя",
        kind: FieldKind::Fixed {
            min: Fixed64::ZERO,
            max: Fixed64::from_int(100),
            default: Fixed64::from_raw(500),
        },
    },
    FieldSpec {
        name: "capture_gain",
        label_ru: "Рост усталости после захвата",
        kind: FieldKind::Fixed {
            min: Fixed64::ZERO,
            max: Fixed64::from_int(100),
            default: Fixed64::from_raw(1000),
        },
    },
    FieldSpec {
        name: "propaganda_cost",
        label_ru: "Стоимость пропаганды",
        kind: FieldKind::Fixed {
            min: Fixed64::ZERO,
            max: Fixed64::from_int(1000),
            default: Fixed64::from_int(10),
        },
    },
    FieldSpec {
        name: "propaganda_relief",
        label_ru: "Снижение усталости",
        kind: FieldKind::Fixed {
            min: Fixed64::ZERO,
            max: Fixed64::from_int(100),
            default: Fixed64::from_raw(2000),
        },
    },
    FieldSpec {
        name: "propaganda_cooldown_days",
        label_ru: "Кулдаун пропаганды (дни)",
        kind: FieldKind::Int {
            min: 0,
            max: 3650,
            default: 30,
        },
    },
];

impl crate::sdk::SimModule for WarExhaustion {
    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: ModuleId(MANIFEST_ID),
            slug: SLUG,
            version: 1,
            name_ru: "Военная усталость",
            depends_on: &[],
            priority: 100,
            tick_mask: TickMask::MONTH | TickMask::SIGNALS_ONLY,
        }
    }
    fn ops(&self) -> &'static [OpSpec] {
        OPS
    }
    fn config_schema(&self) -> &'static [FieldSpec] {
        FIELDS
    }
    fn apply_config(&mut self, values: &[ConfigValue]) -> bool {
        if values.len() != FIELDS.len() {
            return false;
        }
        for (index, value) in values.iter().enumerate() {
            match (index, value) {
                (0, ConfigValue::Fixed(v)) if v.raw() >= 0 => self.monthly_decay = *v,
                (1, ConfigValue::Fixed(v)) if v.raw() >= 0 => self.war_drift = *v,
                (2, ConfigValue::Fixed(v)) if v.raw() >= 0 => self.battle_loss_gain = *v,
                (3, ConfigValue::Fixed(v)) if v.raw() >= 0 => self.capture_gain = *v,
                (4, ConfigValue::Fixed(v)) if v.raw() >= 0 => self.propaganda_cost = *v,
                (5, ConfigValue::Fixed(v)) if v.raw() >= 0 => self.propaganda_relief = *v,
                (6, ConfigValue::Int(v)) if *v >= 0 => {
                    self.propaganda_cooldown_days = (*v as u64).min(u32::MAX as u64) as u32
                }
                _ => return false,
            }
        }
        true
    }
    fn contribute_modifiers(
        &self,
        country: crate::CountryId,
        _read: &WorldRead<'_>,
        sink: &mut ModifierSink,
    ) {
        let Some(value) = self.exhaustion.get(country.0 as usize).copied() else {
            return;
        };
        let drift = Fixed64::from_raw(
            ((-(value.raw() as i128)).clamp(i64::MIN as i128, i64::MAX as i128)) as i64,
        );
        sink.add(ModuleId(MANIFEST_ID), ModifierSlot::StabilityDrift, drift);
    }
    fn on_signal(&mut self, signal: &GameSignal, ctx: &mut WorldCtx<'_>) {
        let country_count = ctx.core.country_treasuries.len();
        self.ensure_country_count(country_count);
        match *signal {
            GameSignal::MonthTick { .. } => {
                for (i, value) in self.exhaustion.iter_mut().enumerate() {
                    let at_war = ctx
                        .core
                        .military
                        .war_pairs
                        .iter()
                        .any(|(a, b)| a.0 as usize == i || b.0 as usize == i);
                    let next = if at_war {
                        value.raw() as i128 + self.war_drift.raw() as i128
                            - self.monthly_decay.raw() as i128
                    } else {
                        value.raw() as i128 - self.monthly_decay.raw() as i128
                    };
                    *value = Fixed64::from_raw(next.clamp(0, 1_000_000) as i64);
                }
            }
            GameSignal::WarDeclared { a, b } => {
                for country in [a, b] {
                    let i = country.0 as usize;
                    if i < self.exhaustion.len() {
                        self.exhaustion[i] =
                            Self::clamp_add(self.exhaustion[i].raw(), self.war_drift.raw());
                    }
                }
            }
            GameSignal::PeaceMade { .. } => {}
            GameSignal::ProvinceCaptured { by, .. } => {
                let i = by.0 as usize;
                if i < self.exhaustion.len() {
                    self.exhaustion[i] =
                        Self::clamp_add(self.exhaustion[i].raw(), self.capture_gain.raw());
                }
            }
            GameSignal::BattleFinished {
                prov: _,
                winner,
                loser,
            } => {
                for country in [winner, loser] {
                    let i = country.0 as usize;
                    if i < self.exhaustion.len() {
                        let delta = if country == loser {
                            self.battle_loss_gain.raw()
                        } else {
                            -self.battle_loss_gain.raw() / 2
                        };
                        self.exhaustion[i] = if delta >= 0 {
                            Self::clamp_add(self.exhaustion[i].raw(), delta)
                        } else {
                            Fixed64::from_raw(
                                (self.exhaustion[i].raw() as i128 + delta as i128)
                                    .clamp(0, 1_000_000) as i64,
                            )
                        };
                    }
                }
            }
            GameSignal::ArmyDisbanded { .. }
            | GameSignal::DayTick { .. }
            | GameSignal::EventResolved { .. }
            | GameSignal::Custom { .. } => {}
        }
    }
    fn handle_cmd(
        &mut self,
        cmd: &ModuleCmd,
        ctx: &mut WorldCtx<'_>,
    ) -> Result<CommandOutcome, CommandError> {
        if cmd.module != ModuleId(MANIFEST_ID) || cmd.op != OpId(1) {
            return Err(CommandError::InvalidMechanic);
        }
        let i = cmd.actor.0 as usize;
        if i >= ctx.core.country_treasuries.len() {
            return Err(CommandError::InvalidCountry);
        }
        self.ensure_country_count(ctx.core.country_treasuries.len());
        let day = ctx.core.day as u32;
        let last = self.last_propaganda_day[i];
        if day.saturating_sub(last) < self.propaganda_cooldown_days && last != 0 {
            return Err(CommandError::ActionOnCooldown);
        }
        match ctx.debit_treasury(crate::CountryId(cmd.actor.0), self.propaganda_cost) {
            Ok(()) => {}
            Err(crate::EconError::InsufficientFunds) => {
                return Err(CommandError::InsufficientFunds);
            }
            Err(err) => return Err(CommandError::Econ(err)),
        }
        self.exhaustion[i] = Fixed64::from_raw(
            (self.exhaustion[i].raw() as i128 - self.propaganda_relief.raw() as i128)
                .clamp(0, 1_000_000) as i64,
        );
        self.last_propaganda_day[i] = day;
        ctx.core.command_seq = ctx.core.command_seq.wrapping_add(1);
        Ok(CommandOutcome::Applied)
    }
    fn state_hash(&self) -> u64 {
        let mut h = Xxh3::new();
        h.update(&1u16.to_le_bytes());
        h.update(&(self.exhaustion.len() as u64).to_le_bytes());
        for (value, last) in self.exhaustion.iter().zip(&self.last_propaganda_day) {
            h.update(&value.raw().to_le_bytes());
            h.update(&last.to_le_bytes());
        }
        h.update(&self.monthly_decay.raw().to_le_bytes());
        h.update(&self.war_drift.raw().to_le_bytes());
        h.update(&self.battle_loss_gain.raw().to_le_bytes());
        h.update(&self.capture_gain.raw().to_le_bytes());
        h.update(&self.propaganda_cost.raw().to_le_bytes());
        h.update(&self.propaganda_relief.raw().to_le_bytes());
        h.update(&self.propaganda_cooldown_days.to_le_bytes());
        h.digest()
    }
    fn save_state(&self, out: &mut BinWriter) {
        out.write_u32(self.exhaustion.len() as u32);
        for (value, last) in self.exhaustion.iter().zip(&self.last_propaganda_day) {
            out.write_fixed(*value);
            out.write_u32(*last);
        }
        out.write_fixed(self.monthly_decay);
        out.write_fixed(self.war_drift);
        out.write_fixed(self.battle_loss_gain);
        out.write_fixed(self.capture_gain);
        out.write_fixed(self.propaganda_cost);
        out.write_fixed(self.propaganda_relief);
        out.write_u32(self.propaganda_cooldown_days);
    }
    fn load_state(
        &mut self,
        input: &mut BinReader<'_>,
        saved_ver: u16,
        _remap: &IdRemapView<'_>,
    ) -> Result<(), ModuleLoadError> {
        if saved_ver != 1 {
            return Err(ModuleLoadError::BadVersion);
        }
        let count = input.read_u32().ok_or(ModuleLoadError::Truncated)? as usize;
        self.exhaustion.clear();
        self.last_propaganda_day.clear();
        for _ in 0..count {
            self.exhaustion
                .push(input.read_fixed().ok_or(ModuleLoadError::Truncated)?);
            self.last_propaganda_day
                .push(input.read_u32().ok_or(ModuleLoadError::Truncated)?);
        }
        self.monthly_decay = input.read_fixed().ok_or(ModuleLoadError::Truncated)?;
        self.war_drift = input.read_fixed().ok_or(ModuleLoadError::Truncated)?;
        self.battle_loss_gain = input.read_fixed().ok_or(ModuleLoadError::Truncated)?;
        self.capture_gain = input.read_fixed().ok_or(ModuleLoadError::Truncated)?;
        self.propaganda_cost = input.read_fixed().ok_or(ModuleLoadError::Truncated)?;
        self.propaganda_relief = input.read_fixed().ok_or(ModuleLoadError::Truncated)?;
        self.propaganda_cooldown_days = input.read_u32().ok_or(ModuleLoadError::Truncated)?;
        Ok(())
    }
    fn export_panel(&self, viewer: crate::CountryId, read: &WorldRead<'_>) -> UiModulePanel {
        let index = viewer.0 as usize;
        let value = self.exhaustion.get(index).copied().unwrap_or(Fixed64::ZERO);
        let at_war = read
            .wars
            .war_pairs
            .iter()
            .any(|(a, b)| *a == viewer || *b == viewer);
        let status = if at_war { "Война" } else { "Мир" };
        let last = self.last_propaganda_day.get(index).copied().unwrap_or(0);
        let elapsed = (read.day as u32).saturating_sub(last);
        let cooldown_remaining = if last == 0 {
            0u32
        } else {
            self.propaganda_cooldown_days.saturating_sub(elapsed)
        };
        UiModulePanel {
            module_id: ModuleId(MANIFEST_ID),
            slug: SLUG,
            title_ru: "Военная усталость",
            subtitle_ru: format!("Держава {}: {}", viewer.0, status),
            items: vec![
                UiModuleItem::Stat {
                    label: "Усталость".to_owned(),
                    value: Self::format_fixed(value),
                    delta: status.to_owned(),
                    tone: if at_war {
                        UiTone::Warning
                    } else {
                        UiTone::Positive
                    },
                },
                UiModuleItem::Progress {
                    label: "Усталость".to_owned(),
                    value: value.raw(),
                    max: 1_000_000,
                    tone: if value.raw() > 500_000 {
                        UiTone::Danger
                    } else {
                        UiTone::Neutral
                    },
                },
                UiModuleItem::Button {
                    label: "Военная пропаганда".to_owned(),
                    cmd: crate::sdk::ModuleCmd {
                        module: ModuleId(MANIFEST_ID),
                        op: OpId(1),
                        schema_ver: 1,
                        actor: crate::CountryId(index as u16),
                        len: 0,
                        payload: [0; 64],
                    },
                    enabled: cooldown_remaining == 0,
                    cost_text: format!("Стоимость: {}", Self::format_fixed(self.propaganda_cost)),
                    tooltip_lines: vec![
                        format!(
                            "Снижает усталость на {}",
                            Self::format_fixed(self.propaganda_relief)
                        ),
                        format!(
                            "Кулдаун: {} дн., осталось: {}",
                            self.propaganda_cooldown_days, cooldown_remaining
                        ),
                    ],
                },
            ],
        }
    }
    fn validate(&self, read: &WorldRead<'_>) -> ModuleDiag {
        let mut messages = Vec::new();
        if !self.exhaustion.is_empty() && self.exhaustion.len() != read.countries.len() {
            messages.push("Размер усталости не совпадает с числом держав".to_owned());
        }
        for value in &self.exhaustion {
            if value.raw() < 0 || value.raw() > 1_000_000 {
                messages.push("Усталость вне диапазона 0..100".to_owned());
            }
        }
        ModuleDiag {
            ok: messages.is_empty(),
            messages,
        }
    }
}
