
        local bind = ...
        HeroCollect_MiscEnum = {RelationFilter_All = -1}
        PBDataManager = {ResRelationConfDataBin = {Get = function()
            return {RelationName = 'Three Kingdoms', CardCollection_Icon_Small = 'icon'}
        end}}
        local item = {
            lineupName = {fontSize = 36, preferredWidth = 158},
            SetLineupName = function(self, text) self.lineupName.text = text end,
            SetLineupIcon = function(self, icon) self.icon = icon end,
            SetTransparency = function(self, value) self.opacity = value end,
        }
        bind(item, {relationID = 1, selected = true})
        assert(item.lineupName.text == 'Three Kingdoms' and item.icon == 'icon')
        assert(item.lineupName.fontSize == 20)
        item.lineupName.preferredWidth = 200
        bind(item, {relationID = 1, selected = true})
        assert(item.lineupName.fontSize == 16)
        item.lineupName.preferredWidth = 158
        bind(item, {relationID = 1, selected = true})
        assert(item.lineupName.fontSize == 20)
    