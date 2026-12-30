
        local title, simple = ...
        local rank = {_ResolveSeasonID = function() return 2 end}
        PBDataManager = {ResRankDataBin = {GetFirst_BySeasonID_Rank_Level = function() return {Rank = 1} end}}
        ResData = {EPvpRankType = {PVP_RANK_TYPE_KING = 100}}
        PVPSHOW_CONFIG = {ShowRoman = true}
        Localize = {GetString = function(key)
            return key == 'SimpleRankLevel1' and 'Star' or 'Supreme Star'
        end}
        assert(title(rank, 1, 3) == 'Supreme Star III')
        assert(simple(rank, 1, 3, true) == 'Star III')
        PVPSHOW_CONFIG.ShowRoman = false
        assert(simple(rank, 1, 3, false) == 'Supreme Star 3')
    