# События кризиса «Огонь и сажа» (events/*.dsl).
# Ставятся фазами механики mech_soot_crisis через on_enter_event.

event "soot_crisis.1" {
    title_ru = "Дым над шлюзами"
    desc_ru = "Сажа забила решётки, и вода уходит из шлюзов. Гильдия требует денег на чистку, а вольница — вина для тех, кто станет чистить."
    option "pay_the_guild" {
        label_ru = "Заплатить гильдии"
        effect = {
            add_treasury = { amount = -25.0 }
            add_council = { target = "mech_sluice_council", seat = "ash_guild", influence = 0.5, loyalty = 0.15 }
            add_var = { var = "soot_credit", amount = 1.0 }
        }
    }
    option "draft_the_bargemen" {
        label_ru = "Согнать вольницу на чистку"
        effect = {
            add_council = { target = "mech_sluice_council", seat = "bargemen", influence = -0.5, loyalty = -0.2 }
            add_situation = { target = "mech_soot_crisis", amount = 6.0 }
        }
    }
}

event "soot_crisis.2" {
    title_ru = "Великое пожарище"
    desc_ru = "Пламя перекинулось на склады. Коллегия собралась в полном составе и ждёт слова державы."
    option "open_the_granaries" {
        label_ru = "Открыть амбары"
        effect = {
            add_treasury = { amount = -40.0 }
            add_council = { target = "mech_sluice_council", influence = 0.0, loyalty = 0.2 }
            set_var = { var = "soot_credit", value = 0.0 }
        }
    }
    option "let_it_burn" {
        label_ru = "Пусть горит"
        effect = {
            add_situation = { target = "mech_soot_crisis", amount = 8.0 }
            add_council = { target = "mech_sluice_council", influence = 0.0, loyalty = -0.25 }
            add_modifier = { modifier = "mod_stability_low", days = 180 }
        }
    }
}
