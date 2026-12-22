local tier, cooldown = nil, 0
ginger.on_tick(function(dt)
    cooldown = cooldown - dt
    if cooldown > 0 then return end
    local s = ginger.stats()
    tier = tier or s.quality_tier
    if s.frame_ms < s.budget_ms * 0.6 and tier < 3 then
        tier = tier + 1
        ginger.perf.set("quality_tier", tier)
        cooldown = 4
    elseif s.frame_ms > s.budget_ms * 1.2 and tier > 0 then
        tier = tier - 1
        ginger.perf.set("quality_tier", tier)
        cooldown = 2
    end
end)
ginger.log(1, "quality ramp armed")
