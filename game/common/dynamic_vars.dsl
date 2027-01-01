# Динамические переменные державы и провинций (dynamic_vars).
# country-скоуп: счётчики обязательств державы; province-скоуп: местные очаги сажи.
dynamic_vars {
    soot_credit = { scope = "country", default = 0.0 }
    ash_index = { scope = "province", default = 1.0 }
}
