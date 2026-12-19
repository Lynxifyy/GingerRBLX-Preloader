-- Particle Trim: overdraw is a fill-rate tax; cap it.
local MAX_RATE = 20
local trimmed = 0
if game and workspace then
    pcall(function()
        for _, d in ipairs(workspace:GetDescendants()) do
            if d:IsA("ParticleEmitter") and d.Rate > MAX_RATE then
                d.Rate = MAX_RATE
                trimmed = trimmed + 1
            end
        end
    end)
end
ginger.log(1, "particle trim: " .. trimmed .. " emitters capped")
