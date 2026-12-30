# Тип населения: рабочие
pop_type "pop_workers" {
    name_ru = "Рабочие"
    strata = "lower"
    color = [135, 118, 96]
    political_weight = 1.0
    literacy_base = 0.25
    tax_efficiency = 0.90
    needs = {
        good_food = 1.0
        good_materials = 0.25
    }
    can_promote_to = ["pop_artisans"]
    modifier_when_happy = "mod_productivity"
}
