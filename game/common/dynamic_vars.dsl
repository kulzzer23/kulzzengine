# Динамические переменные державы и провинций (dynamic_vars).
# country-скоуп: счётчики обязательств державы; province-скоуп: местные очаги сажи.
dynamic_vars {
    soot_credit = { name_ru = "Сажевый долг", scope = "country", default = 0.0 }
    ash_index = { name_ru = "Индекс сажи", scope = "province", default = 1.0 }
}
