# Конфигурация модуля war_exhaustion
module "war_exhaustion" {
    monthly_decay = 0.0100
    war_drift = 0.0050
    battle_loss_gain = 0.0500
    capture_gain = 0.1000
    propaganda_cost = 25.0
    propaganda_relief = 0.2000
    propaganda_cooldown_days = 30
}
