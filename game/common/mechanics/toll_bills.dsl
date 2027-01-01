# Накопленный спецресурс «Резерв векселей» (архетип Pool).
# Векселя копятся сами (monthly_income) и тратятся указами, дающими казну.
mechanic "mech_toll_bills" {
    archetype = "pool"
    name_ru = "Резерв векселей"
    enabled_for = "all"
    ui_slot = "country.mechanics_tab"
    min = 0.0
    max = 120.0
    initial = 18.0
    monthly_income = 2.5
    actions = [
        {
            id = "cash_toll_bills"
            name_ru = "Учесть векселя"
            cooldown_days = 30
            cost = {
                pool = 12.0
            }
            effects = [
                {
                    add_treasury = {
                        amount = 45.0
                    }
                },
                {
                    add_mechanic_value = {
                        target = "mech_stability"
                        amount = -1.0
                    }
                },
            ]
        },
        {
            id = "pledge_future_toll"
            name_ru = "Заложить будущий сбор"
            cooldown_days = 90
            cost = {
                treasury = 10.0
            }
            effects = [
                {
                    add_pool = {
                        target = "mech_toll_bills"
                        amount = 20.0
                    }
                },
            ]
        },
    ]
}
