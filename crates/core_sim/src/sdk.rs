use crate::mechanics::{ActiveMechanics, PendingEvent};
use crate::military::{Army, Fort, MilitaryState};
use crate::rules::SimRules;
use crate::world::WorldCore;
use crate::{ArmyId, CountryId, EconLedger, EventId, Fixed64, PopStore, ProvinceId};
use crate::{CommandError, CommandOutcome};
use std::collections::BTreeMap;
use xxhash_rust::xxh3::Xxh3;

#[repr(transparent)]
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    Eq,
    PartialEq,
    Ord,
    PartialOrd,
    Hash,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct ModuleId(pub u32);

#[repr(transparent)]
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    Eq,
    PartialEq,
    Ord,
    PartialOrd,
    Hash,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct OpId(pub u16);

pub const fn module_id_from_slug(slug: &str) -> u32 {
    let bytes = slug.as_bytes();
    let mut hash = 0x811c9dc5u32;
    let mut i = 0;
    while i < bytes.len() {
        hash ^= bytes[i] as u32;
        hash = hash.wrapping_mul(0x01000193);
        i += 1;
    }
    hash
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModuleCmd {
    pub module: ModuleId,
    pub op: OpId,
    pub schema_ver: u16,
    pub actor: CountryId,
    pub len: u8,
    pub payload: [u8; 64],
}

impl Default for ModuleCmd {
    fn default() -> Self {
        Self {
            module: ModuleId(0),
            op: OpId(0),
            schema_ver: 0,
            actor: CountryId(0),
            len: 0,
            payload: [0; 64],
        }
    }
}

impl serde::Serialize for ModuleCmd {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut s = serializer.serialize_struct("ModuleCmd", 6)?;
        s.serialize_field("module", &self.module)?;
        s.serialize_field("op", &self.op)?;
        s.serialize_field("schema_ver", &self.schema_ver)?;
        s.serialize_field("actor", &self.actor)?;
        s.serialize_field("len", &self.len)?;
        s.serialize_field("payload", &self.payload[..])?;
        s.end()
    }
}

impl<'de> serde::Deserialize<'de> for ModuleCmd {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de::{MapAccess, Visitor};
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = ModuleCmd;
            fn expecting(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.write_str("module command")
            }
            fn visit_map<A>(self, mut map: A) -> Result<ModuleCmd, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut result = ModuleCmd::default();
                let mut payload = None::<Vec<u8>>;
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "module" => result.module = map.next_value()?,
                        "op" => result.op = map.next_value()?,
                        "schema_ver" => result.schema_ver = map.next_value()?,
                        "actor" => result.actor = map.next_value()?,
                        "len" => result.len = map.next_value()?,
                        "payload" => payload = Some(map.next_value()?),
                        _ => {
                            let _: serde::de::IgnoredAny = map.next_value()?;
                        }
                    }
                }
                if let Some(bytes) = payload {
                    let copy_len = usize::from(result.len).min(bytes.len()).min(64);
                    result.len = copy_len as u8;
                    result.payload[..copy_len].copy_from_slice(&bytes[..copy_len]);
                }
                Ok(result)
            }
        }
        deserializer.deserialize_struct(
            "ModuleCmd",
            &["module", "op", "schema_ver", "actor", "len", "payload"],
            V,
        )
    }
}

pub struct BinWriter {
    bytes: Vec<u8>,
}

impl BinWriter {
    pub fn new() -> Self {
        Self { bytes: Vec::new() }
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
    pub fn write_u8(&mut self, v: u8) {
        self.bytes.push(v);
    }
    pub fn write_u16(&mut self, v: u16) {
        self.bytes.extend_from_slice(&v.to_le_bytes());
    }
    pub fn write_u32(&mut self, v: u32) {
        self.bytes.extend_from_slice(&v.to_le_bytes());
    }
    pub fn write_u64(&mut self, v: u64) {
        self.bytes.extend_from_slice(&v.to_le_bytes());
    }
    pub fn write_i64(&mut self, v: i64) {
        self.bytes.extend_from_slice(&v.to_le_bytes());
    }
    pub fn write_bool(&mut self, v: bool) {
        self.write_u8(u8::from(v));
    }
    pub fn write_fixed(&mut self, v: Fixed64) {
        self.write_i64(v.raw());
    }
    pub fn write_country(&mut self, v: CountryId) {
        self.write_u16(v.0);
    }
    pub fn write_province(&mut self, v: ProvinceId) {
        self.write_u32(v);
    }
    pub fn write_str(&mut self, v: &str) {
        let mut end = v.len().min(u16::MAX as usize);
        while end > 0 && !v.is_char_boundary(end) {
            end -= 1;
        }
        self.write_u16(end as u16);
        self.bytes.extend_from_slice(&v.as_bytes()[..end]);
    }
}

impl Default for BinWriter {
    fn default() -> Self {
        Self::new()
    }
}

pub struct BinReader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> BinReader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }
    pub fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.pos)
    }
    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(len)?;
        let bytes = self.bytes.get(self.pos..end)?;
        self.pos = end;
        Some(bytes)
    }
    pub fn read_u8(&mut self) -> Option<u8> {
        Some(*self.take(1)?.first()?)
    }
    pub fn read_u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    pub fn read_u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    pub fn read_u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    pub fn read_i64(&mut self) -> Option<i64> {
        Some(i64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    pub fn read_bool(&mut self) -> Option<bool> {
        match self.read_u8()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
    pub fn read_fixed(&mut self) -> Option<Fixed64> {
        self.read_i64().map(Fixed64::from_raw)
    }
    pub fn read_country(&mut self) -> Option<CountryId> {
        self.read_u16().map(CountryId)
    }
    pub fn read_province(&mut self) -> Option<ProvinceId> {
        self.read_u32()
    }
    pub fn read_str(&mut self) -> Option<&'a str> {
        let len = self.read_u16()? as usize;
        let bytes = self.take(len)?;
        core::str::from_utf8(bytes).ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpSpec {
    pub op: OpId,
    pub name: &'static str,
    pub label_ru: &'static str,
    pub params: &'static [ParamSpec],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParamSpec {
    pub name: &'static str,
    pub label_ru: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TickMask(u8);
impl TickMask {
    pub const DAY: Self = Self(1);
    pub const MONTH: Self = Self(2);
    pub const YEAR: Self = Self(4);
    pub const SIGNALS_ONLY: Self = Self(8);
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }
}

impl core::ops::BitOr for TickMask {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModuleManifest {
    pub id: ModuleId,
    pub slug: &'static str,
    pub version: u16,
    pub name_ru: &'static str,
    pub depends_on: &'static [&'static str],
    pub priority: i16,
    pub tick_mask: TickMask,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum GameSignal {
    DayTick {
        day: u64,
    },
    MonthTick {
        day: u64,
    },
    WarDeclared {
        a: CountryId,
        b: CountryId,
    },
    PeaceMade {
        a: CountryId,
        b: CountryId,
    },
    ProvinceCaptured {
        prov: ProvinceId,
        by: CountryId,
        from: CountryId,
    },
    BattleFinished {
        prov: ProvinceId,
        winner: CountryId,
        loser: CountryId,
    },
    ArmyDisbanded {
        army_id: ArmyId,
        owner: CountryId,
        home_prov: ProvinceId,
    },
    EventResolved {
        country: CountryId,
        event_id: u16,
        option_idx: u16,
    },
    Custom {
        source: ModuleId,
        tag: u16,
        country: CountryId,
        province: ProvinceId,
        value: Fixed64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ModifierSlot {
    TaxEfficiency,
    StabilityDrift,
    PopGrowth,
    LevyRatio,
    ArmyMorale,
    SupplyLimit,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModifierSink {
    pub country: Option<CountryId>,
    pub entries: BTreeMap<(ModuleId, ModifierSlot), Fixed64>,
}

impl ModifierSink {
    pub fn add(&mut self, module: ModuleId, slot: ModifierSlot, value: Fixed64) {
        let key = (module, slot);
        let next = self
            .entries
            .get(&key)
            .copied()
            .unwrap_or(Fixed64::ZERO)
            .raw() as i128
            + value.raw() as i128;
        self.entries.insert(
            key,
            Fixed64::from_raw(next.clamp(i64::MIN as i128, i64::MAX as i128) as i64),
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Bool {
        default: bool,
    },
    Int {
        min: i64,
        max: i64,
        default: i64,
    },
    Fixed {
        min: Fixed64,
        max: Fixed64,
        default: Fixed64,
    },
    Text {
        default: &'static str,
    },
    Enum {
        variants: &'static [&'static str],
        default: &'static str,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldSpec {
    pub name: &'static str,
    pub label_ru: &'static str,
    pub kind: FieldKind,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ConfigValue {
    Bool(bool),
    Int(i64),
    Fixed(Fixed64),
    Text(String),
    Enum(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiTone {
    Positive,
    Neutral,
    Warning,
    Danger,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiModuleItem {
    Text {
        text: String,
    },
    Stat {
        label: String,
        value: String,
        delta: String,
        tone: UiTone,
    },
    Progress {
        label: String,
        value: i64,
        max: i64,
        tone: UiTone,
    },
    Button {
        label: String,
        cmd: ModuleCmd,
        enabled: bool,
        cost_text: String,
        tooltip_lines: Vec<String>,
    },
    Divider,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiModulePanel {
    pub module_id: ModuleId,
    pub slug: &'static str,
    pub title_ru: &'static str,
    pub subtitle_ru: String,
    pub items: Vec<UiModuleItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleMapObject {
    Province { prov: ProvinceId, tag: u16 },
    Relation { a: CountryId, b: CountryId, t: u16 },
}

#[derive(Clone, Copy, Debug, Default)]
pub struct IdentityRemap;
pub struct IdRemapView<'a> {
    pub identity: &'a IdentityRemap,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleDiag {
    pub ok: bool,
    pub messages: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleLoadError {
    Truncated,
    BadMagic,
    BadVersion,
    UnknownEncoding,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleInitError {
    DuplicateSlug,
    DuplicateModuleId,
    UnknownDependency,
    DependencyCycle,
}

impl core::fmt::Display for ModuleLoadError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for ModuleLoadError {}

impl core::fmt::Display for ModuleInitError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for ModuleInitError {}

pub struct WorldRead<'a> {
    pub day: u64,
    pub countries: &'a [Fixed64],
    pub provinces: &'a [u16],
    pub pops: &'a PopStore,
    pub wars: &'a MilitaryState,
    pub forts: &'a BTreeMap<ProvinceId, Fort>,
    pub armies: &'a BTreeMap<ArmyId, Army>,
    pub dynamic_vars: &'a ActiveMechanics,
    pub rules: &'a SimRules,
}

impl<'a> WorldRead<'a> {
    pub fn from_core(core: &'a WorldCore) -> Self {
        Self {
            day: core.day,
            countries: &core.country_treasuries,
            provinces: &core.owners,
            pops: &core.pops,
            wars: &core.military,
            forts: &core.military.forts,
            armies: &core.military.armies,
            dynamic_vars: &core.mechanics,
            rules: &core.rules,
        }
    }
    pub fn war_flags(&self, country: CountryId) -> impl Iterator<Item = CountryId> + '_ {
        self.wars.war_pairs.iter().filter_map(move |&(a, b)| {
            if a == country {
                Some(b)
            } else if b == country {
                Some(a)
            } else {
                None
            }
        })
    }
    pub fn read_var(&self, country: CountryId, var_id: crate::VarKeyId) -> Fixed64 {
        self.dynamic_vars
            .country_vars
            .iter()
            .find(|v| v.country_id == country.0 && v.var_id == var_id)
            .map(|v| v.value)
            .unwrap_or(Fixed64::ZERO)
    }
}

pub struct WorldCtx<'a> {
    pub core: &'a mut WorldCore,
}

impl<'a> WorldCtx<'a> {
    pub fn from_core(core: &'a mut WorldCore) -> Self {
        Self { core }
    }
    pub fn treasury(&self, country: CountryId) -> Fixed64 {
        self.core
            .country_treasuries
            .get(country.0 as usize)
            .copied()
            .unwrap_or(Fixed64::ZERO)
    }
    pub fn credit_treasury(
        &mut self,
        country: CountryId,
        amount: Fixed64,
    ) -> Result<(), crate::EconError> {
        if amount.raw() < 0 {
            return Err(crate::EconError::NegativeAmount);
        }
        let idx = country.0 as usize;
        self.core.ledger.apply_source(
            &mut self.core.country_treasuries,
            idx,
            amount,
            crate::ReasonCode::ModuleEffect,
        )
    }
    pub fn debit_treasury(
        &mut self,
        country: CountryId,
        amount: Fixed64,
    ) -> Result<(), crate::EconError> {
        if amount.raw() < 0 {
            return Err(crate::EconError::NegativeAmount);
        }
        let idx = country.0 as usize;
        let Some(balance) = self.core.country_treasuries.get(idx).copied() else {
            return Err(crate::EconError::InvalidAccount);
        };
        let Some(_next) = balance.raw().checked_sub(amount.raw()) else {
            return Err(crate::EconError::Overflow);
        };
        if balance.raw() < amount.raw() {
            return Err(crate::EconError::InsufficientFunds);
        }
        self.core.ledger.apply_sink(
            &mut self.core.country_treasuries,
            idx,
            amount,
            crate::ReasonCode::ModuleEffect,
        )
    }
    pub fn ledger(&mut self) -> &mut EconLedger {
        &mut self.core.ledger
    }
    pub fn add_var(&mut self, country: CountryId, var_id: crate::VarKeyId, delta: Fixed64) {
        self.core
            .mechanics
            .add_country_var(country.0, var_id, delta);
    }
    pub fn set_var(&mut self, country: CountryId, var_id: crate::VarKeyId, value: Fixed64) {
        self.core
            .mechanics
            .set_country_var(country.0, var_id, value);
    }
    pub fn pending_events(&mut self) -> &mut Vec<PendingEvent> {
        &mut self.core.mechanics.pending_events
    }
    pub fn enqueue_event(&mut self, country: CountryId, event_id: EventId) -> bool {
        self.core
            .mechanics
            .enqueue_event(country.0, event_id, self.core.day)
    }
    pub fn emit_signal(&mut self, signal: GameSignal) {
        self.core.signal_queue.push(signal);
    }
}

pub trait SimModule: Send + Sync {
    fn manifest(&self) -> ModuleManifest;
    fn ops(&self) -> &'static [OpSpec];
    fn config_schema(&self) -> &'static [FieldSpec];
    fn apply_config(&mut self, _values: &[ConfigValue]) -> bool {
        true
    }
    fn contribute_modifiers(
        &self,
        _country: CountryId,
        _read: &WorldRead<'_>,
        _sink: &mut ModifierSink,
    ) {
    }
    fn on_signal(&mut self, _signal: &GameSignal, _ctx: &mut WorldCtx<'_>) {}
    fn handle_cmd(
        &mut self,
        _cmd: &ModuleCmd,
        _ctx: &mut WorldCtx<'_>,
    ) -> Result<CommandOutcome, CommandError> {
        Err(CommandError::InvalidMechanic)
    }
    fn state_hash(&self) -> u64;
    fn save_state(&self, out: &mut BinWriter);
    fn load_state(
        &mut self,
        input: &mut BinReader<'_>,
        saved_ver: u16,
        _remap: &IdRemapView<'_>,
    ) -> Result<(), ModuleLoadError>;
    fn export_panel(&self, viewer: CountryId, read: &WorldRead<'_>) -> UiModulePanel;
    fn map_objects(&self, _read: &WorldRead<'_>) -> Vec<ModuleMapObject> {
        Vec::new()
    }
    fn validate(&self, read: &WorldRead<'_>) -> ModuleDiag;
}

#[derive(Default)]
pub struct ModuleHost {
    modules: Vec<Box<dyn SimModule>>,
    slugs: BTreeMap<String, usize>,
    pub opaque_chunks: BTreeMap<String, (u32, u16, Vec<u8>)>,
}

impl Clone for ModuleHost {
    fn clone(&self) -> Self {
        let bytes = self.save_all_bytes();
        let mut out = Self::default();
        let _ = crate::modules::register_all_modules(&mut out);
        let identity = IdentityRemap;
        let remap = IdRemapView {
            identity: &identity,
        };
        let _ = out.load_all_bytes(&bytes, &remap);
        out
    }
}

impl core::fmt::Debug for ModuleHost {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ModuleHost")
            .field("module_count", &self.modules.len())
            .finish()
    }
}

impl PartialEq for ModuleHost {
    fn eq(&self, other: &Self) -> bool {
        self.combined_hash() == other.combined_hash() && self.opaque_chunks == other.opaque_chunks
    }
}
impl Eq for ModuleHost {}

impl serde::Serialize for ModuleHost {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serde::Serialize::serialize(&self.save_all_bytes(), serializer)
    }
}

impl<'de> serde::Deserialize<'de> for ModuleHost {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let bytes = <Vec<u8>>::deserialize(deserializer)?;
        let mut host = Self::default();
        crate::modules::register_all_modules(&mut host).map_err(serde::de::Error::custom)?;
        let identity = IdentityRemap;
        let remap = IdRemapView {
            identity: &identity,
        };
        host.load_all_bytes(&bytes, &remap)
            .map_err(serde::de::Error::custom)?;
        Ok(host)
    }
}

impl ModuleHost {
    pub fn manifests(&self) -> impl Iterator<Item = ModuleManifest> + '_ {
        self.modules.iter().map(|module| module.manifest())
    }
    pub fn config_schema_by_slug(&self, slug: &str) -> Option<&'static [FieldSpec]> {
        let &index = self.slugs.get(slug)?;
        Some(self.modules[index].config_schema())
    }
    pub fn ops_by_slug(&self, slug: &str) -> Option<&'static [OpSpec]> {
        let &index = self.slugs.get(slug)?;
        Some(self.modules[index].ops())
    }
    pub fn map_objects_all(&self, read: &WorldRead<'_>) -> Vec<(ModuleId, ModuleMapObject)> {
        let mut out = Vec::new();
        for module in &self.modules {
            let id = module.manifest().id;
            for object in module.map_objects(read) {
                out.push((id, object));
            }
        }
        out
    }

    pub fn add_module(&mut self, module: Box<dyn SimModule>) -> Result<(), ModuleInitError> {
        let manifest = module.manifest();
        let slug = manifest.slug.to_owned();
        if self.slugs.contains_key(&slug) {
            return Err(ModuleInitError::DuplicateSlug);
        }
        if self.modules.iter().any(|m| m.manifest().id == manifest.id) {
            return Err(ModuleInitError::DuplicateModuleId);
        }
        let index = self.modules.len();
        self.modules.push(module);
        self.slugs.insert(slug, index);
        self.sort_modules()
    }

    fn sort_modules(&mut self) -> Result<(), ModuleInitError> {
        let count = self.modules.len();
        let mut indegree = vec![0usize; count];
        let mut edges = vec![Vec::<usize>::new(); count];
        for i in 0..count {
            let manifest = self.modules[i].manifest();
            for dep in manifest.depends_on {
                let Some(&j) = self.slugs.get(*dep) else {
                    return Err(ModuleInitError::UnknownDependency);
                };
                indegree[i] = indegree[i].saturating_add(1);
                edges[j].push(i);
            }
        }
        let mut ready: Vec<usize> = (0..count).filter(|&i| indegree[i] == 0).collect();
        ready.sort_by_key(|&i| {
            (
                self.modules[i].manifest().priority,
                self.modules[i].manifest().slug,
            )
        });
        let mut order = Vec::with_capacity(count);
        while let Some(i) = ready.first().copied() {
            ready.remove(0);
            order.push(i);
            for &j in &edges[i] {
                indegree[j] -= 1;
                if indegree[j] == 0 {
                    ready.push(j);
                    ready.sort_by_key(|&k| {
                        (
                            self.modules[k].manifest().priority,
                            self.modules[k].manifest().slug,
                        )
                    });
                }
            }
        }
        if order.len() != count {
            return Err(ModuleInitError::DependencyCycle);
        }
        let mut old = Vec::new();
        core::mem::swap(&mut self.modules, &mut old);
        let mut slots: Vec<Option<Box<dyn SimModule>>> = old.into_iter().map(Some).collect();
        let mut out = Vec::with_capacity(count);
        for i in order {
            if let Some(module) = slots.get_mut(i).and_then(Option::take) {
                out.push(module);
            }
        }
        self.modules = out;
        self.slugs.clear();
        for (i, module) in self.modules.iter().enumerate() {
            self.slugs.insert(module.manifest().slug.to_owned(), i);
        }
        Ok(())
    }

    pub fn module_count(&self) -> usize {
        self.modules.len()
    }
    pub fn manifest_by_slug(&self, slug: &str) -> Option<ModuleManifest> {
        self.slugs.get(slug).map(|&i| self.modules[i].manifest())
    }
    pub fn module_hashes(&self) -> Vec<(ModuleId, u64)> {
        self.modules
            .iter()
            .map(|m| (m.manifest().id, m.state_hash()))
            .collect()
    }
    pub fn combined_hash(&self) -> u64 {
        let mut h = Xxh3::new();
        h.update(&((self.modules.len()) as u64).to_le_bytes());
        for (id, hash) in self.module_hashes() {
            h.update(&id.0.to_le_bytes());
            h.update(&hash.to_le_bytes());
        }
        h.digest()
    }

    pub fn tick(&mut self, core: &mut WorldCore, signal: &GameSignal) {
        for i in 0..self.modules.len() {
            let run = match signal {
                GameSignal::DayTick { .. } => {
                    self.modules[i].manifest().tick_mask.contains(TickMask::DAY)
                }
                GameSignal::MonthTick { .. } => self.modules[i]
                    .manifest()
                    .tick_mask
                    .contains(TickMask::MONTH),
                _ => self.modules[i]
                    .manifest()
                    .tick_mask
                    .contains(TickMask::SIGNALS_ONLY),
            };
            if run {
                let mut ctx = WorldCtx::from_core(core);
                self.modules[i].on_signal(signal, &mut ctx);
            }
        }
    }

    pub fn handle_cmd(
        &mut self,
        cmd: &ModuleCmd,
        ctx: &mut WorldCtx<'_>,
    ) -> Result<CommandOutcome, CommandError> {
        let Some(&index) = self
            .slugs
            .values()
            .find(|&&i| self.modules[i].manifest().id == cmd.module)
        else {
            return Err(CommandError::InvalidMechanic);
        };
        if cmd.len as usize > 64 {
            return Err(CommandError::InvalidMechanic);
        }
        self.modules[index].handle_cmd(cmd, ctx)
    }

    pub fn validate_all(&self, read: &WorldRead<'_>) -> Vec<(ModuleId, ModuleDiag)> {
        self.modules
            .iter()
            .map(|m| (m.manifest().id, m.validate(read)))
            .collect()
    }
    pub fn export_all_panels(&self, viewer: CountryId, read: &WorldRead<'_>) -> Vec<UiModulePanel> {
        self.modules
            .iter()
            .map(|m| m.export_panel(viewer, read))
            .collect()
    }
    pub fn apply_module_config(&mut self, slug: &str, values: &[ConfigValue]) -> bool {
        let Some(&i) = self.slugs.get(slug) else {
            return false;
        };
        self.modules[i].apply_config(values)
    }

    pub fn contribute_modifiers(&self, country: CountryId, read: &WorldRead<'_>) -> ModifierSink {
        let mut sink = ModifierSink {
            country: Some(country),
            entries: BTreeMap::new(),
        };
        for module in &self.modules {
            module.contribute_modifiers(country, read, &mut sink);
        }
        sink
    }

    pub fn save_all_bytes(&self) -> Vec<u8> {
        let mut out = BinWriter::new();
        out.write_u32(0x4d4f_4453);
        out.write_u16(1);
        let total = self.modules.len().saturating_add(self.opaque_chunks.len());
        let count = u16::try_from(total).unwrap_or(u16::MAX);
        out.write_u16(count);
        for module in &self.modules {
            let manifest = module.manifest();
            let slug = manifest.slug.as_bytes();
            out.write_u16(slug.len().min(u16::MAX as usize) as u16);
            out.bytes.extend_from_slice(slug);
            out.write_u32(manifest.id.0);
            out.write_u16(manifest.version);
            let mut payload = BinWriter::new();
            module.save_state(&mut payload);
            let bytes = payload.into_bytes();
            out.write_u32(bytes.len() as u32);
            out.bytes.extend_from_slice(&bytes);
        }
        for (slug, (saved_id, ver, bytes)) in &self.opaque_chunks {
            out.write_u16(slug.len().min(u16::MAX as usize) as u16);
            out.bytes.extend_from_slice(slug.as_bytes());
            out.write_u32(*saved_id);
            out.write_u16(*ver);
            out.write_u32(bytes.len() as u32);
            out.bytes.extend_from_slice(bytes);
        }
        out.into_bytes()
    }

    pub fn load_all_bytes(
        &mut self,
        bytes: &[u8],
        remap: &IdRemapView<'_>,
    ) -> Result<(), ModuleLoadError> {
        let mut r = BinReader::new(bytes);
        if r.read_u32() != Some(0x4d4f_4453) {
            return Err(ModuleLoadError::BadMagic);
        }
        if r.read_u16() != Some(1) {
            return Err(ModuleLoadError::BadVersion);
        }
        let count = r.read_u16().ok_or(ModuleLoadError::Truncated)? as usize;
        let mut next_opaque = self.opaque_chunks.clone();
        for _ in 0..count {
            let len = r.read_u16().ok_or(ModuleLoadError::Truncated)? as usize;
            let slug_bytes = r.take(len).ok_or(ModuleLoadError::Truncated)?;
            let slug = core::str::from_utf8(slug_bytes)
                .map_err(|_| ModuleLoadError::UnknownEncoding)?
                .to_owned();
            let saved_id = r.read_u32().ok_or(ModuleLoadError::Truncated)?;
            let saved_ver = r.read_u16().ok_or(ModuleLoadError::Truncated)?;
            let payload_len = r.read_u32().ok_or(ModuleLoadError::Truncated)? as usize;
            let payload = r
                .take(payload_len)
                .ok_or(ModuleLoadError::Truncated)?
                .to_vec();
            if let Some(&index) = self.slugs.get(&slug) {
                if self.modules[index].manifest().id.0 == saved_id {
                    let mut reader = BinReader::new(&payload);
                    self.modules[index].load_state(&mut reader, saved_ver, remap)?;
                } else {
                    next_opaque.insert(slug, (saved_id, saved_ver, payload));
                }
            } else {
                next_opaque.insert(slug, (saved_id, saved_ver, payload));
            }
        }
        self.opaque_chunks = next_opaque;
        Ok(())
    }
}
