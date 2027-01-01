# Совет фракций «Коллегия шлюзов» (архетип Council).
# Места с влиянием и лояльностью; на краях лояльности включаются пассивные модификаторы.
mechanic "mech_sluice_council" {
    archetype = "council"
    name_ru = "Коллегия шлюзов"
    enabled_for = "all"
    ui_slot = "country.mechanics_tab"
    initial_influence = 4.0
    initial_loyalty = 0.55
    seats = [
        {
            id = "wardens"
            name_ru = "Смотрители шлюзов"
            initial_influence = 6.0
            initial_loyalty = 0.72
            high_loyalty_modifier = "mod_stability_high"
            low_loyalty_modifier = "mod_stability_low"
            high_loyalty_threshold = 0.7
            low_loyalty_threshold = 0.3
            actions = [
                {
                    id = "reward_wardens"
                    name_ru = "Наградить смотрителей"
                    cooldown_days = 60
                    cost = {
                        treasury = 18.0
                    }
                    effects = [
                        {
                            add_council = {
                                target = "mech_sluice_council"
                                seat = "wardens"
                                influence = 1.0
                                loyalty = 0.12
                            }
                        },
                    ]
                },
            ]
        },
        {
            id = "bargemen"
            name_ru = "Речная вольница"
            initial_influence = 5.0
            initial_loyalty = 0.48
            high_loyalty_modifier = "mod_stability_high"
            low_loyalty_modifier = "mod_stability_low"
            high_loyalty_threshold = 0.7
            low_loyalty_threshold = 0.3
        },
        {
            id = "ash_guild"
            name_ru = "Гильдия сажи"
            initial_influence = 3.0
            initial_loyalty = 0.26
            high_loyalty_modifier = "mod_productivity"
            low_loyalty_modifier = "mod_stability_low"
            high_loyalty_threshold = 0.7
            low_loyalty_threshold = 0.3
        },
        {
            id = "clerks"
            name_ru = "Писцовая палата"
            initial_influence = 2.0
            initial_loyalty = 0.6
            high_loyalty_modifier = "mod_productivity"
            low_loyalty_modifier = "mod_stability_low"
            high_loyalty_threshold = 0.65
            low_loyalty_threshold = 0.35
        },
    ]
    actions = [
        {
            id = "convene_collegium"
            name_ru = "Созвать коллегию"
            cooldown_days = 120
            cost = {
                treasury = 12.0
            }
            effects = [
                {
                    add_council = {
                        target = "mech_sluice_council"
                        influence = 0.0
                        loyalty = 0.05
                    }
                },
            ]
        },
    ]
}
