-- FPS Booster: raises the ceiling, lets the governor buy frames with
-- resolution, and only trades post-process quality when p95 stays over budget.
local target = 120
ginger.perf.set("fps_cap", target)
ginger.perf.set("unlock_fps", 1)
ginger.perf.set("adaptive_scale", 1)
ginger.perf.set("thermal_guard", 1)

local tier = 3
ginger.perf.set("quality_tier", tier)

local frames = 0
ginger.on_tick(function(dt)
    frames = frames + 1
    if frames % 45 ~= 0 then return end
    local s = ginger.stats()
    local budget = 1000 / target
    if s.p95_ms > budget * 1.15 and tier > 0 then
        tier = tier - 1
        ginger.perf.set("quality_tier", tier)
    elseif s.p95_ms < budget * 0.75 and tier < 3 then
        tier = tier + 1
        ginger.perf.set("quality_tier", tier)
    end
end)

if game then
    pcall(function()
        local Lighting = game:GetService("Lighting")
        Lighting.GlobalShadows = false
        Lighting.FogEnd = 1000000
        Lighting.ShadowSoftness = 0
    end)
end
ginger.log(1, "fps booster armed at " .. target .. " fps")
