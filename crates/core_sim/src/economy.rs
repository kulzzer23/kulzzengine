use crate::{BuildingId, Fixed64};
use serde::{Deserialize, Serialize};

/// Причина простоя здания в последнем завершившемся месячном тике.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum BuildingStallReason {
    #[default]
    None,
    NoTreasuryUpkeep,
    MissingInput {
        good_id: u16,
    },
}

/// Размещённое здание в конкретной провинции.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct ProvinceBuilding {
    pub province_id: u32,
    pub building_id: BuildingId,
    pub level: u16,
    pub active_last_month: bool,
    pub stall_reason: BuildingStallReason,
}

/// Разреженное отсортированное хранилище зданий в провинциях (по `(province_id, building_id)`).
#[derive(Clone, Eq, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct BuildingStore {
    pub items: Vec<ProvinceBuilding>,
}

impl BuildingStore {
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Возвращает запись здания, если оно построено в провинции.
    #[inline]
    pub fn get(&self, province_id: u32, building_id: BuildingId) -> Option<&ProvinceBuilding> {
        let idx = self
            .items
            .binary_search_by_key(&(province_id, building_id), |b| {
                (b.province_id, b.building_id)
            })
            .ok()?;
        self.items.get(idx)
    }

    /// Возвращает текущий уровень здания в провинции (`0`, если не построено).
    #[inline]
    pub fn level_of(&self, province_id: u32, building_id: BuildingId) -> u16 {
        self.get(province_id, building_id)
            .map(|b| b.level)
            .unwrap_or(0)
    }

    /// Возвращает срез всех зданий, принадлежащих одной провинции.
    pub fn province_buildings(&self, province_id: u32) -> &[ProvinceBuilding] {
        let start = self
            .items
            .partition_point(|b| b.province_id < province_id);
        let end = self
            .items
            .partition_point(|b| b.province_id <= province_id);
        &self.items[start..end]
    }

    /// Устанавливает или добавляет здание с указанным уровнем (если `level == 0`, удаляет запись).
    pub fn set_level(&mut self, province_id: u32, building_id: BuildingId, level: u16) {
        match self
            .items
            .binary_search_by_key(&(province_id, building_id), |b| {
                (b.province_id, b.building_id)
            }) {
            Ok(idx) => {
                if level == 0 {
                    self.items.remove(idx);
                } else {
                    self.items[idx].level = level;
                }
            }
            Err(idx) => {
                if level > 0 {
                    self.items.insert(
                        idx,
                        ProvinceBuilding {
                            province_id,
                            building_id,
                            level,
                            active_last_month: false,
                            stall_reason: BuildingStallReason::None,
                        },
                    );
                }
            }
        }
    }

    /// Удаляет 1 уровень здания; возвращает `true`, если здание существовало и было уменьшено.
    pub fn remove_one(&mut self, province_id: u32, building_id: BuildingId) -> bool {
        let Ok(idx) = self
            .items
            .binary_search_by_key(&(province_id, building_id), |b| {
                (b.province_id, b.building_id)
            })
        else {
            return false;
        };
        if self.items[idx].level <= 1 {
            self.items.remove(idx);
        } else {
            self.items[idx].level -= 1;
        }
        true
    }

    /// Удаляет все здания в указанной провинции.
    pub fn clear_for_province(&mut self, province_id: u32) {
        self.items.retain(|b| b.province_id != province_id);
    }
}

/// Разбивка месячных потоков одного товара для одной державы.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct GoodFlowEntry {
    pub from_rgo: Fixed64,
    pub from_buildings: Fixed64,
    pub to_buildings: Fixed64,
    pub to_pops: Fixed64,
    pub net_delta: Fixed64,
}

impl GoodFlowEntry {
    #[inline]
    pub fn recompute_net(&mut self) {
        let inflow = (self.from_rgo.raw() as i128) + (self.from_buildings.raw() as i128);
        let outflow = (self.to_buildings.raw() as i128) + (self.to_pops.raw() as i128);
        self.net_delta =
            Fixed64::from_raw((inflow - outflow).clamp(i64::MIN as i128, i64::MAX as i128) as i64);
    }
}

/// Плоская таблица месячных потоков товаров `country_count * good_count` (row-major).
#[derive(Clone, Eq, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct GoodFlowTable {
    pub country_count: usize,
    pub good_count: usize,
    pub entries: Vec<GoodFlowEntry>,
}

impl GoodFlowTable {
    pub fn new(country_count: usize, good_count: usize) -> Self {
        let total = country_count.saturating_mul(good_count);
        Self {
            country_count,
            good_count,
            entries: vec![GoodFlowEntry::default(); total],
        }
    }

    /// Гарантирует нужные размеры и обнуляет все счётчики перед новым месяцем.
    pub fn reset_month(&mut self, country_count: usize, good_count: usize) {
        let total = country_count.saturating_mul(good_count);
        if self.country_count != country_count
            || self.good_count != good_count
            || self.entries.len() != total
        {
            self.country_count = country_count;
            self.good_count = good_count;
            self.entries.clear();
            self.entries.resize(total, GoodFlowEntry::default());
        } else {
            for e in &mut self.entries {
                *e = GoodFlowEntry::default();
            }
        }
    }

    #[inline]
    pub fn get(&self, country_id: usize, good_idx: usize) -> GoodFlowEntry {
        if country_id >= self.country_count || good_idx >= self.good_count {
            return GoodFlowEntry::default();
        }
        let idx = country_id
            .saturating_mul(self.good_count)
            .saturating_add(good_idx);
        self.entries.get(idx).copied().unwrap_or_default()
    }

    #[inline]
    pub fn entry_mut(&mut self, country_id: usize, good_idx: usize) -> Option<&mut GoodFlowEntry> {
        if country_id >= self.country_count || good_idx >= self.good_count {
            return None;
        }
        let idx = country_id
            .checked_mul(self.good_count)?
            .checked_add(good_idx)?;
        self.entries.get_mut(idx)
    }

    /// Пересчитывает `net_delta` для всех ячеек таблицы.
    pub fn recompute_all_nets(&mut self) {
        for e in &mut self.entries {
            e.recompute_net();
        }
    }
}
