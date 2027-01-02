impl super::EngineSession {
    pub(super) fn snapshot_military(
        &self,
        cid_u16: u16,
    ) -> (Vec<u16>, Vec<game_ui::UiArmy>, Vec<game_ui::UiCombat>) {
        let active_wars = self
            .world
            .military
            .war_pairs
            .iter()
            .filter_map(|&(a, b)| {
                if a.0 == cid_u16 {
                    Some(b.0)
                } else if b.0 == cid_u16 {
                    Some(a.0)
                } else {
                    None
                }
            })
            .collect();

        let armies = self
            .world
            .military
            .armies
            .iter()
            .filter_map(|(aid, army)| {
                let def = self.map.definitions.get(army.location as usize)?;
                let (o_name, o_col) = self
                    .catalog
                    .country_by_owner_id(army.owner.0)
                    .map(|c| (c.name_ru.clone(), c.color))
                    .unwrap_or_else(|| (format!("Держава #{}", army.owner.0), [140, 140, 140]));
                let mut total_men_fixed: i128 = 0;
                let mut morale_pct_sum: i128 = 0;
                let mut reg_cnt: i128 = 0;
                let mut monthly_upkeep_raw: i128 = 0;
                for r in &army.regiments {
                    total_men_fixed += i128::from(r.manpower.raw().max(0));
                    if let Some(rule) = self.world.rules.unit_type_rule(r.unit_type) {
                        monthly_upkeep_raw += i128::from(rule.monthly_upkeep.raw().max(0));
                        if rule.max_morale.raw() > 0 {
                            morale_pct_sum += i128::from(r.morale.raw().max(0)) * 100
                                / i128::from(rule.max_morale.raw());
                            reg_cnt += 1;
                        }
                    }
                }
                let avg_morale_pct = if reg_cnt > 0 {
                    (morale_pct_sum / reg_cnt).clamp(0, 100) as u8
                } else {
                    0
                };
                let path_provinces = army
                    .path
                    .iter()
                    .filter_map(|&p| {
                        self.map
                            .definitions
                            .get(p as usize)
                            .map(|d| u32::from(d.id))
                    })
                    .collect();
                let total_men = (total_men_fixed / i128::from(core_sim::Fixed64::SCALE))
                    .clamp(0, i64::MAX as i128) as i64;
                let province_owner = self
                    .world
                    .owners
                    .get(army.location as usize)
                    .copied()
                    .map(core_sim::CountryId);
                let controller = self
                    .world
                    .military
                    .forts
                    .get(&army.location)
                    .and_then(|fort| fort.occupier)
                    .or(province_owner);
                let is_sieging = army.in_combat.is_none()
                    && army.retreating_to.is_none()
                    && controller
                        .is_some_and(|target| self.world.military.at_war(army.owner, target));
                let (world_x, world_z) = self
                    .province_centers
                    .get(army.location as usize)
                    .copied()
                    .unwrap_or((0.0, 0.0));
                Some(game_ui::UiArmy {
                    id: aid.0,
                    owner: army.owner.0,
                    owner_name: o_name,
                    owner_color: o_col,
                    province_id: u32::from(def.id),
                    province_name: def.name.clone(),
                    total_manpower_raw: total_men,
                    avg_morale_pct,
                    supply_days_raw: army.supply_days.raw(),
                    monthly_upkeep_raw: monthly_upkeep_raw.clamp(0, i64::MAX as i128) as i64,
                    regiment_count: army.regiments.len(),
                    is_moving: !army.path.is_empty(),
                    in_combat: army.in_combat.is_some(),
                    retreating: army.retreating_to.is_some(),
                    is_sieging,
                    move_progress_raw: army.move_progress.raw().clamp(0, core_sim::Fixed64::SCALE),
                    path_provinces,
                    screen_pos: None,
                    world_pos: [world_x, world_z],
                    member_ids: vec![aid.0],
                    stack_count: 1,
                })
            })
            .collect();

        let combats = self
            .world
            .military
            .combats
            .iter()
            .filter_map(|(cid_combat, c)| {
                let def = self.map.definitions.get(c.province_id as usize)?;
                let a = self.world.military.armies.get(&c.attacker)?;
                let d = self.world.military.armies.get(&c.defender)?;
                let (a_name, a_col) = self
                    .catalog
                    .country_by_owner_id(a.owner.0)
                    .map(|ct| (ct.name_ru.clone(), ct.color))
                    .unwrap_or_else(|| (format!("Держава #{}", a.owner.0), [180, 120, 120]));
                let (d_name, d_col) = self
                    .catalog
                    .country_by_owner_id(d.owner.0)
                    .map(|ct| (ct.name_ru.clone(), ct.color))
                    .unwrap_or_else(|| (format!("Держава #{}", d.owner.0), [120, 120, 180]));
                let a_men: i128 = a
                    .regiments
                    .iter()
                    .map(|r| i128::from(r.manpower.raw().max(0)))
                    .sum();
                let d_men: i128 = d
                    .regiments
                    .iter()
                    .map(|r| i128::from(r.manpower.raw().max(0)))
                    .sum();
                let phase_ru = match c.phase {
                    core_sim::CombatPhase::Skirmish => "Перестрелка",
                    core_sim::CombatPhase::Shock => "Шок",
                    core_sim::CombatPhase::Pursuit => "Преследование",
                }
                .to_string();
                let a_tac = c
                    .attacker_tactic
                    .and_then(|t| self.catalog.tactics.get(t.0 as usize))
                    .map(|t| t.name_ru.clone());
                let d_tac = c
                    .defender_tactic
                    .and_then(|t| self.catalog.tactics.get(t.0 as usize))
                    .map(|t| t.name_ru.clone());
                Some(game_ui::UiCombat {
                    id: cid_combat.0,
                    province_id: u32::from(def.id),
                    province_name: def.name.clone(),
                    phase_ru,
                    attacker_name: a_name,
                    attacker_color: a_col,
                    attacker_men_raw: a_men.clamp(0, i64::MAX as i128) as i64,
                    attacker_tactic: a_tac,
                    defender_name: d_name,
                    defender_color: d_col,
                    defender_men_raw: d_men.clamp(0, i64::MAX as i128) as i64,
                    defender_tactic: d_tac,
                    screen_pos: None,
                })
            })
            .collect();
        (active_wars, armies, combats)
    }
}
