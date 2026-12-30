
        local fit = ...
        local delays, timeouts = {}, {}
        local function vector(x, y, z) return {x = x, y = y, z = z} end
        CS = {
            UnityEngine = {
                Vector3 = vector,
                HorizontalWrapMode = {Overflow = 1},
                Debug = {LogWarning = function(message) error(message) end},
            },
            OSProto = {PVPRoundHUDOPType = {RHOPT_OPEN_HERO_DETAIL = 0}},
            Assets = {Scripts = {Framework = {UI = {UIUtility = {
                RecordRoundTLogByEnum = function() end,
            }}}}},
        }
        ScheduleService = {SetTimeout = function(_, callback, delay)
            timeouts[#timeouts + 1] = callback
            delays[#delays + 1] = delay
        end}
        StatsService = {
            BeginDeepSample = function() return 1 end,
            EndDeepSampleByIndex = function() end,
        }
        PrefabVisibleMask = {BusinessMask2 = 0}
        EventService = {SendEvent = function() end}
        LuaEventID = {OnHeroDetailPanelOpen = 1}
        HeroDetailInfoRepaintFlag = {
            CardItem = 1, Level = 2, HpMp = 3, PosAndTypeTag = 4, Props = 5, HeroSkill = 6,
            Affix = 7, Equips = 8, LeftNum = 9, BtnGroup = 10, DivideLine = 11,
        }
        CSVector2 = vector
        local split = {rect = {xMin = -1}, position = 114}
        function split:TransformPoint(point)
            return vector(self.position + point.x, point.y, point.z)
        end
        local label = setmetatable({text = 'Marksman', fontSize = 30, resizeTextForBestFit = false,
                                    resizeTextMaxSize = 0, horizontalOverflow = 0}, {
            __index = function(value, key)
                if key == 'preferredWidth' then return #value.text * value.fontSize * 0.5 end
                if key == 'GetInstanceID' then return function() return 7 end end
            end,
        })
        local labelTf = {rect = {xMin = 0}, position = 20}
        label.rectTransform = labelTf
        function labelTf:TransformPoint(point)
            return vector(self.position + point.x, point.y, point.z)
        end
        function labelTf:InverseTransformPoint(point)
            return vector(point.x - self.position, point.y, point.z)
        end
        local itemTf = {
            rect = {width = 160}, pivot = {x = 0.5, y = 0.5},
            anchoredPosition = {x = 60, y = 0},
            GetInstanceID = function() return 9 end,
        }
        labelTf.parent = {parent = itemTf}
        function ForceRebuildLayoutImmediate()
            itemTf.rect.width = 40 + label.preferredWidth
            labelTf.position = itemTf.anchoredPosition.x - itemTf.pivot.x * itemTf.rect.width + 40
        end
        local row = {Find = function(_, path)
            if path == 'PropSplit' then return split end
        end}
        local clickProps = {transform = row, onClick = {}}
        local item = {tagTxt1 = label, _rootTf = itemTf}
        local panel = {
            visible = true,
            ShowData = {
                IsShowDataReady = true,
                SetBasicData = function() return true end,
                GetAnchor = function() return 0 end,
                HasPreviewCard = function() return true end,
                IsRefresh = true,
                IsPreload = true,
                SetComplexData = function() end,
                ForHover = false,
                HeroCfgID = 0,
            },
            _rootTf = {
                SmartSetAnchor = function() end,
                Find = function(_, path)
                    if path == 'InfoRoot/Content/OtherContent/ClickProps' then return row end
                end,
            },
            clickProps = clickProps,
            uiHeroTypeAndPosTipItemChild = item,
            Available = function() return true end,
            CloseExtraEffectTipsIfActorChanged = function() end,
            RefreshBG = function() end,
            PlayFadeIn = function() end,
            SetVisible = function() end,
            StartUpdate = function() end,
            AddDataBinding = function() end,
            RefreshAll = function() end,
            TryAutoOpenExtraEffectTips = function() end,
        }
        local flags = {with = function() return false end}
        fit(panel, flags)
        -- The item starts centred at 60 with width 160, so its left edge is -20 and
        -- the label starts at -20 + 40 = 20. That leaves 113 - 20 - 8 = 85 for 8 letters
        -- at 30 * 0.5 = 120, and shrinking keeps the label at the pinned left edge.
        assert(itemTf.pivot.x == 0 and itemTf.anchoredPosition.x == -20,
               itemTf.pivot.x .. ',' .. itemTf.anchoredPosition.x)
        assert(label.fontSize == math.floor(30 * 85 / 120), label.fontSize)
        assert(label.resizeTextForBestFit == false and label.horizontalOverflow == 1)
        assert(#timeouts == 2 and delays[1] == 0 and delays[2] == 0.5)
        fit(panel, flags)
        assert(label.fontSize == 21, 'repeated pass shrank the role further: ' .. label.fontSize)
        assert(#timeouts == 2, 'pending refit should coalesce timers')
        label.text = 'Mage'
        fit(panel, flags)
        -- Mage at 30 is 60 wide; its centred prefab box is 100 wide (left 10) and leaves
        -- 113 - (10 + 40) - 8 = 55, so it takes 27 rather than staying centred and overflowing.
        assert(label.fontSize == math.floor(30 * 55 / 60), label.fontSize)
        assert(itemTf.pivot.x == 0 and itemTf.anchoredPosition.x == 10,
               itemTf.pivot.x .. ',' .. itemTf.anchoredPosition.x)
        label.text = 'Marksman'
        fit(panel, flags)
        assert(label.fontSize == 21, label.fontSize)
        assert(itemTf.pivot.x == 0 and itemTf.anchoredPosition.x == -20)
        timeouts[2]()
        fit(panel, flags)
        assert(label.fontSize == 21, label.fontSize)
        assert(#timeouts == 4 and #delays == 4, #timeouts)
    