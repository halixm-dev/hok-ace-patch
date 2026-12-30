
function(item)
    local label = item.lineupName
    -- The compact S2 Card tabs leave 160 layout units for the name and room beside it for the icon.
    label.fontSize = 20
    local width = label.preferredWidth
    if width > 160 then
        label.fontSize = math.max(1, math.floor(20 * 160 / width))
    end
end
