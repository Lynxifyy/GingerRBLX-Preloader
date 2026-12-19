-- Clean HUD: strips chrome that costs fill rate and attention.
local hidden = { "PlayerList", "Chat", "Backpack", "EmotesMenu", "Health", "PlayerEmotes" }
if game then
    pcall(function()
        local StarterGui = game:GetService("StarterGui")
        for _, name in ipairs(hidden) do
            pcall(function() StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType[name], false) end)
        end
    end)
end
ginger.log(1, "clean hud applied (" .. #hidden .. " elements)")
