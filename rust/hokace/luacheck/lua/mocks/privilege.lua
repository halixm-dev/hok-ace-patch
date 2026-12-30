
        local refresh = ...
        local timeouts = {}
        local function vector(x, y, z) return {x = x, y = y, z = z} end
        CS = {UnityEngine = {Vector3 = vector, UI = {Text = 'Text'}, Graphic = 'Graphic'}}
        CS.UnityEngine.UI.Graphic = 'Graphic'
        typeof = function(t) return t end
        CSVector2 = vector
        OSProto = {EAcntType = {ACNT_TYPE_QQ = 1, ACNT_TYPE_WX = 2}}
        UIPrivilegeInvitationItemClassPlatformType = {QQ = 1, WeiXin = 2}
        UICommonPrivilegeInvitationPopClassPrivilegeType = {QQ = 1, WeiXin = 2}
        InternetCafePrivilegesService = {
            getCollegeStatus = function() return false end,
            isNetBarUse = function() return false end,
        }
        CommonUtility = {NotNull = function(_, v) return v ~= nil end}
        ScheduleService = {SetTimeout = function(_, f, delay) timeouts[#timeouts + 1] = delay end}
        local graphic = {raycastTarget = false}
        local icon = {rect = {xMax = 20}, anchoredPosition = vector(-80, 0),
                      GetComponent = function() return graphic end}
        icon.TransformPoint = function(self, p) return vector(p.x + self.anchoredPosition.x, 0, 0) end
        local title = {rect = {center = {x = 0}}, GetComponent = function() return {preferredWidth = 100} end,
                       TransformPoint = function(_, p) return p end}
        local group = {Find = function(_, path) return ({qqIcon = icon, textTitle = title})[path] end,
                       InverseTransformPoint = function(_, p) return p end}
        local item = {
            channelType = 1, gameCenterLaunchType = 1, platformTypeRect1 = group,
            Available = function() return true end,
            SetPlatformType = function(self, kind) self.kind = kind end,
            SetTransparency = function() end, SetInternetCafePrivilege = function() end,
            SetUniversityPrivilege = function() end,
        }
        refresh(item)
        -- The title starts at -50 and the icon ends at -60: keep a 12-unit gap.
        assert(item.kind == 1 and icon.anchoredPosition.x == -82, icon.anchoredPosition.x)
        assert(graphic.raycastTarget == true and #timeouts == 1 and timeouts[1] == 0)
    