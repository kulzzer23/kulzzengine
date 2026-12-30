# Панель базовых указов (архетип ButtonSet)
mechanic "mech_policy_decrees" {
    archetype = "button_set"
    name_ru = "Указы управления"
    enabled_for = "all"
    ui_slot = "country.actions_bar"
    actions = [
        {
            id = "decree_emergency_levy"
            name_ru = "Чрезвычайный сбор"
            cooldown_days = 365
            cost = {
                treasury = 5.0
            }
            effects = [
                {
                    add_treasury = {
                        amount = 50.0
                    }
                },
                {
                    add_mechanic_value = {
                        target = "mech_stability"
                        amount = -8.0
                    }
                },
            ]
        },
        {
            id = "decree_work_charter"
            name_ru = "Ремесленная хартия"
            cooldown_days = 240
            cost = {
                treasury = 35.0
                good_tools = 2.0
            }
            effects = [
                {
                    add_modifier = {
                        modifier = "mod_productivity"
                        days = 180
                    }
                },
            ]
        },
    ]
}
