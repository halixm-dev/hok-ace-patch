
        local peak, profit = ...
        ResData = {COM_GAME_TYPE = {OSGT = 1, OSH_RANK = 2}}
        GameSeasonData = {GetCurSeasonID = function() return 2 end}
        GameCenterData = {GetGameTypeName = function() return 'Peak Tournament' end}
        OSGTRankData = {
            vGetRankAndLevelByScore = function() return 1, 1 end,
            vGetRankConf = function() return {RankIcon = 'peak'} end,
        }
        OSHRankData = {
            GetRankConf = function() return {SmallRankIcon = 'profit'} end,
            FormatElo = function(_, score) return tostring(score) end,
        }
        RankDataManage = {GetMyRank = function()
            return {Rank = 1, Level = 1, Elo = -2586}
        end}
        UIUtility = {UniformNumberByArea = function(_, score) return score end}
        Localize = {GetString = function(key)
            assert(key == 'OSHRankLevelTotal')
            return 'Total profit'
        end}
        local item = {
            GetOsgtScore = function() return 0 end,
            IsMyOverView = function() return true end,
            GetCurUid = function() return 1 end,
        }
        local icon, label = peak(item)
        assert(label == 'Peak Tournament 0', label)
        icon, label = profit(item)
        assert(label == 'Total profit -2586', label)
    