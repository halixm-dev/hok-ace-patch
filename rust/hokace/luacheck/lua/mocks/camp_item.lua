
        local setData = ...
        local configs = {
            {RelationName = 'Three Kingdoms', CardCollection_Icon_Small = '1'},
            {RelationName = 'Sunset', CardCollection_Icon_Small = '2'},
        }
        Localize = {GetString = function() return 'All' end}
        PBDataManager = {ResRelationConfDataBin = {Get = function(id) return configs[id] end}}
        HeroCollectData = {
            GetSeasonId = function() return 1 end,
            GetTgtSeasonRelationArray = function() return {1, 2} end,
        }
        HOKACE_CampTabSpace = 20
        local function item(id)
            local label = setmetatable({fontSize = 28}, {
                __index = function(t, k)
                    if k == 'preferredWidth' then return #t.text * t.fontSize * 0.6 end
                    if k == 'GetInstanceID' then return function() return id end end
                end,
            })
            return {
                name = label,
                teamImage = {rectTransform = {rect = {width = 64}}},
                SetName = function(self, text) self.name.text = text end,
                SetSelect = function(self, selected) self.selected = selected end,
                SetTeamImage = function(self, icon) self.icon = icon end,
            }
        end
        for id, config in ipairs(configs) do
            local tab = item(id)
            for _ = 1, 2 do
                setData(tab, {curRelationId = id, selectRelationId = 1})
                assert(tab.name.text == config.RelationName and tab.icon == config.CardCollection_Icon_Small)
                assert(tab.selected == (id == 1))
                assert(tab.name.fontSize == math.floor((195 + 20 - 64 + 16) / (14 * 0.6)))
            end
        end
    