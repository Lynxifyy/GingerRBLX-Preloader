-- Anti AFK: a cheap, spaced nudge keeps the idle timer from firing.
local VirtualUser = nil
if game then
    pcall(function() VirtualUser = game:GetService("VirtualUser") end)
end
local acc = 0
ginger.on_tick(function(dt)
    acc = acc + dt
    if acc < 60 then return end
    acc = 0
    if VirtualUser then
        pcall(function() VirtualUser:ClickButton2(Vector2.new()) end)
    end
end)
ginger.log(1, "anti-afk armed (60s interval)")
