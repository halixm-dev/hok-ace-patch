
        local create = ...
        local flag = true
        local runner = {}
        local callbacks = {}
        CS = nil
        CoroutineService = {
            GetRunner = function() return runner end,
            AddLateUpdate = function(_, callback) callbacks[#callbacks + 1] = callback end,
        }
        osgame_log = {cat = {}, error = function() end}
        local prefab = {vGetPath = function() return false end}
        create(prefab)
        assert(flag == true)
        CS = {UnityEngine = {TextRendering = {SetFlag = function(value) flag = value end}}}
        create(prefab)
        assert(flag == false)
        create(prefab)
        assert(#callbacks == 1)
        flag = true
        callbacks[1]()
        assert(flag == false)
        runner = {}
        create(prefab)
        assert(#callbacks == 2)
    