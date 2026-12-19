-- Render Distance: cut what you cannot see before it costs a draw call.
local RADIUS = 512
if game and workspace then
    pcall(function()
        workspace.StreamingEnabled = true
        workspace.StreamingTargetRadius = RADIUS
    end)
end
ginger.log(1, "streaming radius -> " .. RADIUS)
