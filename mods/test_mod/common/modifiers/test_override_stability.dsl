# Переопределение mod_stability_high через другой путь файла
modifier "mod_stability_high" {
    name_ru = "Высокая стабильность (мод)"
    effects = {
        tax_income_mult = 0.20
        pop_growth_mult = 0.08
        stability_drift = 0.40
    }
}
