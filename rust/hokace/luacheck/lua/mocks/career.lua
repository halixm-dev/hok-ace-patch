
        local setTabs = ...
        local timeouts = {}
        local function vector(x, y) return {x = x, y = y} end
        CS = {
            Timi = {TimiMenuOption = function(name, key) return {name = name, key = key} end},
            UnityEngine = {
                UI = {Text = 'Text', HorizontalLayoutGroup = 'Layout'},
                RectTransform = {Axis = {Horizontal = 0}},
                HorizontalWrapMode = {Overflow = 1},
            },
        }
        typeof = function(t) return t end
        CSVector2 = vector
        Localize = {GetString = function(key) return key end}
        CAREER_TAB = {OVERVIEW = 1, SEASON = 2, CHAMPIONSHIP = 3, KING = 4}
        CareerData = {IsMyHamePage = function() return true end}
        PBDataManager = {ResRankReachChallengeCfg = {Get = function() return {} end}}
        GameSeasonData = {GetCurSeasonID = function() return 1 end}
        SystemUnlockData = {CheckUnLockState = function() return true end}
        ResData = {RES_SYSTEM_TYPE = {UNLOCK_RANKREACH_CHALLENGE = 1}}
        CommonUtility = {NotNull = function(_, v) return v ~= nil end}
        ScheduleService = {SetTimeout = function(_, f, delay) timeouts[#timeouts + 1] = delay end}
        local function rect()
            return {anchorMin = vector(0, 0), anchorMax = vector(1, 1), anchoredPosition = vector(9, 3),
                    pivot = vector(0.5, 0.5), SetSizeWithCurrentAnchors = function(self, _, w) self.width = w end}
        end
        local layout = {enabled = true}
        local list = rect()
        list.parent = rect()
        list.GetComponent = function() return layout end
        local items, labels = {}, {}
        for i, name in ipairs({'Overview', 'Record', 'King of Kings'}) do
            local item = rect()
            item.gameObject = {activeSelf = true}
            item.labels = {}
            for _, path in ipairs({'Group/Select/Txt_Select', 'Group/UnSelect/Txt_UnSelect'}) do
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
        list.childCount = #items
        list.GetChild = function(_, i) return items[i + 1] end
        local page = {
            tabList01 = {transform = list, SetOptions = function(self, options) self.options = options end},
            Available = function() return true end,
            CheckMyChampionCanOpen = function() return false end,
            UnRegisterCareerBusinessCardRedDot = function(self) self.unregistered = true end,
            RegisterCareerForRedDot = function() end,
            RegisterCareerKingRedDot = function() end,
        }
        setTabs(page)
        assert(#page.tabList01.options == 3 and page.unregistered and layout.enabled == false)
        assert(list.parent.width == 756 and #timeouts == 1 and timeouts[1] == 0)
        -- King of Kings is widest: 13 * 40 * 0.5 = 260 against 216 of room.
        for _, label in ipairs(labels) do
            assert(label.fontSize == math.floor(40 * 216 / 260), label.fontSize)
            assert(label.resizeTextForBestFit == false and label.horizontalOverflow == 1)
        end
        assert(items[1].anchoredPosition.x == -252 and items[3].anchoredPosition.x == 252)
    