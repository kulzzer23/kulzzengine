# Многофазный кризис «Огонь и сажа» (архетип Situation).
# Быстрый дрейф (+12/мес) и 3 фазы: удобно проверить вход в фазу и постановку события.
mechanic "mech_soot_crisis" {
    archetype = "situation"
    name_ru = "Огонь и сажа"
    enabled_for = "all"
    ui_slot = "country.mechanics_tab"
    min = 0.0
    max = 100.0
    initial = 6.0
    monthly_drift = 12.0
    phases = [
        {
            range = [0.0, 32.0]
            name_ru = "Тлеющие очаги"
            modifier = "mod_productivity"
        },
        {
            range = [33.0, 69.0]
            name_ru = "Дым над шлюзами"
            modifier = "mod_stability_low"
            on_enter_event = "soot_crisis.1"
        },
        {
            range = [70.0, 100.0]
            name_ru = "Великое пожарище"
            modifier = "mod_stability_low"
            on_enter_event = "soot_crisis.2"
        },
    ]
    auto_complete = false
    actions = [
        {
            id = "flood_the_pits"
            name_ru = "Затопить штольни"
            cooldown_days = 45
            cost = {
                treasury = 25.0
                good_tools = 2.0
            }
            effects = [
                {
                    add_situation = {
                        target = "mech_soot_crisis"
                        amount = -18.0
                    }
                },
            ]
        },
        {
            id = "fan_the_flames"
            name_ru = "Раздуть пламя"
            cooldown_days = 15
            cost = {
                treasury = 4.0
            }
            effects = [
                {
                    add_situation = {
                        target = "mech_soot_crisis"
                        amount = 14.0
                    }
                },
            ]
        },
    ]
}
