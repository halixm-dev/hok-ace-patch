
    local wrap = ...
    CS = {UnityEngine = {HorizontalWrapMode = {Overflow = 1}}}
    local label = setmetatable({
        rectTransform = {rect = {width = 12}}, horizontalOverflow = 0,
        fontSize = 30, text = 'Support Tactics',
    }, {
        __index = function(t, key)
            if key == 'preferredWidth' then return #t.text end
        end,
    })
    local item = {name = label}
    wrap(item)
    assert(label.text == 'Support\nTactics' and label.horizontalOverflow == 1)
    label.text = 'Damaged Ancient Coin'
    label.rectTransform.rect.width = 11
    wrap(item)
    assert(label.text == 'Damaged\nAncient Coin' and label.fontSize == 27)
    label.text = 'Damaged Ancient\nCoin'
    wrap(item)
    assert(label.text == 'Damaged\nAncient Coin')
    label.text = 'Ancient Coin'
    label.rectTransform.rect.width = 12
    wrap(item)
    assert(label.text == 'Ancient Coin' and label.fontSize == 30 and label.horizontalOverflow == 0)
