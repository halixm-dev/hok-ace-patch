
        local switch = ...
        local timeouts, calls = {}, {}
        local function vector(x, y, z) return {x = x, y = y, z = z} end
        CS = {UnityEngine = {
            UI = {Text = 'Text', HorizontalLayoutGroup = 'Layout'},
            RectTransform = {Axis = {Horizontal = 0, Vertical = 1}},
            HorizontalWrapMode = {Overflow = 1}, TextAnchor = {MiddleCenter = 4},
            Debug = {LogWarning = function(m) error(m) end},
        }}
        typeof = function(t) return t end
        CSVector2 = vector
        CommonUtility = {NotNull = function(_, v) return v ~= nil end}
        UIUtility = {ForceRebuildLayoutImmediate = function() end}
        ScheduleService = {SetTimeout = function(_, f, delay) timeouts[#timeouts + 1] = delay end}
        UILordOverviewInfoItemClassOperationType = {Overview = 1, Strategy = 2, GrowUp = 3}
        UILordOverviewInfoItemClassOverviewType = {SkinDefault = 1}
        UILordOverviewInfoItemClassTimeType = {None = 0}
        local function label(text)
            local tf = {anchoredPosition = vector(0, 0),
                        SetSizeWithCurrentAnchors = function(self, axis, w) self[axis] = w end}
            local l = setmetatable({text = text, fontSize = 30, rectTransform = tf,
                                    gameObject = {activeInHierarchy = true}}, {
                __index = function(t, k)
                    if k == 'preferredWidth' then return #t.text * t.fontSize * 0.5 end
                end,
            })
            tf.GetComponent = function() return l end
            return l
        end
        local function node(children)
            local n = {anchoredPosition = vector(0, 0), children = children or {}}
            n.Find = function(self, path) return self.children[path] end
            n.SetSizeWithCurrentAnchors = function(self, axis, w) self.width = w end
            return n
        end
        local names = {label('Overview'), label('Skill'), label('Combat Power')}
        local operation = node({
            Btn_Overview = node({OverviewTxt = names[1].rectTransform}),
            Btn_Strategy = node({StrategyTxt = names[2].rectTransform}),
            Btn_GrowUp = node({GrowUpTxt = names[3].rectTransform}),
            Line_Operation01 = node(), Line_Operation02 = node(),
        })
        operation.rect = {width = 300}
        local title, skin = label('Yixing'), label('Classic Skin')
        local group = node({Txt_Name = title.rectTransform, Txt_SKinName = skin.rectTransform})
        local layout = {spacing = 0}
        group.GetComponent = function() return layout end
        local item = {
            _rootTf = node({Operation = operation, ['Name/NameGroup'] = group}),
            Available = function() return true end,
            SetOperationType = function() end, SetOverviewType = function() end,
            SetTimeType = function() end, _RemoveTimer = function() end,
            _RefreshOverviewSubState = function() end,
            _RefreshLayout = function() calls[#calls + 1] = 'layout' end,
        }
        switch(item, 1)
        assert(item._currentOpType == 1 and calls[1] == 'layout' and #timeouts == 2)
        -- 25 letters at 30 * 0.5 against 300 - 66 of room: every tab takes the shared smaller size.
        local size = math.floor(30 * 234 / (25 * 15))
        for _, name in ipairs(names) do assert(name.fontSize == size, name.fontSize) end
        local x = operation.children.Line_Operation01.anchoredPosition.x
        assert(x > -150 and x < operation.children.Line_Operation02.anchoredPosition.x)
        assert(layout.spacing == 10 and skin.resizeTextForBestFit == false)
    