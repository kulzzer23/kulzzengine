# Универсальная шкала стабильности (архетип Gauge)
mechanic "mech_stability" {
    archetype = "gauge"
    name_ru = "Стабильность державы"
    enabled_for = "all"
    ui_slot = "country.mechanics_tab"
    min = 0.0
    max = 100.0
    initial = 55.0
    monthly_drift = 0.50
    thresholds = [
        {
            id = "low"
            name_ru = "Кризис"
            min = 0.0
            max = 29.0
            modifier = "mod_stability_low"
        },
        {
            id = "high"
            name_ru = "Порядок"
            min = 70.0
            max = 100.0
            modifier = "mod_stability_high"
        },
    ]
    actions = [
        {
            id = "stabilize_campaign"
            name_ru = "Меры стабилизации"
            cooldown_days = 180
            cost = {
                treasury = 40.0
                good_food = 5.0
            }
            effects = [
                {
                    add_mechanic_value = {
                        target = "mech_stability"
                        amount = 10.0
                    }
                },
            ]
        },
    ]
}
