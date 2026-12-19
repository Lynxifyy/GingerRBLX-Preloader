-- Wide FOV: more situational awareness on a small phone screen.
-- The camera may not exist yet at injection time, so wait for it.
local FOV = 90
task.spawn(function()
    for _ = 1, 120 do
        if game and workspace and workspace.CurrentCamera then
            pcall(function()
                workspace.CurrentCamera.FieldOfView = FOV
            end)
            ginger.log(1, "fov set to " .. FOV)
            return
        end
        task.wait(0.25)
    end
    ginger.log(2, "fov: camera not available")
end)
