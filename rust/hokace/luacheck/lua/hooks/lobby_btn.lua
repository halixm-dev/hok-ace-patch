
function(item)
    -- The lobby's bottom-right buttons (Challenge, Chessplayer, Card, Lineup) set their names to best
    -- fit, so "Chessplayer" shrank. Every bound button shares the size the tightest neighbouring pair
    -- leaves room for. S2 lets the labels use 8 units of the space between cells.
    local state = rawget(_G, "HOKACE_LobbyBtnFit")
    if state == nil then
        state = {sizes = {}, items = setmetatable({}, {__mode = "k"})}
        rawset(_G, "HOKACE_LobbyBtnFit", state)
    end
    state.items[item] = true
    local entries = {}
    for other in pairs(state.items) do
        local cfg = other.cfg
        if cfg and other.name ~= nil and type(cfg.Name) == "string" and cfg.Name ~= "" then
            entries[#entries + 1] = cfg
        end
    end
    table.sort(entries, function(a, b) return (tonumber(a.Sort) or 0) < (tonumber(b.Sort) or 0) end)
    local function cellWidth(other)
        for _, get in ipairs({
            function() return other._rootTf.rect.width end,
            function() return other.name.rectTransform.rect.width end,
        }) do
            local ok, width = pcall(get)
            if ok and type(width) == "number" and width > 0 then return width end
        end
        return 0
    end
    for other in pairs(state.items) do
        local label = other.name
        local own = label ~= nil and label.text or nil
        if other.cfg and own ~= nil then
            local ok, err = pcall(function()
                local id = label:GetInstanceID()
                local size = state.sizes[id]
                if size == nil then
                    size = label.resizeTextForBestFit and label.resizeTextMaxSize or label.fontSize
                    state.sizes[id] = size
                end
                label.resizeTextForBestFit = false
                label.horizontalOverflow = CS.UnityEngine.HorizontalWrapMode.Overflow
                label.fontSize = size
                local widths = {}
                for _, cfg in ipairs(entries) do
                    label.text = cfg.Name
                    widths[#widths + 1] = label.preferredWidth
                end
                local cell = cellWidth(other)
                local room = cell > 0 and cell + 8 or 0
                local scale = 1
                for i = 1, #widths - 1 do
                    local need = (widths[i] + widths[i + 1]) / 2
                    if room > 0 and need > room then
                        scale = math.min(scale, room / need)
                    end
                end
                label.fontSize = math.max(math.floor(size * scale), 16)
            end)
            pcall(function() label.text = own end)
            if not ok then
                pcall(function() CS.UnityEngine.Debug.LogWarning("HOKACE lobby button fit: " .. tostring(err)) end)
            end
        end
    end
end
