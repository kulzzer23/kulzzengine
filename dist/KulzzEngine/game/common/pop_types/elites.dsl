# Тип населения: элиты
pop_type "pop_elites" {
    name_ru = "Элиты"
    strata = "upper"
    color = [166, 132, 74]
    political_weight = 5.0
    literacy_base = 0.85
    tax_efficiency = 1.30
    needs = {
        good_food = 1.5
        good_tools = 1.0
    }
    can_promote_to = []
    modifier_when_happy = "mod_stability_high"
}
