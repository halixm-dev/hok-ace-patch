
        local populate = ...
        local viewData = {{}, {}}
        local populated
        local bar = {
            layout = {},
            list = {GetWidth = function() return 412 end},
            campTabList = {UpdateListView = function() assert(HOKACE_CampTabSpace == 22) end},
            campTabListTimiList = {
                SetData = function(_, data) assert(data == viewData); populated = true end,
                SetSelectIndex = function(_, index) assert(index == 2) end,
            },
            Await = function(_, frames) assert(frames == 1) end,
            ConvertRelationToIndex = function() return 2 end,
        }
        CSVector2 = function(x, y) return {x = x, y = y} end
        CoroutineService = {WaitFramesForPromise = function(_, frames) return frames end}
        debug.setupvalue(populate, 1, bar)
        debug.setupvalue(populate, 2, _ENV)
        debug.setupvalue(populate, 3, viewData)
        populate()
        assert(populated and bar.layout.space.x == 22)
    