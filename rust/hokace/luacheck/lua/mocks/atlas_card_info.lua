
        local refresh = ...
        local textureCount, objectCount, lowerCalls = 0, 0, 0
        local function vector(x, y) return {x = x, y = y} end
        local function makeColor(r, g, b, a) return {r = r, g = g, b = b, a = a} end
        CS = {
            UnityEngine = {
                UI = {Text = 'Text', RawImage = 'RawImage', LayoutElement = 'LayoutElement'},
                RectTransform = 'RectTransform',
                TextureFormat = {RGBA32 = 4},
                TextureWrapMode = {Clamp = 1},
                FilterMode = {Bilinear = 1},
                Color = makeColor,
                Texture2D = function(w, h)
                    textureCount = textureCount + 1
                    local tex = {width = w, height = h, pixels = 0, applied = false}
                    function tex:SetPixel() self.pixels = self.pixels + 1 end
                    function tex:Apply(mip, ro) self.applied = (mip == false and ro == true) end
                    return tex
                end,
                GameObject = function(name)
                    objectCount = objectCount + 1
                    local tf = {
                        name = name,
                        firstSibling = false,
                        SetParent = function(self, parent, keep)
                            assert(keep == false)
                            self.parent = parent
                            parent.children[self.name] = self
                        end,
                        SetAsFirstSibling = function(self) self.firstSibling = true end,
                    }
                    local obj = {name = name, components = {}}
                    function obj:AddComponent(kind)
                        local comp = {rectTransform = tf}
                        self.components[kind] = comp
                        return comp
                    end
                    return obj
                end,
            },
        }
        typeof = function(t) return t end
        CSVector2 = vector
        CommonUtility = {NotNull = function(_, v) return v ~= nil end}
        HeroTypeSwitchTab = {Evo = 2}
        ResData = {V8CardType = {CardType_Hero = 1, CardType_Talent = 4}}
        ScheduleService = {WaitTimeout = function() return 'wait' end}
        local function makeCard(preferredWidth, captureActive)
            local capture = {gameObject = {activeSelf = captureActive}}
            local cardRoot = {Find = function(_, path) return path == 'Icon_Capture' and capture or nil end}
            local info = {parent = cardRoot}
            local layout = {
                name = 'OSHTypeLayout',
                parent = info,
                rect = {width = 373},
                children = {},
            }
            layout.Find = function(self, path) return self.children[path] end
            local label = {
                name = 'Txt_OSHType',
                transform = {parent = layout},
                preferredWidth = preferredWidth,
            }
            return layout, label
        end
        local layout1, label1 = makeCard(180, true)
        local item = {
            _curSwitchTabType = 1,
            _curShowTabType = 4,
            uiCommonDerivativeCardChild = {},
            _rootTf = {
                GetComponentsInChildren = function(_, kind, includeInactive)
                    assert(kind == 'Text' and includeInactive == false)
                    return {[0] = label1, Length = 1}
                end,
            },
            SetSpinoffCardPlaceholder = function() end,
            HasDerivativeCard = function() return false end,
            Await = function() end,
            RefreshHistoryButton = function() end,
            LowerUIRefresh = function() lowerCalls = lowerCalls + 1 end,
        }
        refresh(item, true)
        local plate = layout1.children.HokAceSeriesBackground
        assert(lowerCalls == 1 and plate ~= nil and plate.firstSibling == true)
        assert(textureCount == 1 and objectCount == 1)
        assert(HOKACE_TalentSeriesGradient.pixels == 256 and HOKACE_TalentSeriesGradient.applied == true)
        assert(plate.sizeDelta.x == 245 and plate.sizeDelta.y == 44, plate.sizeDelta.x)
        assert(label1.color.r == 0.62 and label1.color.g == 0.86 and label1.color.b == 0.71)
        -- Re-running on a wider heading resizes the existing plate without duplicating objects/textures.
        label1.preferredWidth = 260
        refresh(item, true)
        assert(textureCount == 1 and objectCount == 1)
        assert(plate.sizeDelta.x == 276 and plate.sizeDelta.y == 44, plate.sizeDelta.x)
        -- A second card reuses the cached gradient texture.
        local layout2, label2 = makeCard(400, true)
        item._rootTf.GetComponentsInChildren = function() return {[0] = label2, Length = 1} end
        refresh(item, true)
        assert(textureCount == 1 and objectCount == 2)
        assert(layout2.children.HokAceSeriesBackground.sizeDelta.x == 373)
        -- Non-talent tabs do not create a background plate.
        local layout3, label3 = makeCard(180, true)
        item._curShowTabType = 1
        item._rootTf.GetComponentsInChildren = function() return {[0] = label3, Length = 1} end
        refresh(item, true)
        assert(layout3.children.HokAceSeriesBackground == nil)
    