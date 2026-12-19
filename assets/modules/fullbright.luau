-- Fullbright: flattens lighting into a cheap, readable ambient term.
if game then
    pcall(function()
        local Lighting = game:GetService("Lighting")
        Lighting.Brightness = 2.4
        Lighting.OutdoorAmbient = Color3.fromRGB(180, 180, 190)
        Lighting.Ambient = Color3.fromRGB(150, 150, 165)
        Lighting.ClockTime = 14
        Lighting.GlobalShadows = false
        Lighting.FogEnd = 1000000
    end)
    ginger.log(1, "fullbright on")
else
    ginger.log(1, "fullbright loaded (no Roblox lighting here)")
end
