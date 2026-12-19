-- Shadow Killer: shadows are the first luxury to go.
if game then
    pcall(function()
        local Lighting = game:GetService("Lighting")
        Lighting.GlobalShadows = false
        Lighting.ShadowSoftness = 0
    end)
end
ginger.log(1, "shadow pass disabled")
