"""Verify the S2 hooks against package 10 of data 2.0.1.2 (requires Lupa's Lua 5.4).

Run with Python 3.12 and pass the path to the pristine package directory.
Use --emit-hooks to print the generated literal for tools/s2_lua.py.
Use --pc-native to compare the built Windows Lua rewriter against Python.
"""
from __future__ import annotations

import argparse
import sys
from pathlib import Path
from types import SimpleNamespace

from lupa.lua54 import LuaRuntime

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tools"), str(ROOT / "resources" / "runtime")]

import lua_edits
import s2_lua
from engine_hooks import install_btree_slot_map
from qts_relocate import read_raw
from wxq_patch.qtsvfs import QtsPackage

_METHODS = {
    s2_lua.CAMP_ITEM: ((5,),),
    s2_lua.CAMP_BAR: ((1, 0),),
    s2_lua.TOP_CAMP_ITEM: ((5,),),
    s2_lua.PREFAB: ((8,),),
    s2_lua.FILTER: ((2,),),
    s2_lua.RANK: ((32,), (34,)),
    s2_lua.ATLAS_EFFECT: ((6,),),
    s2_lua.ATLAS_HERO: ((5,),),
    s2_lua.ATLAS_EQUIPMENT: ((6,),),
    s2_lua.ATLAS_TALENT: ((5,),),
    s2_lua.LOBBY_BTN: ((6,),),
    s2_lua.LORD_LIST: ((1,),),
    s2_lua.MAIN_MENU: ((6,),),
    s2_lua.CAREER: ((63,),),
    s2_lua.CAREER_STAT: ((5,),),
    s2_lua.CAREER_RANK: ((8,), (26,)),
    s2_lua.PRIVILEGE: ((6,),),
    s2_lua.LORD_DETAIL: ((8,),),
    s2_lua.HERO_DETAIL: ((5,),),
    s2_lua.HERO_DETAIL_PAGE: ((9,),),
    s2_lua.ATLAS_TABS: ((15,),),
}

_LINE_RESET = """
local reset = rawget(_G, "HOKACE_LineBreakReset")
if reset == nil then
    local setter
    local runner
    local function resetFlag()
        if setter == nil then
            pcall(function() setter = CS.UnityEngine.TextRendering.SetFlag end)
        end
        if setter then pcall(setter, false) end
    end
    reset = function()
        resetFlag()
        pcall(function()
            local current = CoroutineService:GetRunner()
            if current ~= nil and current ~= runner then
                CoroutineService:AddLateUpdate(resetFlag)
                runner = current
            end
        end)
    end
    rawset(_G, "HOKACE_LineBreakReset", reset)
end
reset()
"""

_TOP_CAMP_ITEM = """
function(item)
    local label = item.lineupName
    -- The compact S2 Card tabs leave 160 layout units for the name and room beside it for the icon.
    label.fontSize = 20
    local width = label.preferredWidth
    if width > 160 then
        label.fontSize = math.max(1, math.floor(20 * 160 / width))
    end
end
"""

_LOBBY_BTN = """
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
"""

_ATLAS_WORD_WRAP = """
function(item)
    local label = item.name
    local original = label.text
    local defaults = rawget(_G, "HOKACE_AtlasNameDefaults")
    if defaults == nil then
        defaults = setmetatable({}, {__mode = "k"})
        rawset(_G, "HOKACE_AtlasNameDefaults", defaults)
    end
    local style = defaults[item]
    if style == nil then
        style = {label.fontSize, label.horizontalOverflow}
        defaults[item] = style
    end
    label.fontSize, label.horizontalOverflow = style[1], style[2]
    if not original:find("[A-Za-z]") or original:find("[<>]") then return end
    local width = label.rectTransform.rect.width
    local text = original:gsub("[\\r\\n]+", " ")
    local widest = label.preferredWidth
    if width <= 0 or widest <= width then return end
    if text ~= original then
        label.text = text
        widest = label.preferredWidth
    end
    local ok = pcall(function()
        local wrapped = text
        -- The prefab has room for two lines. Choose the split that needs the least shrinking.
        for first, last in text:gmatch("()%s+()") do
            local left, right = text:sub(1, first - 1), text:sub(last)
            if left ~= "" and right ~= "" then
                label.text = left
                local leftWidth = label.preferredWidth
                label.text = right
                local lineWidth = math.max(leftWidth, label.preferredWidth)
                if lineWidth < widest then
                    wrapped, widest = left .. "\\n" .. right, lineWidth
                end
            end
        end
        if widest > width then
            label.fontSize = math.max(1, math.floor(style[1] * width / widest))
        end
        label.horizontalOverflow = CS.UnityEngine.HorizontalWrapMode.Overflow
        label.text = wrapped
    end)
    if not ok then
        label.fontSize, label.horizontalOverflow, label.text = style[1], style[2], original
    end
end
"""


class _Reader:
    """Walk prototype boundaries and optionally translate test bytecode to stock opcodes."""

    def __init__(self, raw: bytes, opcode_delta: int = 0) -> None:
        self.raw = bytearray(raw)
        self.pos = 32  # the header plus the main closure's upvalue count
        self.opcode_delta = opcode_delta
        self.ranges: dict[tuple[int, ...], tuple[int, int, int, int]] = {}

    def _count(self) -> int:
        value = 0
        while True:
            digit = self.raw[self.pos]
            self.pos += 1
            value = (value << 7) | (digit & 127)
            if digit & 128:
                return value

    def _skip_string(self) -> None:
        length = self._count()
        self.pos += max(length - 1, 0)

    def _prototype(self, path: tuple[int, ...]) -> None:
        start = self.pos
        self._skip_string()
        self._count()
        self._count()
        self.pos += 3  # parameters, varargs, stack size
        instructions = self._count()
        for offset in range(self.pos, self.pos + instructions * 4, 4):
            opcode = self.raw[offset] & 127
            converted = opcode + self.opcode_delta
            assert 0 <= converted < 128
            self.raw[offset] = (self.raw[offset] & 128) | converted
        self.pos += instructions * 4
        for _ in range(self._count()):
            tag = self.raw[self.pos]
            self.pos += 1
            if tag in (3, 19):
                self.pos += 8
            elif tag in (4, 20):
                self._skip_string()
            else:
                assert tag in (0, 1, 17), tag
        upvalues = self._count()
        descriptors = self.pos
        self.pos += upvalues * 3
        for i in range(self._count()):
            self._prototype(path + (i,))
        lines = self._count()
        self.pos += lines
        for _ in range(self._count()):
            self._count()
            self._count()
        for _ in range(self._count()):
            self._skip_string()
            self._count()
            self._count()
        for _ in range(self._count()):
            self._skip_string()
        self.ranges[path] = (start, self.pos, upvalues, descriptors)

    def read(self) -> _Reader:
        self._prototype(())
        assert self.pos == len(self.raw)
        return self

    def method(self, path: tuple[int, ...]) -> bytes:
        start, end, upvalues, _ = self.ranges[path]
        return bytes(self.raw[:31] + bytes([upvalues]) + self.raw[start:end])


def _hooks(lua: LuaRuntime) -> dict[int, bytes]:
    derived = lua_edits.s2_hook_sources()
    sources = {
        s2_lua.CAMP_ITEM: derived[s2_lua.CAMP_ITEM],
        s2_lua.CAMP_BAR: """function(item)
            pcall(function() rawset(_G, "HOKACE_CampTabSpace", item.layout.space.x) end)
        end""",
        s2_lua.TOP_CAMP_ITEM: _TOP_CAMP_ITEM,
        s2_lua.PREFAB: "function()\n" + _LINE_RESET + "end",
        s2_lua.ATLAS_EFFECT: _ATLAS_WORD_WRAP,
        s2_lua.LOBBY_BTN: _LOBBY_BTN,
        s2_lua.LORD_LIST: derived[s2_lua.LORD_LIST],
        s2_lua.MAIN_MENU: derived[s2_lua.MAIN_MENU],
        s2_lua.CAREER: derived[s2_lua.CAREER],
        s2_lua.CAREER_STAT: derived[s2_lua.CAREER_STAT],
        s2_lua.PRIVILEGE: derived[s2_lua.PRIVILEGE],
        s2_lua.LORD_DETAIL: derived[s2_lua.LORD_DETAIL],
        s2_lua.HERO_DETAIL: derived[s2_lua.HERO_DETAIL],
        s2_lua.HERO_DETAIL_PAGE: derived[s2_lua.HERO_DETAIL_PAGE],
        s2_lua.ATLAS_TABS: derived[s2_lua.ATLAS_TABS],
    }
    dump = lua.eval(b"function(source) return string.dump(assert(load(source)), true) end")
    hooks = {}
    for asset, source in sources.items():
        chunk = dump(("return " + source).encode())
        reader = _Reader(chunk, opcode_delta=1).read()
        start, end, count, descriptors = reader.ranges[(0,)]
        assert count == 1 and reader.raw[descriptors:descriptors + 3] == b"\x00\x00\x00"
        # The bar's async method and the Career stat cell keep _ENV in their second upvalue; the rest use the first.
        reader.raw[descriptors + 1] = int(asset in (s2_lua.CAMP_BAR, s2_lua.CAREER_STAT))
        hooks[asset] = bytes(reader.raw[start:end])
    return hooks


def _emit_hooks(hooks: dict[int, bytes]) -> None:
    names = {
        s2_lua.CAMP_ITEM: "CAMP_ITEM",
        s2_lua.CAMP_BAR: "CAMP_BAR",
        s2_lua.TOP_CAMP_ITEM: "TOP_CAMP_ITEM",
        s2_lua.PREFAB: "PREFAB",
        s2_lua.ATLAS_EFFECT: "ATLAS_EFFECT",
        s2_lua.LOBBY_BTN: "LOBBY_BTN",
        s2_lua.LORD_LIST: "LORD_LIST",
        s2_lua.MAIN_MENU: "MAIN_MENU",
        s2_lua.CAREER: "CAREER",
        s2_lua.CAREER_STAT: "CAREER_STAT",
        s2_lua.PRIVILEGE: "PRIVILEGE",
        s2_lua.LORD_DETAIL: "LORD_DETAIL",
        s2_lua.HERO_DETAIL: "HERO_DETAIL",
        s2_lua.HERO_DETAIL_PAGE: "HERO_DETAIL_PAGE",
        s2_lua.ATLAS_TABS: "ATLAS_TABS",
    }
    print("_HOOKS = {")
    for asset, hook in hooks.items():
        print(f"    {names[asset]}: bytes.fromhex(")
        hex_bytes = hook.hex()
        for start in range(0, len(hex_bytes), 96):
            print(f'        "{hex_bytes[start:start + 96]}"')
        print("    ),")
    print("}")


def main() -> None:
    """Load and exercise the edited game methods with Lua 5.4."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path, nargs="?")
    parser.add_argument("--emit-hooks", action="store_true")
    parser.add_argument("--pc-native", action="store_true")
    args = parser.parse_args()
    lua = LuaRuntime(encoding=None)
    hooks = _hooks(lua)
    if args.emit_hooks:
        _emit_hooks(hooks)
        return
    if args.package is None:
        parser.error("pass the S2 package directory")
    assert hooks == s2_lua._HOOKS, "compiled hooks changed"
    install_btree_slot_map()
    package = QtsPackage(args.package)
    slots = package.build_slot_map()
    run = lua.eval(b"function(chunk) return assert(load(chunk, nil, 'b')) end")
    translations = {"通用": "General"}
    native = None
    if args.pc_native:
        from codec_backend import native_module

        backend = getattr(native_module(), "PcCatalogText", None)
        if backend is None:
            parser.error("--pc-native needs a built hok_codecs extension")
        native = backend(translations)
    for asset, paths in _METHODS.items():
        raw = read_raw(package, slots, asset)
        assert raw is not None
        new = lua_edits.rewrite_script(asset, raw, SimpleNamespace(unique=translations))
        assert new is not None and new != raw
        assert s2_lua.rewrite(asset, new, "General") is None
        assert s2_lua.rewrite(asset, raw + b"\0", "General") is None
        if native is not None:
            assert native.script(asset, raw) == new, f"{asset:016X}: Windows Lua differs"
            assert native.script(asset, new) is None
            assert native.script(asset, raw + b"\0") is None
            if asset == s2_lua.FILTER:
                assert backend({"通用": "Umum"}).script(asset, raw) == s2_lua.rewrite(asset, raw, "Umum")
                assert backend({}).script(asset, raw) is None
        converted = _Reader(new, opcode_delta=-1).read()
        run(bytes(converted.raw))  # Lua loads the whole chunk without executing game initialization.
        if asset in s2_lua.ATLAS_ITEMS:
            wrap = run(converted.method(paths[0] + (0,)))
            lua.execute(_ATLAS_MOCK, wrap)
            print(f"{asset:016X} passed")
            continue
        functions = [run(converted.method(path)) for path in paths]
        _exercise(lua, asset, functions)
        print(f"{asset:016X} passed")


def _exercise(lua: LuaRuntime, asset: int, functions: list) -> None:
    """Call the changed game functions with only the APIs their test paths reach."""
    lua.execute(_MOCKS[asset], *functions)


_ATLAS_MOCK = br"""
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
"""


_HERO_ROLE_MOCK = b"""
        local fit = ...
        local delays, timeouts = {}, {}
        local function vector(x, y, z) return {x = x, y = y, z = z} end
        CS = {
            UnityEngine = {
                Vector3 = vector,
                HorizontalWrapMode = {Overflow = 1},
                Debug = {LogWarning = function(message) error(message) end},
            },
            OSProto = {PVPRoundHUDOPType = {RHOPT_OPEN_HERO_DETAIL = 0}},
            Assets = {Scripts = {Framework = {UI = {UIUtility = {
                RecordRoundTLogByEnum = function() end,
            }}}}},
        }
        ScheduleService = {SetTimeout = function(_, callback, delay)
            timeouts[#timeouts + 1] = callback
            delays[#delays + 1] = delay
        end}
        StatsService = {
            BeginDeepSample = function() return 1 end,
            EndDeepSampleByIndex = function() end,
        }
        PrefabVisibleMask = {BusinessMask2 = 0}
        EventService = {SendEvent = function() end}
        LuaEventID = {OnHeroDetailPanelOpen = 1}
        HeroDetailInfoRepaintFlag = {
            CardItem = 1, Level = 2, HpMp = 3, PosAndTypeTag = 4, Props = 5, HeroSkill = 6,
            Affix = 7, Equips = 8, LeftNum = 9, BtnGroup = 10, DivideLine = 11,
        }
        CSVector2 = vector
        local split = {rect = {xMin = -1}, position = 114}
        function split:TransformPoint(point)
            return vector(self.position + point.x, point.y, point.z)
        end
        local label = setmetatable({text = 'Marksman', fontSize = 30, resizeTextForBestFit = false,
                                    resizeTextMaxSize = 0, horizontalOverflow = 0}, {
            __index = function(value, key)
                if key == 'preferredWidth' then return #value.text * value.fontSize * 0.5 end
                if key == 'GetInstanceID' then return function() return 7 end end
            end,
        })
        local labelTf = {rect = {xMin = 0}, position = 20}
        label.rectTransform = labelTf
        function labelTf:TransformPoint(point)
            return vector(self.position + point.x, point.y, point.z)
        end
        function labelTf:InverseTransformPoint(point)
            return vector(point.x - self.position, point.y, point.z)
        end
        local itemTf = {
            rect = {width = 160}, pivot = {x = 0.5, y = 0.5},
            anchoredPosition = {x = 60, y = 0},
            GetInstanceID = function() return 9 end,
        }
        labelTf.parent = {parent = itemTf}
        function ForceRebuildLayoutImmediate()
            itemTf.rect.width = 40 + label.preferredWidth
            labelTf.position = itemTf.anchoredPosition.x - itemTf.pivot.x * itemTf.rect.width + 40
        end
        local row = {Find = function(_, path)
            if path == 'PropSplit' then return split end
        end}
        local clickProps = {transform = row, onClick = {}}
        local item = {tagTxt1 = label, _rootTf = itemTf}
        local panel = {
            visible = true,
            ShowData = {
                IsShowDataReady = true,
                SetBasicData = function() return true end,
                GetAnchor = function() return 0 end,
                HasPreviewCard = function() return true end,
                IsRefresh = true,
                IsPreload = true,
                SetComplexData = function() end,
                ForHover = false,
                HeroCfgID = 0,
            },
            _rootTf = {
                SmartSetAnchor = function() end,
                Find = function(_, path)
                    if path == 'InfoRoot/Content/OtherContent/ClickProps' then return row end
                end,
            },
            clickProps = clickProps,
            uiHeroTypeAndPosTipItemChild = item,
            Available = function() return true end,
            CloseExtraEffectTipsIfActorChanged = function() end,
            RefreshBG = function() end,
            PlayFadeIn = function() end,
            SetVisible = function() end,
            StartUpdate = function() end,
            AddDataBinding = function() end,
            RefreshAll = function() end,
            TryAutoOpenExtraEffectTips = function() end,
        }
        local flags = {with = function() return false end}
        fit(panel, flags)
        -- The item starts centred at 60 with width 160, so its left edge is -20 and
        -- the label starts at -20 + 40 = 20. That leaves 113 - 20 - 8 = 85 for 8 letters
        -- at 30 * 0.5 = 120, and shrinking keeps the label at the pinned left edge.
        assert(itemTf.pivot.x == 0 and itemTf.anchoredPosition.x == -20,
               itemTf.pivot.x .. ',' .. itemTf.anchoredPosition.x)
        assert(label.fontSize == math.floor(30 * 85 / 120), label.fontSize)
        assert(label.resizeTextForBestFit == false and label.horizontalOverflow == 1)
        assert(#timeouts == 2 and delays[1] == 0 and delays[2] == 0.5)
        fit(panel, flags)
        assert(label.fontSize == 21, 'repeated pass shrank the role further: ' .. label.fontSize)
        assert(#timeouts == 2, 'pending refit should coalesce timers')
        label.text = 'Mage'
        fit(panel, flags)
        -- Mage at 30 is 60 wide; its centred prefab box is 100 wide (left 10) and leaves
        -- 113 - (10 + 40) - 8 = 55, so it takes 27 rather than staying centred and overflowing.
        assert(label.fontSize == math.floor(30 * 55 / 60), label.fontSize)
        assert(itemTf.pivot.x == 0 and itemTf.anchoredPosition.x == 10,
               itemTf.pivot.x .. ',' .. itemTf.anchoredPosition.x)
        label.text = 'Marksman'
        fit(panel, flags)
        assert(label.fontSize == 21, label.fontSize)
        assert(itemTf.pivot.x == 0 and itemTf.anchoredPosition.x == -20)
        timeouts[2]()
        fit(panel, flags)
        assert(label.fontSize == 21, label.fontSize)
        assert(#timeouts == 4 and #delays == 4, #timeouts)
    """

_MOCKS = {
    s2_lua.HERO_DETAIL: _HERO_ROLE_MOCK,
    s2_lua.HERO_DETAIL_PAGE: _HERO_ROLE_MOCK,
    s2_lua.CAREER_RANK: b"""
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
    """,
    s2_lua.CAMP_ITEM: b"""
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
    """,
    s2_lua.CAMP_BAR: b"""
        local populate = ...
        local viewData = {{}, {}}
        local populated
        local bar = {
            layout = {},
            list = {GetWidth = function() return 412 end},
            campTabList = {UpdateListView = function() assert(HOKACE_CampTabSpace == 22) end},
            campTabListTimiList = {
                SetData = function(_, data) assert(data == viewData); populated = true end,
                SetSelectIndex = function(_, index) assert(index == 2) end,
            },
            Await = function(_, frames) assert(frames == 1) end,
            ConvertRelationToIndex = function() return 2 end,
        }
        CSVector2 = function(x, y) return {x = x, y = y} end
        CoroutineService = {WaitFramesForPromise = function(_, frames) return frames end}
        debug.setupvalue(populate, 1, bar)
        debug.setupvalue(populate, 2, _ENV)
        debug.setupvalue(populate, 3, viewData)
        populate()
        assert(populated and bar.layout.space.x == 22)
    """,
    s2_lua.PREFAB: b"""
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
    """,
    s2_lua.TOP_CAMP_ITEM: b"""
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
    """,
    s2_lua.FILTER: b"""
        local descriptor = ...
        PBDataManager = {ResRelationConfDataBin = {Get = function() return {RelationName = 'Sunset'} end}}
        assert(descriptor({}, -1).className == 'General')
        assert(descriptor({}, 5).className == 'Sunset')
    """,
    s2_lua.RANK: b"""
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
    """,
    s2_lua.LOBBY_BTN: b"""
        local setData = ...
        CS = {UnityEngine = {HorizontalWrapMode = {Overflow = 1}, Debug = {LogWarning = function(m) error(m) end}}}
        string.isNullOrEmpty = function(v) return v == nil or v == '' end
        local function item(id)
            local label = setmetatable({fontSize = 20, resizeTextForBestFit = true, resizeTextMaxSize = 33,
                                        horizontalOverflow = 0}, {
                __index = function(t, k)
                    if k == 'preferredWidth' then return #t.text * t.fontSize * 0.5 end
                    if k == 'GetInstanceID' then return function() return id end end
                end,
            })
            return {
                name = label, _rootTf = {rect = {width = 136}},
                ForceStopFly = function() end, GetSourceData = function() return nil end,
                SetIcon = function() end, SetName = function(self, text) self.name.text = text end,
                RedDotCallBack = function() end, RefreshLevel = function() end,
            }
        end
        local names = {'Challenge', 'Chessplayer', 'Card', 'Lineup'}
        local items = {}
        for i, name in ipairs(names) do
            items[i] = item(i)
            setData(items[i], {entryJumpCfg = {Name = name, Sort = i, RedName = ''}})
        end
        -- Challenge + Chessplayer is the widest pair: (9 + 11) / 2 * 33 * 0.5 = 165 against 144 of room.
        for i, it in ipairs(items) do
            assert(it.name.text == names[i], it.name.text)
            assert(it.name.fontSize == 28, it.name.fontSize)
            assert(it.name.resizeTextForBestFit == false and it.name.horizontalOverflow == 1)
        end
        setData(items[2], {entryJumpCfg = {Name = 'Chessplayer', Sort = 2, RedName = ''}})
        assert(items[2].name.fontSize == 28 and items[2].name.text == 'Chessplayer')
    """,
    s2_lua.LORD_LIST: b"""
        local setType = ...
        local warnings, timeouts, shown = 0, {}, nil
        CS = {UnityEngine = {Debug = {LogWarning = function() warnings = warnings + 1 end}}}
        super = {SetInterfaceType = function(page, kind) page.kind = kind end}
        UILordListClassInterfaceType = {ChessPlayer = 1, TotalLegendPoint = 2}
        UIUtility = {SetActive = function(_, target, value) shown = value end}
        ScheduleService = {SetTimeout = function(_, fn, delay) timeouts[#timeouts + 1] = delay end}
        local page = {btn_Click = {}, Available = function() return true end}
        setType(page, 1)
        assert(page.kind == 1 and shown == true)
        assert(warnings == 1 and #timeouts == 2 and timeouts[1] == 0 and timeouts[2] == 0.5)
        setType(page, 2)
        assert(page.kind == 2 and shown == false and rawget(_G, 'HOKACE_LordHeader') ~= nil)
    """,
    s2_lua.MAIN_MENU: b"""
        local setData = ...
        assert(debug.getupvalue(setData, 2) == 'perRowShowCnt')
        debug.setupvalue(setData, 2, 4)
        CS = {UnityEngine = {HorizontalWrapMode = {Overflow = 1}, Debug = {LogWarning = function(m) error(m) end}}}
        string.isNullOrEmpty = function(v) return v == nil or v == '' end
        CommonUtility = {NotNull = function(_, v) return v ~= nil end}
        LobbyData = {GetLobbyEntryNodeNameSuffix = function() return '' end}
        UILobbyMenuLittleItemClassLineStatus = {Moderate = 0, Left = 1, Right = 2}
        local function item(id)
            local label = setmetatable({fontSize = 20, resizeTextForBestFit = true, resizeTextMaxSize = 40,
                                        horizontalOverflow = 0}, {
                __index = function(t, k)
                    if k == 'preferredWidth' then return #t.text * t.fontSize * 0.5 end
                    if k == 'GetInstanceID' then return function() return id end end
                end,
            })
            return {
                content = label, _rootTf = {rect = {width = 195}}, _rootGo = {},
                UnregisterRedDot = function() end, RedDotCallBack = function() end,
                SetEmptyStatus = function() end, SetShowLine = function() end, SetIcon = function() end,
                SetContent = function(self, text) self.content.text = text end, SetLineStatus = function() end,
            }
        end
        local names = {'Custom', 'Achievement', 'Collection Hall', 'Mail'}
        local items = {}
        for i, name in ipairs(names) do
            items[i] = item(i)
            setData(items[i], {cfg = {Name = name, IconPath = '', RedName = ''}}, i, false)
        end
        local filler = item(9)
        setData(filler, {empty = true}, 5, false)
        assert(filler.content.text == nil and filler.content.resizeTextForBestFit == true)
        -- Collection Hall is widest: 15 * 40 * 0.5 = 300 against 183 of room.
        local size = math.floor(40 * 183 / 300)
        for i, it in ipairs(items) do
            assert(it.content.text == names[i], it.content.text)
            assert(it.content.fontSize == size, it.content.fontSize)
            assert(it.content.resizeTextForBestFit == false and it.content.horizontalOverflow == 1)
        end
    """,
    s2_lua.CAREER: b"""
        local setTabs = ...
        local timeouts = {}
        local function vector(x, y) return {x = x, y = y} end
        CS = {
            Timi = {TimiMenuOption = function(name, key) return {name = name, key = key} end},
            UnityEngine = {
                UI = {Text = 'Text', HorizontalLayoutGroup = 'Layout'},
                RectTransform = {Axis = {Horizontal = 0}},
                HorizontalWrapMode = {Overflow = 1},
            },
        }
        typeof = function(t) return t end
        CSVector2 = vector
        Localize = {GetString = function(key) return key end}
        CAREER_TAB = {OVERVIEW = 1, SEASON = 2, CHAMPIONSHIP = 3, KING = 4}
        CareerData = {IsMyHamePage = function() return true end}
        PBDataManager = {ResRankReachChallengeCfg = {Get = function() return {} end}}
        GameSeasonData = {GetCurSeasonID = function() return 1 end}
        SystemUnlockData = {CheckUnLockState = function() return true end}
        ResData = {RES_SYSTEM_TYPE = {UNLOCK_RANKREACH_CHALLENGE = 1}}
        CommonUtility = {NotNull = function(_, v) return v ~= nil end}
        ScheduleService = {SetTimeout = function(_, f, delay) timeouts[#timeouts + 1] = delay end}
        local function rect()
            return {anchorMin = vector(0, 0), anchorMax = vector(1, 1), anchoredPosition = vector(9, 3),
                    pivot = vector(0.5, 0.5), SetSizeWithCurrentAnchors = function(self, _, w) self.width = w end}
        end
        local layout = {enabled = true}
        local list = rect()
        list.parent = rect()
        list.GetComponent = function() return layout end
        local items, labels = {}, {}
        for i, name in ipairs({'Overview', 'Record', 'King of Kings'}) do
            local item = rect()
            item.gameObject = {activeSelf = true}
            item.labels = {}
            for _, path in ipairs({'Group/Select/Txt_Select', 'Group/UnSelect/Txt_UnSelect'}) do
                local label = setmetatable({text = name, fontSize = 30, resizeTextForBestFit = true}, {
                    __index = function(t, k)
                        if k == 'preferredWidth' then return #t.text * t.fontSize * 0.5 end
                    end,
                })
                item.labels[path] = {GetComponent = function() return label end}
                labels[#labels + 1] = label
            end
            item.Find = function(self, path) return self.labels[path] end
            items[i] = item
        end
        list.childCount = #items
        list.GetChild = function(_, i) return items[i + 1] end
        local page = {
            tabList01 = {transform = list, SetOptions = function(self, options) self.options = options end},
            Available = function() return true end,
            CheckMyChampionCanOpen = function() return false end,
            UnRegisterCareerBusinessCardRedDot = function(self) self.unregistered = true end,
            RegisterCareerForRedDot = function() end,
            RegisterCareerKingRedDot = function() end,
        }
        setTabs(page)
        assert(#page.tabList01.options == 3 and page.unregistered and layout.enabled == false)
        assert(list.parent.width == 756 and #timeouts == 1 and timeouts[1] == 0)
        -- King of Kings is widest: 13 * 40 * 0.5 = 260 against 216 of room.
        for _, label in ipairs(labels) do
            assert(label.fontSize == math.floor(40 * 216 / 260), label.fontSize)
            assert(label.resizeTextForBestFit == false and label.horizontalOverflow == 1)
        end
        assert(items[1].anchoredPosition.x == -252 and items[3].anchoredPosition.x == 252)
    """,
    s2_lua.CAREER_STAT: b"""
        local setData = ...
        assert(debug.getupvalue(setData, 1) == 'ShowNameToItemType')
        assert(debug.getupvalue(setData, 2) == '_ENV')
        debug.setupvalue(setData, 1, {Days = 1})
        debug.setupvalue(setData, 2, _ENV)
        local timeouts = {}
        CS = {UnityEngine = {
            UI = {Text = 'Text'}, RectTransform = {Axis = {Horizontal = 0}},
            TextAnchor = {MiddleCenter = 4}, HorizontalWrapMode = {Overflow = 1}, VerticalWrapMode = {Overflow = 1},
        }}
        typeof = function(t) return t end
        CSVector2 = function(x, y) return {x = x, y = y} end
        CommonUtility = {NotNull = function(_, v) return v ~= nil end}
        ScheduleService = {SetTimeout = function(_, f, delay) timeouts[#timeouts + 1] = delay end}
        local value = setmetatable({fontSize = 30, name = 'Txt_Num'}, {
            __index = function(t, k)
                if k == 'preferredWidth' then return #t.text * t.fontSize * 0.3 end
            end,
        })
        local unit = {text = 'Days', enabled = true}
        local valueTf = {GetComponent = function() return value end,
                         SetSizeWithCurrentAnchors = function(self, _, w) self.width = w end}
        value.rectTransform = {parent = {name = 'Btn_CarrerDetail'}}
        local button = {Find = function(_, path)
            if path == 'Txt_Num' then return valueTf end
            if path == 'Group/Txt_Title' then return {GetComponent = function() return unit end} end
        end}
        local cell = {
            _rootTf = {
                Find = function(_, path) return path == 'Btn_CarrerDetail' and button or nil end,
                parent = {GetComponentsInChildren = function() return {[0] = value, Length = 1} end},
            },
            Available = function() return true end,
            SetTxt_Num = function(self, text) value.text = text end,
            SetLine = function() end,
            SetType = function(self, kind) self.kind = kind end,
        }
        setData(cell, {ShowName = 'Days', value = 65}, 1, false)
        assert(cell.kind == 1 and valueTf.width == 172 and unit.enabled == false)
        assert(value.text == '<color=#FFFFFF00>00 </color>65 Days', value.text)
        assert(value.fontSize == math.floor(27 * 212 / (#value.text * 27 * 0.3)), value.fontSize)
        assert(#timeouts == 2 and timeouts[1] == 0 and timeouts[2] == 0.5)
    """,
    s2_lua.PRIVILEGE: b"""
        local refresh = ...
        local timeouts = {}
        local function vector(x, y, z) return {x = x, y = y, z = z} end
        CS = {UnityEngine = {Vector3 = vector, UI = {Text = 'Text'}, Graphic = 'Graphic'}}
        CS.UnityEngine.UI.Graphic = 'Graphic'
        typeof = function(t) return t end
        CSVector2 = vector
        OSProto = {EAcntType = {ACNT_TYPE_QQ = 1, ACNT_TYPE_WX = 2}}
        UIPrivilegeInvitationItemClassPlatformType = {QQ = 1, WeiXin = 2}
        InternetCafePrivilegesService = {getCollegeStatus = function() return false end}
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
    """,
    s2_lua.LORD_DETAIL: b"""
        local switch = ...
        local timeouts, calls = {}, {}
        local function vector(x, y, z) return {x = x, y = y, z = z} end
        CS = {UnityEngine = {
            UI = {Text = 'Text', HorizontalLayoutGroup = 'Layout'},
            RectTransform = {Axis = {Horizontal = 0, Vertical = 1}},
            HorizontalWrapMode = {Overflow = 1}, TextAnchor = {MiddleCenter = 4},
            Debug = {LogWarning = function(m) error(m) end},
        }}
        typeof = function(t) return t end
        CSVector2 = vector
        CommonUtility = {NotNull = function(_, v) return v ~= nil end}
        UIUtility = {ForceRebuildLayoutImmediate = function() end}
        ScheduleService = {SetTimeout = function(_, f, delay) timeouts[#timeouts + 1] = delay end}
        UILordOverviewInfoItemClassOperationType = {Overview = 1, Strategy = 2, GrowUp = 3}
        UILordOverviewInfoItemClassOverviewType = {SkinDefault = 1}
        UILordOverviewInfoItemClassTimeType = {None = 0}
        local function label(text)
            local tf = {anchoredPosition = vector(0, 0),
                        SetSizeWithCurrentAnchors = function(self, axis, w) self[axis] = w end}
            local l = setmetatable({text = text, fontSize = 30, rectTransform = tf,
                                    gameObject = {activeInHierarchy = true}}, {
                __index = function(t, k)
                    if k == 'preferredWidth' then return #t.text * t.fontSize * 0.5 end
                end,
            })
            tf.GetComponent = function() return l end
            return l
        end
        local function node(children)
            local n = {anchoredPosition = vector(0, 0), children = children or {}}
            n.Find = function(self, path) return self.children[path] end
            n.SetSizeWithCurrentAnchors = function(self, axis, w) self.width = w end
            return n
        end
        local names = {label('Overview'), label('Skill'), label('Combat Power')}
        local operation = node({
            Btn_Overview = node({OverviewTxt = names[1].rectTransform}),
            Btn_Strategy = node({StrategyTxt = names[2].rectTransform}),
            Btn_GrowUp = node({GrowUpTxt = names[3].rectTransform}),
            Line_Operation01 = node(), Line_Operation02 = node(),
        })
        operation.rect = {width = 300}
        local title, skin = label('Yixing'), label('Classic Skin')
        local group = node({Txt_Name = title.rectTransform, Txt_SKinName = skin.rectTransform})
        local layout = {spacing = 0}
        group.GetComponent = function() return layout end
        local item = {
            _rootTf = node({Operation = operation, ['Name/NameGroup'] = group}),
            Available = function() return true end,
            SetOperationType = function() end, SetOverviewType = function() end,
            SetTimeType = function() end, _RemoveTimer = function() end,
            _RefreshOverviewSubState = function() end,
            _RefreshLayout = function() calls[#calls + 1] = 'layout' end,
        }
        switch(item, 1)
        assert(item._currentOpType == 1 and calls[1] == 'layout' and #timeouts == 2)
        -- 25 letters at 30 * 0.5 against 300 - 66 of room: every tab takes the shared smaller size.
        local size = math.floor(30 * 234 / (25 * 15))
        for _, name in ipairs(names) do assert(name.fontSize == size, name.fontSize) end
        local x = operation.children.Line_Operation01.anchoredPosition.x
        assert(x > -150 and x < operation.children.Line_Operation02.anchoredPosition.x)
        assert(layout.spacing == 10 and skin.resizeTextForBestFit == false)
    """,
    s2_lua.ATLAS_TABS: b"""
        local initMain = ...
        local timeouts, setOptions, single = {}, nil, false
        local function vector(x, y) return {x = x, y = y} end
        CS = {
            Timi = {TimiMenuOption = function(name, key) return {name = name, key = key} end},
            UnityEngine = {
                UI = {Text = 'Text', HorizontalLayoutGroup = 'Layout'},
                RectTransform = {Axis = {Horizontal = 0}},
                HorizontalWrapMode = {Overflow = 1},
                TextAnchor = {MiddleCenter = 4},
            },
        }
        typeof = function(t) return t end
        CSVector2 = vector
        Localize = {GetString = function(key) return key end}
        CommonUtility = {NotNull = function(_, v) return v ~= nil end}
        ScheduleService = {SetTimeout = function(_, f, delay) timeouts[#timeouts + 1] = delay end}
        local function rect()
            return {
                anchorMin = vector(0.5, 0), anchorMax = vector(0.5, 0),
                anchoredPosition = vector(0, 0), pivot = vector(0.5, 0.5),
                SetSizeWithCurrentAnchors = function(self, _, w) self.width = w end,
            }
        end
        local layout = {enabled = true}
        local menu = rect()
        menu.parent = rect()
        menu.GetComponent = function() return layout end
        local items, labels = {}, {}
        for i, name in ipairs({'ACE Tournament', 'Diamond Frenzy'}) do
            local item = rect()
            item.gameObject = {activeSelf = true}
            item.labels = {}
            for _, path in ipairs({'Select/Txt_Select', 'UnSelect'}) do
                local label = setmetatable({text = name, fontSize = 30, resizeTextForBestFit = true}, {
                    __index = function(t, k)
                        if k == 'preferredWidth' then return #t.text * t.fontSize * 0.5 end
                    end,
                })
                item.labels[path] = {GetComponent = function() return label end}
                labels[#labels + 1] = label
            end
            item.Find = function(self, path) return self.labels[path] end
            items[i] = item
        end
        menu.childCount = #items
        menu.GetChild = function(_, i) return items[i + 1] end
        local page = {
            _menuTreeItems = {{Title = 'ACE Tournament'}, {Title = 'Diamond Frenzy'}},
            mainMenu = {transform = menu, SetOptions = function(_, opts) setOptions = opts end},
            submenuListTimiList = {SetSingleSelectMode = function() single = true end},
            Available = function() return true end,
        }
        initMain(page)
        assert(setOptions ~= nil and single == true and layout.enabled == false)
        assert(menu.parent.width == 688 and menu.width == 688, menu.width)
        assert(menu.anchoredPosition.x == 344, menu.anchoredPosition.x)
        for _, label in ipairs(labels) do
            assert(label.fontSize == 38, label.fontSize)
            assert(label.resizeTextForBestFit == false and label.horizontalOverflow == 1)
            assert(label.alignment == CS.UnityEngine.TextAnchor.MiddleCenter, label.alignment)
        end
        assert(items[1].width == 344 and items[2].width == 344)
        assert(items[1].anchoredPosition.x == -172 and items[2].anchoredPosition.x == 172)
        assert(#timeouts == 1 and timeouts[1] == 0)
    """,
}


if __name__ == "__main__":
    main()
