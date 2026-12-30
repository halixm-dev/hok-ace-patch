
        local setData = ...
        CS = {UnityEngine = {HorizontalWrapMode = {Overflow = 1}, Debug = {LogWarning = function(m) error(m) end}}}
        string.isNullOrEmpty = function(v) return v == nil or v == '' end
        local function item(id)
            local label = setmetatable({fontSize = 20, resizeTextForBestFit = true, resizeTextMaxSize = 33,
                                        horizontalOverflow = 0}, {
                __index = function(t, k)
                    if k == 'preferredWidth' then return #t.text * t.fontSize * 0.5 end
                    if k == 'GetInstanceID' then return function() return id end end
                end,
            })
            return {
                name = label, _rootTf = {rect = {width = 136}},
                ForceStopFly = function() end, GetSourceData = function() return nil end,
                SetIcon = function() end, SetName = function(self, text) self.name.text = text end,
                RedDotCallBack = function() end, RefreshLevel = function() end,
            }
        end
        local names = {'Challenge', 'Chessplayer', 'Card', 'Lineup'}
        local items = {}
        for i, name in ipairs(names) do
            items[i] = item(i)
            setData(items[i], {entryJumpCfg = {Name = name, Sort = i, RedName = ''}})
        end
        -- Challenge + Chessplayer is the widest pair: (9 + 11) / 2 * 33 * 0.5 = 165 against 144 of room.
        for i, it in ipairs(items) do
            assert(it.name.text == names[i], it.name.text)
            assert(it.name.fontSize == 28, it.name.fontSize)
            assert(it.name.resizeTextForBestFit == false and it.name.horizontalOverflow == 1)
        end
        setData(items[2], {entryJumpCfg = {Name = 'Chessplayer', Sort = 2, RedName = ''}})
        assert(items[2].name.fontSize == 28 and items[2].name.text == 'Chessplayer')
    