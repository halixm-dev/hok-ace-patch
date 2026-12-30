
        local initMain = ...
        local timeouts, setOptions, single = {}, nil, false
        local function vector(x, y) return {x = x, y = y} end
        CS = {
            Timi = {TimiMenuOption = function(name, key) return {name = name, key = key} end},
            UnityEngine = {
                UI = {Text = 'Text', HorizontalLayoutGroup = 'Layout'},
                RectTransform = {Axis = {Horizontal = 0}},
                HorizontalWrapMode = {Overflow = 1},
                TextAnchor = {MiddleCenter = 4},
            },
        }
        typeof = function(t) return t end
        CSVector2 = vector
        Localize = {GetString = function(key) return key end}
        CommonUtility = {NotNull = function(_, v) return v ~= nil end}
        ScheduleService = {SetTimeout = function(_, f, delay) timeouts[#timeouts + 1] = delay end}
        local function rect()
            return {
                anchorMin = vector(0.5, 0), anchorMax = vector(0.5, 0),
                anchoredPosition = vector(0, 0), pivot = vector(0.5, 0.5),
                SetSizeWithCurrentAnchors = function(self, _, w) self.width = w end,
            }
        end
        local layout = {enabled = true}
        local menu = rect()
        menu.parent = rect()
        menu.GetComponent = function() return layout end
        local items, labels = {}, {}
        for i, name in ipairs({'ACE Tournament', 'Diamond Frenzy'}) do
            local item = rect()
            item.gameObject = {activeSelf = true}
            item.labels = {}
            for _, path in ipairs({'Select/Txt_Select', 'UnSelect'}) do
                local label = setmetatable({text = name, fontSize = 30, resizeTextForBestFit = true}, {
                    __index = function(t, k)
                        if k == 'preferredWidth' then return #t.text * t.fontSize * 0.5 end
                    end,
                })
                item.labels[path] = {GetComponent = function() return label end}
                labels[#labels + 1] = label
            end
            item.Find = function(self, path) return self.labels[path] end
            items[i] = item
        end
        menu.childCount = #items
        menu.GetChild = function(_, i) return items[i + 1] end
        local page = {
            _menuTreeItems = {{Title = 'ACE Tournament'}, {Title = 'Diamond Frenzy'}},
            mainMenu = {transform = menu, SetOptions = function(_, opts) setOptions = opts end},
            submenuListTimiList = {SetSingleSelectMode = function() single = true end},
            Available = function() return true end,
        }
        initMain(page)
        assert(setOptions ~= nil and single == true and layout.enabled == false)
        assert(menu.parent.width == 688 and menu.width == 688, menu.width)
        assert(menu.anchoredPosition.x == 344, menu.anchoredPosition.x)
        for _, label in ipairs(labels) do
            assert(label.fontSize == 38, label.fontSize)
            assert(label.resizeTextForBestFit == false and label.horizontalOverflow == 1)
            assert(label.alignment == CS.UnityEngine.TextAnchor.MiddleCenter, label.alignment)
        end
        assert(items[1].width == 344 and items[2].width == 344)
        assert(items[1].anchoredPosition.x == -172 and items[2].anchoredPosition.x == 172)
        assert(#timeouts == 1 and timeouts[1] == 0)
    