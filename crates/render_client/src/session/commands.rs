use core_sim::{Command, CommandOutcome, Fixed64};

impl super::EngineSession {
    /// Отправляет выбранную армию на указанный растровый ID провинции (ПКМ по карте).
    pub fn move_selected_army_to(&mut self, raster_province_id: u16) {
        let Some(aid) = self.selected_army else {
            return;
        };
        let Some(dense) = self.map.index_of_id(raster_province_id) else {
            return;
        };
        let cmd = Command::MoveArmy {
            army_id: core_sim::ArmyId(aid),
            target: dense as u32,
        };
        match self.world.apply_command(&cmd) {
            Ok(CommandOutcome::Applied) => {
                self.province_dirty = true;
                self.push_game_ui_journal(format!(
                    "Марш армии #{aid} к провинции #{raster_province_id}"
                ));
            }
            Ok(CommandOutcome::NoOp) => {}
            Err(err) => {
                self.push_game_ui_journal(format!("Марш невозможен: {err}"));
            }
        }
    }

    /// Применяет действия из `game_ui`. Возвращает `(Option<фокус_камеры>, switch_to_editor)`.
    pub fn apply_game_ui_actions(
        &mut self,
        actions: Vec<game_ui::UiAction>,
    ) -> (Option<(f32, f32)>, bool) {
        let mut focus = None;
        let mut switch_to_editor = false;
        for act in actions {
            match act {
                game_ui::UiAction::ModuleCmd(cmd) => match self
                    .world
                    .apply_command(&Command::Module(cmd))
                {
                    Ok(CommandOutcome::Applied) => {
                        self.province_dirty = true;
                        self.push_game_ui_journal("Модульная команда применена".to_string());
                    }
                    Ok(CommandOutcome::NoOp) => {
                        self.push_game_ui_journal(
                            "Модульная команда не изменяет состояние".to_string(),
                        );
                    }
                    Err(err) => {
                        self.push_game_ui_journal(format!("Модульная команда отклонена: {err}"));
                    }
                },
                game_ui::UiAction::TogglePause => self.toggle_pause(),
                game_ui::UiAction::SetPaused(p) => {
                    if self.paused != p {
                        self.toggle_pause();
                    }
                }
                game_ui::UiAction::SetSpeed(s) => self.set_speed(s),
                game_ui::UiAction::SwitchToEditor => switch_to_editor = true,
                game_ui::UiAction::SelectPlayerCountry(cid) => {
                    self.player_country_id = cid;
                }
                game_ui::UiAction::SetCountryTaxRate {
                    country_id,
                    rate_raw,
                } => {
                    let cmd = Command::SetCountryTaxRate {
                        country_id,
                        rate: Fixed64::from_raw(rate_raw),
                    };
                    if let Ok(CommandOutcome::Applied) = self.world.apply_command(&cmd) {
                        self.province_dirty = true;
                    }
                }
                game_ui::UiAction::TriggerDecree {
                    country_id,
                    mechanic_id,
                    action_idx,
                } => {
                    let cmd = Command::TriggerMechanicAction {
                        country_id,
                        mechanic_id,
                        action_idx,
                    };
                    if let Ok(CommandOutcome::Applied) = self.world.apply_command(&cmd) {
                        self.province_dirty = true;
                        let label = self
                            .catalog
                            .mechanics
                            .get(mechanic_id as usize)
                            .and_then(|m| m.archetype.actions().get(action_idx as usize))
                            .map(|a| a.name_ru.as_str())
                            .unwrap_or("указ");
                        self.push_game_ui_journal(format!("Применено: {label}"));
                    }
                }
                game_ui::UiAction::ResolveEvent {
                    country_id,
                    event_id,
                    option_idx,
                } => {
                    let cmd = Command::ResolveEvent {
                        country_id,
                        event_id,
                        option_idx,
                    };
                    if let Ok(CommandOutcome::Applied) = self.world.apply_command(&cmd) {
                        self.province_dirty = true;
                        let title = self
                            .world
                            .rules
                            .event_rule(core_sim::EventId(event_id))
                            .map(|e| e.title.clone())
                            .unwrap_or_else(|| format!("событие #{event_id}"));
                        let option = self
                            .world
                            .rules
                            .event_rule(core_sim::EventId(event_id))
                            .and_then(|e| e.options.get(option_idx as usize))
                            .map(|o| o.label.clone())
                            .unwrap_or_default();
                        self.push_game_ui_journal(format!("Решение «{title}»: {option}"));
                    }
                }
                game_ui::UiAction::BuildBuilding {
                    country_id,
                    province_id,
                    building_id,
                } => {
                    if let Some(dense) = self.map.index_of_id(province_id as u16) {
                        let cmd = Command::BuildOrUpgradeBuilding {
                            country_id,
                            province_id: dense as u32,
                            building_id,
                        };
                        if let Ok(CommandOutcome::Applied) = self.world.apply_command(&cmd) {
                            self.province_dirty = true;
                            let name = self
                                .catalog
                                .buildings
                                .get(building_id as usize)
                                .map(|b| b.name_ru.as_str())
                                .unwrap_or("здание");
                            self.push_game_ui_journal(format!("Построено: {name}"));
                        }
                    }
                }
                game_ui::UiAction::DemolishBuilding {
                    country_id,
                    province_id,
                    building_id,
                } => {
                    if let Some(dense) = self.map.index_of_id(province_id as u16) {
                        let cmd = Command::DemolishBuilding {
                            country_id,
                            province_id: dense as u32,
                            building_id,
                        };
                        if let Ok(CommandOutcome::Applied) = self.world.apply_command(&cmd) {
                            self.province_dirty = true;
                            let name = self
                                .catalog
                                .buildings
                                .get(building_id as usize)
                                .map(|b| b.name_ru.as_str())
                                .unwrap_or("здание");
                            self.push_game_ui_journal(format!("Снесён 1 ур.: {name}"));
                        }
                    }
                }
                game_ui::UiAction::FocusProvince { id, x, z } => {
                    self.selected_province = Some(id);
                    focus = Some((x, z));
                }
                game_ui::UiAction::FocusArmy { army_id, x, z } => {
                    self.selected_army = Some(army_id);
                    focus = Some((x, z));
                }
                game_ui::UiAction::ClearSelectedProvince => {
                    self.selected_province = None;
                }
                game_ui::UiAction::SetMapMode(m) => {
                    self.style.map_mode = m as f32;
                    self.style_dirty = true;
                }
                game_ui::UiAction::TogglePaperMode => {
                    self.style.paper_map_blend_override =
                        if self.style.paper_map_blend_override > 0.5 {
                            -1.0
                        } else {
                            1.0
                        };
                    self.style_dirty = true;
                }
                game_ui::UiAction::SetTimePreset(p) => {
                    // Ручной пресет света = режим `Fixed`, чтобы не было двух
                    // конфликтующих источников времени суток.
                    self.set_fixed_time_of_day(match p {
                        0 => 7.0,
                        1 => 11.5,
                        2 => 19.0,
                        _ => 23.0,
                    });
                    self.style.apply_time_of_day(self.time_of_day_hours);
                    self.style_dirty = true;
                }
                game_ui::UiAction::DeclareWar(target) => {
                    let cmd = Command::DeclareWar {
                        attacker: core_sim::CountryId(self.player_country_id),
                        defender: core_sim::CountryId(target),
                    };
                    if let Ok(CommandOutcome::Applied) = self.world.apply_command(&cmd) {
                        self.province_dirty = true;
                        let name = self
                            .catalog
                            .country_by_owner_id(target)
                            .map(|c| c.name_ru.as_str())
                            .unwrap_or("державе");
                        self.push_game_ui_journal(format!("Объявлена война: {name}"));
                    }
                }
                game_ui::UiAction::MakePeace(target) => {
                    let cmd = Command::MakePeace {
                        a: core_sim::CountryId(self.player_country_id),
                        b: core_sim::CountryId(target),
                    };
                    if let Ok(CommandOutcome::Applied) = self.world.apply_command(&cmd) {
                        self.province_dirty = true;
                        let name = self
                            .catalog
                            .country_by_owner_id(target)
                            .map(|c| c.name_ru.as_str())
                            .unwrap_or("державой");
                        self.push_game_ui_journal(format!("Заключён мир с: {name}"));
                    }
                }
                game_ui::UiAction::RecruitArmy {
                    province_id,
                    unit_type_id,
                    count,
                } => {
                    if let Some(dense) = self.map.index_of_id(province_id as u16) {
                        let cmd = Command::RecruitArmy {
                            country_id: core_sim::CountryId(self.player_country_id),
                            province_id: dense as u32,
                            composition: vec![(core_sim::UnitTypeId(unit_type_id), count)],
                        };
                        match self.world.apply_command(&cmd) {
                            Ok(CommandOutcome::Applied) => {
                                self.province_dirty = true;
                                if let Some((&last_id, _)) =
                                    self.world.military.armies.iter().next_back()
                                {
                                    self.selected_army = Some(last_id.0);
                                }
                                let u_name = self
                                    .catalog
                                    .units
                                    .get(unit_type_id as usize)
                                    .map(|u| u.name_ru.as_str())
                                    .unwrap_or("полк");
                                self.push_game_ui_journal(format!("Нанята армия: {u_name}"));
                            }
                            Ok(CommandOutcome::NoOp) => {}
                            Err(err) => {
                                self.push_game_ui_journal(format!("Найм отклонён: {err}"));
                            }
                        }
                    }
                }
                game_ui::UiAction::SelectArmy(aid) => {
                    self.selected_army = aid;
                }
                game_ui::UiAction::CycleArmy(member_ids) => {
                    if member_ids.is_empty() {
                        continue;
                    }
                    let next = if let Some(current) = self.selected_army
                        && let Some(index) = member_ids.iter().position(|&id| id == current)
                    {
                        member_ids[(index + 1) % member_ids.len()]
                    } else {
                        member_ids[0]
                    };
                    self.selected_army = Some(next);
                }
                game_ui::UiAction::StopArmy(aid) => {
                    let cmd = Command::StopArmy {
                        army_id: core_sim::ArmyId(aid),
                    };
                    if let Ok(CommandOutcome::Applied) = self.world.apply_command(&cmd) {
                        self.province_dirty = true;
                        self.push_game_ui_journal(format!("Армия #{aid} остановлена"));
                    }
                }
            }
        }
        (focus, switch_to_editor)
    }

    fn push_game_ui_journal(&mut self, message: String) {
        self.game_ui_journal.push(game_ui::UiJournalEntry {
            day: self.world.day,
            message,
        });
        if self.game_ui_journal.len() > 40 {
            let over = self.game_ui_journal.len() - 40;
            self.game_ui_journal.drain(0..over);
        }
    }
}
