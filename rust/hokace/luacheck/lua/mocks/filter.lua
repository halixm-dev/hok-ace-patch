
        local descriptor = ...
        PBDataManager = {ResRelationConfDataBin = {Get = function() return {RelationName = 'Sunset'} end}}
        assert(descriptor({}, -1).className == 'General')
        assert(descriptor({}, 5).className == 'Sunset')
    