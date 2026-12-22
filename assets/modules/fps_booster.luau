-- Adaptive scale driven by measured frame time, not a guess.
local floor, ceil = 0.55, 1.0
local scale = 1.0
local cooldown = 0
ginger.perf.set("adaptive_scale", 1)
ginger.on_tick(function(dt)
    cooldown = cooldown - dt
    if cooldown > 0 then return end
    local s = ginger.stats()
    if s.frame_ms > s.budget_ms * 1.15 and scale > floor then
        scale = math.max(floor, scale - 0.05)
        ginger.perf.set("render_scale", scale)
        cooldown = 0.5
    elseif s.frame_ms < s.budget_ms * 0.7 and scale < ceil then
        scale = math.min(ceil, scale + 0.03)
        ginger.perf.set("render_scale", scale)
        cooldown = 1.5
    end
end)
ginger.log(1, "fps booster armed")
