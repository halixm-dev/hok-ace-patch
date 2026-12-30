
        local setType = ...
        local warnings, timeouts, shown = 0, {}, nil
        CS = {UnityEngine = {Debug = {LogWarning = function() warnings = warnings + 1 end}}}
        super = {SetInterfaceType = function(page, kind) page.kind = kind end}
        UILordListClassInterfaceType = {ChessPlayer = 1, TotalLegendPoint = 2}
        UIUtility = {SetActive = function(_, target, value) shown = value end}
        ScheduleService = {SetTimeout = function(_, fn, delay) timeouts[#timeouts + 1] = delay end}
        local page = {btn_Click = {}, Available = function() return true end}
        setType(page, 1)
        assert(page.kind == 1 and shown == true)
        assert(warnings == 1 and #timeouts == 2 and timeouts[1] == 0 and timeouts[2] == 0.5)
        setType(page, 2)
        assert(page.kind == 2 and shown == false and rawget(_G, 'HOKACE_LordHeader') ~= nil)
    