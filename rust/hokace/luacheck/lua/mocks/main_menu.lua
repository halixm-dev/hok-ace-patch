
        local setData = ...
        assert(debug.getupvalue(setData, 2) == 'perRowShowCnt')
        debug.setupvalue(setData, 2, 4)
        CS = {UnityEngine = {HorizontalWrapMode = {Overflow = 1}, Debug = {LogWarning = function(m) error(m) end}}}
        string.isNullOrEmpty = function(v) return v == nil or v == '' end
        CommonUtility = {NotNull = function(_, v) return v ~= nil end}
        LobbyData = {GetLobbyEntryNodeNameSuffix = function() return '' end}
        UILobbyMenuLittleItemClassLineStatus = {Moderate = 0, Left = 1, Right = 2}
        local function item(id)
            local label = setmetatable({fontSize = 20, resizeTextForBestFit = true, resizeTextMaxSize = 40,
                                        horizontalOverflow = 0}, {
                __index = function(t, k)
                    if k == 'preferredWidth' then return #t.text * t.fontSize * 0.5 end
                    if k == 'GetInstanceID' then return function() return id end end
                end,
            })
            return {
                content = label, _rootTf = {rect = {width = 195}}, _rootGo = {},
                UnregisterRedDot = function() end, RedDotCallBack = function() end,
                SetEmptyStatus = function() end, SetShowLine = function() end, SetIcon = function() end,
                SetContent = function(self, text) self.content.text = text end, SetLineStatus = function() end,
            }
        end
        local names = {'Custom', 'Achievement', 'Collection Hall', 'Mail'}
        local items = {}
        for i, name in ipairs(names) do
            items[i] = item(i)
            setData(items[i], {cfg = {Name = name, IconPath = '', RedName = ''}}, i, false)
        end
        local filler = item(9)
        setData(filler, {empty = true}, 5, false)
        assert(filler.content.text == nil and filler.content.resizeTextForBestFit == true)
        -- Collection Hall is widest: 15 * 40 * 0.5 = 300 against 183 of room.
        local size = math.floor(40 * 183 / 300)
        for i, it in ipairs(items) do
            assert(it.content.text == names[i], it.content.text)
            assert(it.content.fontSize == size, it.content.fontSize)
            assert(it.content.resizeTextForBestFit == false and it.content.horizontalOverflow == 1)
        end
    