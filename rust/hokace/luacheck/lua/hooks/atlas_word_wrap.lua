
function(item)
    local label = item.name
    local original = label.text
    local defaults = rawget(_G, "HOKACE_AtlasNameDefaults")
    if defaults == nil then
        defaults = setmetatable({}, {__mode = "k"})
        rawset(_G, "HOKACE_AtlasNameDefaults", defaults)
    end
    local style = defaults[item]
    if style == nil then
        style = {label.fontSize, label.horizontalOverflow}
        defaults[item] = style
    end
    label.fontSize, label.horizontalOverflow = style[1], style[2]
    if not original:find("[A-Za-z]") or original:find("[<>]") then return end
    local width = label.rectTransform.rect.width
    local text = original:gsub("[\r\n]+", " ")
    local widest = label.preferredWidth
    if width <= 0 or widest <= width then return end
    if text ~= original then
        label.text = text
        widest = label.preferredWidth
    end
    local ok = pcall(function()
        local wrapped = text
        -- The prefab has room for two lines. Choose the split that needs the least shrinking.
        for first, last in text:gmatch("()%s+()") do
            local left, right = text:sub(1, first - 1), text:sub(last)
            if left ~= "" and right ~= "" then
                label.text = left
                local leftWidth = label.preferredWidth
                label.text = right
                local lineWidth = math.max(leftWidth, label.preferredWidth)
                if lineWidth < widest then
                    wrapped, widest = left .. "\n" .. right, lineWidth
                end
            end
        end
        if widest > width then
            label.fontSize = math.max(1, math.floor(style[1] * width / widest))
        end
        label.horizontalOverflow = CS.UnityEngine.HorizontalWrapMode.Overflow
        label.text = wrapped
    end)
    if not ok then
        label.fontSize, label.horizontalOverflow, label.text = style[1], style[2], original
    end
end
