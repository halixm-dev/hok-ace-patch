    local state = rawget(_G, "HOKACE_HeroRoleFit")
    if state == nil then
        state = {sizes = {}, pending = setmetatable({}, {__mode = "k"})}
        rawset(_G, "HOKACE_HeroRoleFit", state)
    end
    local function fitHeroRole()
        if not self:Available() then return end
        local item = self.uiHeroTypeAndPosTipItemChild
        if item == nil then return end
        local label = item.tagTxt1
        if label == nil then return end
        local labelTf = label.rectTransform
        if labelTf == nil then return end
        local split = nil
        local clickProps = self.clickProps
        if clickProps ~= nil then
            local propsTf = clickProps.transform
            if propsTf ~= nil then
                split = propsTf:Find("PropSplit")
            end
        end
        if split == nil then
            local root = self._rootTf
            if root ~= nil then
                local propsTf = root:Find("InfoRoot/Content/OtherContent/ClickProps")
                if propsTf ~= nil then
                    split = propsTf:Find("PropSplit")
                end
            end
        end
        if split == nil then return end
        local itemTf = item._rootTf
        if itemTf == nil and labelTf.parent ~= nil then
            itemTf = labelTf.parent.parent
        end
        if itemTf == nil then return end
        local labelId = label:GetInstanceID()
        local itemId = itemTf:GetInstanceID()
        local base = state.sizes[labelId]
        if base ~= nil and base.item ~= itemId then base = nil end
        if base == nil then
            local text = label.text
            if type(text) ~= "string" or text == "" then return end
            local size = label.resizeTextForBestFit and label.resizeTextMaxSize or label.fontSize
            if type(size) ~= "number" or size <= 0 then return end
            local pivot = itemTf.pivot
            local pos = itemTf.anchoredPosition
            base = {size = size, item = itemId, center = pos.x, pivotX = pivot.x, pivotY = pivot.y}
            state.sizes[labelId] = base
        end
        label.resizeTextForBestFit = false
        label.horizontalOverflow = CS.UnityEngine.HorizontalWrapMode.Overflow
        label.fontSize = base.size
        local pos = itemTf.anchoredPosition
        itemTf.pivot = CSVector2(base.pivotX, base.pivotY)
        itemTf.anchoredPosition = CSVector2(base.center, pos.y)
        pcall(function() ForceRebuildLayoutImmediate(itemTf) end)
        local width = label.preferredWidth
        if type(width) ~= "number" or width <= 0 then return end
        local baseWidth = itemTf.rect.width
        if type(baseWidth) ~= "number" or baseWidth <= 0 then return end
        local left = base.center - base.pivotX * baseWidth
        itemTf.pivot = CSVector2(0, base.pivotY)
        itemTf.anchoredPosition = CSVector2(left, pos.y)
        pcall(function() ForceRebuildLayoutImmediate(itemTf) end)
        local splitLeft = split:TransformPoint(CS.UnityEngine.Vector3(split.rect.xMin, 0, 0))
        local room = labelTf:InverseTransformPoint(splitLeft).x - labelTf.rect.xMin - 8
        if room <= 0 then return end
        if width > room then
            label.fontSize = math.max(1, math.floor(base.size * room / width))
        end
    end
    local function run()
        local ok, err = pcall(fitHeroRole)
        if not ok then
            pcall(function()
                CS.UnityEngine.Debug.LogWarning("HOKACE hero role fit: " .. tostring(err))
            end)
        end
    end
    run()
    pcall(function()
        if state.pending[self] ~= nil then return end
        local token = {}
        state.pending[self] = token
        ScheduleService:SetTimeout(function()
            if state.pending[self] == token then run() end
        end, 0)
        ScheduleService:SetTimeout(function()
            if state.pending[self] ~= token then return end
            state.pending[self] = nil
            run()
        end, 0.5)
    end)
