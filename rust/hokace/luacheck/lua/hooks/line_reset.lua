
local reset = rawget(_G, "HOKACE_LineBreakReset")
if reset == nil then
    local setter
    local runner
    local function resetFlag()
        if setter == nil then
            pcall(function() setter = CS.UnityEngine.TextRendering.SetFlag end)
        end
        if setter then pcall(setter, false) end
    end
    reset = function()
        resetFlag()
        pcall(function()
            local current = CoroutineService:GetRunner()
            if current ~= nil and current ~= runner then
                CoroutineService:AddLateUpdate(resetFlag)
                runner = current
            end
        end)
    end
    rawset(_G, "HOKACE_LineBreakReset", reset)
end
reset()
