
        local setData = ...
        assert(debug.getupvalue(setData, 1) == 'ShowNameToItemType')
        assert(debug.getupvalue(setData, 2) == '_ENV')
        debug.setupvalue(setData, 1, {Days = 1})
        debug.setupvalue(setData, 2, _ENV)
        local timeouts = {}
        CS = {UnityEngine = {
            UI = {Text = 'Text'}, RectTransform = {Axis = {Horizontal = 0}},
            TextAnchor = {MiddleCenter = 4}, HorizontalWrapMode = {Overflow = 1}, VerticalWrapMode = {Overflow = 1},
        }}
        typeof = function(t) return t end
        CSVector2 = function(x, y) return {x = x, y = y} end
        CommonUtility = {NotNull = function(_, v) return v ~= nil end}
        ScheduleService = {SetTimeout = function(_, f, delay) timeouts[#timeouts + 1] = delay end}
        local value = setmetatable({fontSize = 30, name = 'Txt_Num'}, {
            __index = function(t, k)
                if k == 'preferredWidth' then return #t.text * t.fontSize * 0.3 end
            end,
        })
        local unit = {text = 'Days', enabled = true}
        local valueTf = {GetComponent = function() return value end,
                         SetSizeWithCurrentAnchors = function(self, _, w) self.width = w end}
        value.rectTransform = {parent = {name = 'Btn_CarrerDetail'}}
        local button = {Find = function(_, path)
            if path == 'Txt_Num' then return valueTf end
            if path == 'Group/Txt_Title' then return {GetComponent = function() return unit end} end
        end}
        local cell = {
            _rootTf = {
                Find = function(_, path) return path == 'Btn_CarrerDetail' and button or nil end,
                parent = {GetComponentsInChildren = function() return {[0] = value, Length = 1} end},
            },
            Available = function() return true end,
            SetTxt_Num = function(self, text) value.text = text end,
            SetLine = function() end,
            SetType = function(self, kind) self.kind = kind end,
        }
        setData(cell, {ShowName = 'Days', value = 65}, 1, false)
        assert(cell.kind == 1 and valueTf.width == 172 and unit.enabled == false)
        assert(value.text == '<color=#FFFFFF00>00 </color>65 Days', value.text)
        assert(value.fontSize == math.floor(27 * 212 / (#value.text * 27 * 0.3)), value.fontSize)
        assert(#timeouts == 2 and timeouts[1] == 0 and timeouts[2] == 0.5)
    