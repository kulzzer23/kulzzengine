# Тип населения: ремесленники
pop_type "pop_artisans" {
    name_ru = "Ремесленники"
    strata = "middle"
    color = [88, 132, 168]
    political_weight = 2.0
    literacy_base = 0.55
    tax_efficiency = 1.15
    needs = {
        good_food = 1.0
        good_materials = 0.5
        good_tools = 0.4
    }
    can_promote_to = ["pop_elites"]
    modifier_when_happy = "mod_productivity"
}
