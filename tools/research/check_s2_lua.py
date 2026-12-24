"""Verify the S2 hooks against package 10 of data 2.0.1.2 (requires Lupa's Lua 5.4).

Run with Python 3.12 and pass either a pristine package-10 directory (extracted via
`check_s2_lua --dump-scripts`) or a directory of pre-extracted `<HEX>.luac` files
(`--scripts-dir`).
Use --emit-hooks to compile the hooks via Lupa, verify them against
`rust/hokace/core/data/extra_text.json`, and print JSON entries matching its format.
Use --write-extra-text to update `rust/hokace/core/data/extra_text.json` in place.
"""
from __future__ import annotations

import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import tempfile

from lupa.lua54 import LuaRuntime

ROOT = Path(__file__).resolve().parents[2]
EXTRA_TEXT_PATH = ROOT / "rust" / "hokace" / "core" / "data" / "extra_text.json"

_SIGNATURE = b"\x1bLua"

FILTER = 0x9BD30F0DF58B1FBF
RANK = 0x6CB505C6553141B4
CAMP_ITEM = 0xA7D00B2D657BB71F
CAMP_BAR = 0x678810D31DBD5621
TOP_CAMP_ITEM = 0x32C37B66D3307774
PREFAB = 0x3482BF89614B5ABB
ATLAS_EFFECT = 0xCC7AD272A50A9960
ATLAS_HERO = 0x6B99C795FDFFE9A7
ATLAS_EQUIPMENT = 0xA700A9BD1290CE8F
ATLAS_TALENT = 0xF92D42C30E9FAC31
ATLAS_ITEMS = (ATLAS_EFFECT, ATLAS_HERO, ATLAS_EQUIPMENT, ATLAS_TALENT)
LOBBY_BTN = 0xEFB633FD63FC35CF
LORD_LIST = 0x428AF2481FE35A3A
MAIN_MENU = 0xD752489AB26CEFC8
CAREER = 0x314286AA90A60098
CAREER_STAT = 0xC08C09E32934B2D1
CAREER_RANK = 0xAD58510AB6BA18D8
PRIVILEGE = 0x89729889DF8FCE3B
LORD_DETAIL = 0x3EF1BE086B77011A
HERO_DETAIL = 0x6D6744A220C53F50
HERO_DETAIL_PAGE = 0xFEC4D3A07AE34A12
ATLAS_TABS = 0xFE5A2BCACD864638
ATLAS_CARD_INFO = 0x5471D39F4D9063ED

_METHODS = {
    CAMP_ITEM: ((5,),),
    CAMP_BAR: ((1, 0),),
    TOP_CAMP_ITEM: ((5,),),
    PREFAB: ((8,),),
    FILTER: ((2,),),
    RANK: ((32,), (34,)),
    ATLAS_EFFECT: ((6,),),
    ATLAS_HERO: ((5,),),
    ATLAS_EQUIPMENT: ((6,),),
    ATLAS_TALENT: ((5,),),
    LOBBY_BTN: ((6,),),
    LORD_LIST: ((1,),),
    MAIN_MENU: ((6,),),
    CAREER: ((63,),),
    CAREER_STAT: ((5,),),
    CAREER_RANK: ((8,), (26,)),
    PRIVILEGE: ((6,),),
    LORD_DETAIL: ((9,),),
    HERO_DETAIL: ((5,),),
    HERO_DETAIL_PAGE: ((9,),),
    ATLAS_TABS: ((15,),),
    ATLAS_CARD_INFO: ((5,),),
}

_HERO_ROLE_FIT = """    local state = rawget(_G, "HOKACE_HeroRoleFit")
    if state == nil then
        state = {sizes = {}, pending = setmetatable({}, {__mode = "k"})}
        rawset(_G, "HOKACE_HeroRoleFit", state)
    end
    local function fitHeroRole()
        if not self:Available() then return end
        local item = self.uiHeroTypeAndPosTipItemChild
        if item == nil then return end
        local label = item.tagTxt1
        if label == nil then return end
        local labelTf = label.rectTransform
        if labelTf == nil then return end
        local split = nil
        local clickProps = self.clickProps
        if clickProps ~= nil then
            local propsTf = clickProps.transform
            if propsTf ~= nil then
                split = propsTf:Find("PropSplit")
            end
        end
        if split == nil then
            local root = self._rootTf
            if root ~= nil then
                local propsTf = root:Find("InfoRoot/Content/OtherContent/ClickProps")
                if propsTf ~= nil then
                    split = propsTf:Find("PropSplit")
                end
            end
        end
        if split == nil then return end
        local itemTf = item._rootTf
        if itemTf == nil and labelTf.parent ~= nil then
            itemTf = labelTf.parent.parent
        end
        if itemTf == nil then return end
        local labelId = label:GetInstanceID()
        local itemId = itemTf:GetInstanceID()
        local base = state.sizes[labelId]
        if base ~= nil and base.item ~= itemId then base = nil end
        if base == nil then
            local text = label.text
            if type(text) ~= "string" or text == "" then return end
            local size = label.resizeTextForBestFit and label.resizeTextMaxSize or label.fontSize
            if type(size) ~= "number" or size <= 0 then return end
            local pivot = itemTf.pivot
            local pos = itemTf.anchoredPosition
            base = {size = size, item = itemId, center = pos.x, pivotX = pivot.x, pivotY = pivot.y}
            state.sizes[labelId] = base
        end
        label.resizeTextForBestFit = false
        label.horizontalOverflow = CS.UnityEngine.HorizontalWrapMode.Overflow
        label.fontSize = base.size
        local pos = itemTf.anchoredPosition
        itemTf.pivot = CSVector2(base.pivotX, base.pivotY)
        itemTf.anchoredPosition = CSVector2(base.center, pos.y)
        pcall(function() ForceRebuildLayoutImmediate(itemTf) end)
        local width = label.preferredWidth
        if type(width) ~= "number" or width <= 0 then return end
        local baseWidth = itemTf.rect.width
        if type(baseWidth) ~= "number" or baseWidth <= 0 then return end
        local left = base.center - base.pivotX * baseWidth
        itemTf.pivot = CSVector2(0, base.pivotY)
        itemTf.anchoredPosition = CSVector2(left, pos.y)
        pcall(function() ForceRebuildLayoutImmediate(itemTf) end)
        local splitLeft = split:TransformPoint(CS.UnityEngine.Vector3(split.rect.xMin, 0, 0))
        local room = labelTf:InverseTransformPoint(splitLeft).x - labelTf.rect.xMin - 8
        if room <= 0 then return end
        if width > room then
            label.fontSize = math.max(1, math.floor(base.size * room / width))
        end
    end
    local function run()
        local ok, err = pcall(fitHeroRole)
        if not ok then
            pcall(function()
                CS.UnityEngine.Debug.LogWarning("HOKACE hero role fit: " .. tostring(err))
            end)
        end
    end
    run()
    pcall(function()
        if state.pending[self] ~= nil then return end
        local token = {}
        state.pending[self] = token
        ScheduleService:SetTimeout(function()
            if state.pending[self] == token then run() end
        end, 0)
        ScheduleService:SetTimeout(function()
            if state.pending[self] ~= token then return end
            state.pending[self] = nil
            run()
        end, 0.5)
    end)
"""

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


def _load_extra_text(path: Path = EXTRA_TEXT_PATH) -> dict:
    return json.loads(path.read_text(encoding="utf-8"))


def _size(value: int) -> bytes:
    """Encode a non-negative integer as Lua 5.4's big-endian 7-bit unsigned count."""
    digits = [value & 0x7F]
    while value >= 0x80:
        value >>= 7
        digits.append(value & 0x7F)
    digits.reverse()
    digits[-1] |= 0x80
    return bytes(digits)


def _string(value: bytes) -> bytes:
    """Encode a short string constant, including its tag and size."""
    return b"\x04" + _size(len(value) + 1) + value


def _read_size(raw: bytes, at: int) -> tuple[int, int]:
    """Decode the Lua 5.4 count at <at>: its value and the offset after it."""
    value = 0
    while True:
        byte = raw[at]
        at += 1
        value = (value << 7) | (byte & 0x7F)
        if byte & 0x80:
            return value, at


def _upvalue_names(raw: bytes, start: int, end: int) -> bytes:
    """The upvalue-name list that ends a function's debug section [start, end)."""
    count, at = _read_size(raw, start)
    at += count  # line deltas
    count, at = _read_size(raw, at)
    for _ in range(2 * count):  # absolute line pairs
        _, at = _read_size(raw, at)
    count, at = _read_size(raw, at)
    for _ in range(count):  # locals: name, first pc, last pc
        length, at = _read_size(raw, at)
        at += max(length - 1, 0)
        _, at = _read_size(raw, at)
        _, at = _read_size(raw, at)
    names = at
    count, at = _read_size(raw, at)
    for _ in range(count):
        length, at = _read_size(raw, at)
        at += max(length - 1, 0)
    if at != end:
        raise ValueError("debug section does not end where it was measured")
    return raw[names:end]


def _between(text: str, prefix: str, suffix: str) -> str:
    """The body a 1.x edit added between its stock prefix and suffix."""
    if not (text.startswith(prefix) and text.endswith(suffix)):
        raise ValueError("unexpected layout edit framing")
    return text[len(prefix):len(text) - len(suffix)]


def _derived_s2_hook_sources(extra_text: dict) -> dict[int, str]:
    """Derive S2 Lua hook sources from the 1.x `script_edits` in `extra_text.json`."""
    edits_by_hash: dict[int, list[list[str]]] = {
        int(asset_hex, 16): pairs for asset_hex, pairs in extra_text["script_edits"]
    }

    def first_edit(asset: int) -> tuple[str, str]:
        old, new = edits_by_hash[asset][0]
        return old.replace("\r\n", "\n"), new.replace("\r\n", "\n")

    camp_old, camp_new = first_edit(CAMP_ITEM)
    camp_helper = camp_new.removesuffix(camp_old)
    camp_old_cache = "local _campTabNameSize = {}"
    if not camp_helper.startswith(camp_old_cache):
        raise ValueError("unexpected camp tab helper")
    camp_cache = (
        'local _campTabNameSize = rawget(_G, "HOKACE_CampTabNameSize")\n'
        "if _campTabNameSize == nil then\n"
        "    _campTabNameSize = {}\n"
        '    rawset(_G, "HOKACE_CampTabNameSize", _campTabNameSize)\n'
        "end"
    )
    camp_source = (
        "function(item)\n"
        + camp_cache
        + camp_helper[len(camp_old_cache):]
        + "_fitCampTabName(item)\nend"
    )

    lord_old, lord_new = first_edit(LORD_LIST)
    lord_helper = lord_new.removesuffix(lord_old)
    lord_old_cache = (
        "local _lordTabSize = {}\nlocal _lordTabBase = {}\nlocal _lordCheckBase = {}\n"
    )
    if not lord_helper.startswith(lord_old_cache):
        raise ValueError("unexpected lord list helper")
    lord_cache = (
        'local state = rawget(_G, "HOKACE_LordHeader")\n'
        "if state == nil then\n"
        "    state = {size = {}, base = {}, check = {}}\n"
        '    rawset(_G, "HOKACE_LordHeader", state)\n'
        "end\n"
        "local _lordTabSize, _lordTabBase, _lordCheckBase = state.size, state.base, state.check\n"
    )
    lord_lazy = (
        "    local list = page.uiLordCombatpowerListChild\n"
        "    local back = page.uiFullScreenViewTemplate_BackChild\n"
    )
    if lord_helper.count(lord_lazy) != 1:
        raise ValueError("unexpected lord list child lookup")
    lord_helper = lord_helper.replace(
        lord_lazy,
        '    local list = rawget(page, "uiLordCombatpowerListChild")\n'
        '    local back = rawget(page, "uiFullScreenViewTemplate_BackChild")\n',
    )
    lord_source = (
        "function(page)\n"
        + lord_cache
        + lord_helper[len(lord_old_cache):]
        + "_fitLordHeaderNowAndNext(page)\nend"
    )

    menu_old, menu_new = first_edit(MAIN_MENU)
    menu_helper = menu_new.removesuffix(menu_old)
    menu_old_cache = (
        "local _mainMenuNameSize = {}\n"
        'local _mainMenuNames = setmetatable({}, { __mode = "k" })\n'
    )
    if not menu_helper.startswith(menu_old_cache):
        raise ValueError("unexpected main menu helper")
    menu_cache = (
        'local state = rawget(_G, "HOKACE_MainMenuFit")\n'
        "if state == nil then\n"
        '    state = {sizes = {}, names = setmetatable({}, {__mode = "k"})}\n'
        '    rawset(_G, "HOKACE_MainMenuFit", state)\n'
        "end\n"
        "local _mainMenuNameSize, _mainMenuNames = state.sizes, state.names\n"
    )
    menu_source = (
        "function(item)\n"
        + menu_cache
        + menu_helper[len(menu_old_cache):]
        + "if item.cfg and not string.isNullOrEmpty(item.cfg.Name) then\n"
        "    _mainMenuNames[item] = item.cfg.Name\n"
        "    pcall(_fitMainMenuNames)\n"
        "end\nend"
    )

    _, career_new = first_edit(CAREER)
    _, career_stat_new = first_edit(CAREER_STAT)
    _, privilege_new = first_edit(PRIVILEGE)
    _, lord_detail_new = first_edit(LORD_DETAIL)
    _, atlas_tabs_new = first_edit(ATLAS_TABS)
    _, atlas_card_info_new = first_edit(ATLAS_CARD_INFO)
    card_info_prefix = (
        "    self:LowerUIRefresh()\n"
        "    if self._curShowTabType == ResData.V8CardType.CardType_Talent then\n"
        "        pcall(function() self:_FitTalentSeriesHeading() end)\n"
        "    end\n"
        "end\n\n"
        "local talentSeriesGradient\n"
    )
    card_info_sep = "\nfunction UIGameAtlasCardInfoItemClass:_FitTalentSeriesHeading()\n"
    card_info_rest = _between(atlas_card_info_new, card_info_prefix, "end\n")
    if card_info_rest.count(card_info_sep) != 1:
        raise ValueError("unexpected talent series heading layout")
    gradient_fn, fit_heading_body = card_info_rest.split(card_info_sep)
    gradient_store = "    talentSeriesGradient = texture\n"
    if gradient_fn.count(gradient_store) != 1:
        raise ValueError("unexpected talent series gradient cache")
    gradient_fn = gradient_fn.replace(
        gradient_store,
        '    talentSeriesGradient = texture\n    rawset(_G, "HOKACE_TalentSeriesGradient", texture)\n',
    )
    atlas_card_info_source = (
        "function(self)\n"
        "    if self._curShowTabType ~= ResData.V8CardType.CardType_Talent then return end\n"
        '    local talentSeriesGradient = rawget(_G, "HOKACE_TalentSeriesGradient")\n'
        + gradient_fn
        + "\n    pcall(function()\n"
        + fit_heading_body
        + "    end)\n"
        "end"
    )
    hero_role = "function(self)\n" + _HERO_ROLE_FIT + "end"

    return {
        CAMP_ITEM: camp_source,
        LORD_LIST: lord_source,
        MAIN_MENU: menu_source,
        CAREER: "function(self)\n"
        + _between(
            career_new,
            "    self.tabList01:SetOptions(optionList)\n",
            "    self:UnRegisterCareerBusinessCardRedDot()\n",
        )
        + "end",
        CAREER_STAT: "function(self)\n    local data = self.data\n"
        + _between(
            career_stat_new,
            "    self:SetLine(true)\n    self:SetType(index - 1)\n",
            "end\n",
        )
        + "end",
        PRIVILEGE: "function(self)\n"
        + _between(
            privilege_new,
            "        self:SetPlatformType(false)\n    end\n",
            "end\n\nfunction UIPrivilegeInvitationItemClass:OnUIPrivilegeInvitationItemClickAction()\n",
        )
        + "end",
        LORD_DETAIL: "function(self)\n"
        + _between(
            lord_detail_new,
            "    self:_RefreshLayout()\n",
            "end\n\nfunction UILordOverviewInfoItemClass:_RefreshLayout()",
        )
        + "end",
        HERO_DETAIL: hero_role,
        HERO_DETAIL_PAGE: hero_role,
        ATLAS_TABS: "function(self)\n"
        + _between(
            atlas_tabs_new,
            "    self.mainMenu:SetOptions(optionList)\n",
            "    self.submenuListTimiList:SetSingleSelectMode()\n",
        )
        + "end",
        ATLAS_CARD_INFO: atlas_card_info_source,
    }


def _hooks(lua: LuaRuntime, extra_text: dict) -> dict[int, bytes]:
    derived = _derived_s2_hook_sources(extra_text)
    sources = {
        CAMP_ITEM: derived[CAMP_ITEM],
        CAMP_BAR: """function(item)
            pcall(function() rawset(_G, "HOKACE_CampTabSpace", item.layout.space.x) end)
        end""",
        TOP_CAMP_ITEM: _TOP_CAMP_ITEM,
        PREFAB: "function()\n" + _LINE_RESET + "end",
        ATLAS_EFFECT: _ATLAS_WORD_WRAP,
        LOBBY_BTN: _LOBBY_BTN,
        LORD_LIST: derived[LORD_LIST],
        MAIN_MENU: derived[MAIN_MENU],
        CAREER: derived[CAREER],
        CAREER_STAT: derived[CAREER_STAT],
        PRIVILEGE: derived[PRIVILEGE],
        LORD_DETAIL: derived[LORD_DETAIL],
        HERO_DETAIL: derived[HERO_DETAIL],
        HERO_DETAIL_PAGE: derived[HERO_DETAIL_PAGE],
        ATLAS_TABS: derived[ATLAS_TABS],
        ATLAS_CARD_INFO: derived[ATLAS_CARD_INFO],
    }
    dump = lua.eval(b"function(source) return string.dump(assert(load(source)), true) end")
    hooks: dict[int, bytes] = {}
    for asset, source in sources.items():
        chunk = dump(("return " + source).encode())
        reader = _Reader(chunk, opcode_delta=1).read()
        start, end, count, descriptors = reader.ranges[(0,)]
        assert count == 1 and reader.raw[descriptors:descriptors + 3] == b"\x00\x00\x00"
        # The bar's async method and the Career stat cell keep _ENV in their second upvalue; the rest use the first.
        reader.raw[descriptors + 1] = int(asset in (CAMP_BAR, CAREER_STAT))
        hooks[asset] = bytes(reader.raw[start:end])
    return hooks


def _hook_hex_for_asset(hooks: dict[int, bytes], asset: int) -> str:
    return hooks[ATLAS_EFFECT if asset in ATLAS_ITEMS else asset].hex()


def _verify_hooks_against_extra_text(hooks: dict[int, bytes], extra_text: dict) -> dict[str, dict]:
    """Verify compiled hooks match `extra_text.json` and return hook entries in its format."""
    s2_scripts: dict[str, dict] = extra_text["s2_scripts"]
    matched: dict[str, dict] = {}
    for asset_hex, entry in s2_scripts.items():
        if entry.get("kind") != "hook":
            continue
        asset = int(asset_hex, 16)
        compiled_hex = _hook_hex_for_asset(hooks, asset)
        stored_hex = entry["hook"]
        assert compiled_hex == stored_hex, f"{asset_hex}: compiled hook differs from extra_text.json"
        matched[asset_hex] = entry
    return matched


def _write_extra_text_hooks(hooks: dict[int, bytes], extra_text: dict, path: Path) -> None:
    """Update hook bytecode hex blobs in `extra_text.json` in place."""
    for asset_hex, entry in extra_text["s2_scripts"].items():
        if entry.get("kind") != "hook":
            continue
        entry["hook"] = _hook_hex_for_asset(hooks, int(asset_hex, 16))
    path.write_text(json.dumps(extra_text, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")


def _rewrite_s2_script(
    asset: int,
    raw: bytes,
    extra_text: dict,
    general: str | None,
) -> bytes | None:
    """Apply the S2 rewrite described in `extra_text.json`, or None for other builds/patched chunks."""
    spec = extra_text["s2_scripts"].get(f"{asset:016X}")
    if spec is None or not raw.startswith(_SIGNATURE):
        return None
    digest = sha256(raw).hexdigest()
    matched = None
    for candidate in (spec, *spec.get("previous", ())):
        if digest == candidate["sha256"]:
            matched = candidate
            break
    if matched is None:
        return None
    spec = matched
    kind = spec["kind"]
    if kind == "filter":
        if not general or general == "通用":
            return None
        label = general.encode()
        if len(label) > 40:
            return None
        return raw.replace(_string("通用".encode()), _string(label))
    if kind == "rank":
        return raw.replace(_string(b"%s%s"), _string(b"%s %s"))
    if kind == "splices":
        out = raw
        for start, end, hex_rep in reversed(spec["splices"]):
            out = out[:start] + bytes.fromhex(hex_rep) + out[end:]
        return out
    if kind == "hook":
        names = _upvalue_names(raw, spec["children_at"] + 1, spec["debug_end"])
        return (
            raw[:spec["count_at"]]
            + bytes.fromhex(spec["count"])
            + raw[spec["code_at"]:spec["insert_at"]]
            + bytes.fromhex(spec["instructions"])
            + raw[spec["insert_at"]:spec["children_at"]]
            + b"\x81" + bytes.fromhex(spec["hook"]) + b"\x80" * 3 + names
            + raw[spec["debug_end"]:]
        )
    raise ValueError(f"unknown S2 script kind: {kind}")


def _dump_scripts_via_rust(pkg10_dir: Path, out_dir: Path) -> None:
    """Extract package-10 Lua scripts using the Rust `check_s2_lua --dump-scripts` binary."""
    subprocess.run(
        [
            "cargo",
            "run",
            "--locked",
            "--manifest-path",
            str(ROOT / "rust" / "hokace" / "Cargo.toml"),
            "-p",
            "hokace-core",
            "--bin",
            "check_s2_lua",
            "--",
            "--dump-scripts",
            str(pkg10_dir),
            "--out",
            str(out_dir),
        ],
        check=True,
    )


def _verify_scripts_dir(lua: LuaRuntime, scripts_dir: Path, extra_text: dict) -> None:
    run = lua.eval(b"function(chunk) return assert(load(chunk, nil, 'b')) end")
    for asset, paths in _METHODS.items():
        script_path = scripts_dir / f"{asset:016X}.luac"
        assert script_path.is_file(), f"missing extracted script {script_path}"
        raw = script_path.read_bytes()
        new = _rewrite_s2_script(asset, raw, extra_text, "General")
        assert new is not None and new != raw
        assert _rewrite_s2_script(asset, new, extra_text, "General") is None
        assert _rewrite_s2_script(asset, raw + b"\0", extra_text, "General") is None
        if asset == FILTER:
            umum = _rewrite_s2_script(asset, raw, extra_text, "Umum")
            assert umum is not None and umum != raw and umum != new
            assert _rewrite_s2_script(asset, raw, extra_text, None) is None
        converted = _Reader(new, opcode_delta=-1).read()
        run(bytes(converted.raw))  # Lua loads the whole chunk without executing game initialization.
        if asset in ATLAS_ITEMS:
            wrap = run(converted.method(paths[0] + (0,)))
            lua.execute(_ATLAS_MOCK, wrap)
            print(f"{asset:016X} passed")
            continue
        functions = [run(converted.method(path)) for path in paths]
        _exercise(lua, asset, functions)
        print(f"{asset:016X} passed")


def main() -> None:
    """Load and exercise the edited game methods with Lua 5.4."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path, nargs="?")
    parser.add_argument("--pkg10", type=Path, default=None)
    parser.add_argument("--scripts-dir", type=Path, default=None)
    parser.add_argument("--emit-hooks", action="store_true")
    parser.add_argument("--write-extra-text", action="store_true")
    parser.add_argument("--extra-text", type=Path, default=EXTRA_TEXT_PATH)
    args = parser.parse_args()

    extra_text = _load_extra_text(args.extra_text)
    lua = LuaRuntime(encoding=None)
    hooks = _hooks(lua, extra_text)

    if args.write_extra_text:
        _write_extra_text_hooks(hooks, extra_text, args.extra_text)
        if not args.emit_hooks and args.scripts_dir is None and args.pkg10 is None and args.package is None:
            return

    matched_entries = _verify_hooks_against_extra_text(hooks, extra_text)
    if args.emit_hooks:
        print(json.dumps(matched_entries, indent=1, ensure_ascii=False))
        return

    pkg10_dir = args.pkg10 or args.package
    if args.scripts_dir is not None:
        _verify_scripts_dir(lua, args.scripts_dir, extra_text)
        return
    if pkg10_dir is None:
        parser.error("pass a package-10 directory (or --pkg10 / --scripts-dir)")
    with tempfile.TemporaryDirectory(prefix="hokace-s2-lua-") as tmp:
        out_dir = Path(tmp)
        _dump_scripts_via_rust(pkg10_dir, out_dir)
        _verify_scripts_dir(lua, out_dir, extra_text)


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
    HERO_DETAIL: _HERO_ROLE_MOCK,
    HERO_DETAIL_PAGE: _HERO_ROLE_MOCK,
    CAREER_RANK: b"""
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
    CAMP_ITEM: b"""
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
    CAMP_BAR: b"""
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
    PREFAB: b"""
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
    TOP_CAMP_ITEM: b"""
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
    FILTER: b"""
        local descriptor = ...
        PBDataManager = {ResRelationConfDataBin = {Get = function() return {RelationName = 'Sunset'} end}}
        assert(descriptor({}, -1).className == 'General')
        assert(descriptor({}, 5).className == 'Sunset')
    """,
    RANK: b"""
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
    LOBBY_BTN: b"""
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
    LORD_LIST: b"""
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
    MAIN_MENU: b"""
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
    CAREER: b"""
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
    CAREER_STAT: b"""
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
    PRIVILEGE: b"""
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
    """,
    LORD_DETAIL: b"""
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
    ATLAS_TABS: b"""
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
    ATLAS_CARD_INFO: b"""
        local refresh = ...
        local textureCount, objectCount, lowerCalls = 0, 0, 0
        local function vector(x, y) return {x = x, y = y} end
        local function makeColor(r, g, b, a) return {r = r, g = g, b = b, a = a} end
        CS = {
            UnityEngine = {
                UI = {Text = 'Text', RawImage = 'RawImage', LayoutElement = 'LayoutElement'},
                RectTransform = 'RectTransform',
                TextureFormat = {RGBA32 = 4},
                TextureWrapMode = {Clamp = 1},
                FilterMode = {Bilinear = 1},
                Color = makeColor,
                Texture2D = function(w, h)
                    textureCount = textureCount + 1
                    local tex = {width = w, height = h, pixels = 0, applied = false}
                    function tex:SetPixel() self.pixels = self.pixels + 1 end
                    function tex:Apply(mip, ro) self.applied = (mip == false and ro == true) end
                    return tex
                end,
                GameObject = function(name)
                    objectCount = objectCount + 1
                    local tf = {
                        name = name,
                        firstSibling = false,
                        SetParent = function(self, parent, keep)
                            assert(keep == false)
                            self.parent = parent
                            parent.children[self.name] = self
                        end,
                        SetAsFirstSibling = function(self) self.firstSibling = true end,
                    }
                    local obj = {name = name, components = {}}
                    function obj:AddComponent(kind)
                        local comp = {rectTransform = tf}
                        self.components[kind] = comp
                        return comp
                    end
                    return obj
                end,
            },
        }
        typeof = function(t) return t end
        CSVector2 = vector
        CommonUtility = {NotNull = function(_, v) return v ~= nil end}
        HeroTypeSwitchTab = {Evo = 2}
        ResData = {V8CardType = {CardType_Hero = 1, CardType_Talent = 4}}
        ScheduleService = {WaitTimeout = function() return 'wait' end}
        local function makeCard(preferredWidth, captureActive)
            local capture = {gameObject = {activeSelf = captureActive}}
            local cardRoot = {Find = function(_, path) return path == 'Icon_Capture' and capture or nil end}
            local info = {parent = cardRoot}
            local layout = {
                name = 'OSHTypeLayout',
                parent = info,
                rect = {width = 373},
                children = {},
            }
            layout.Find = function(self, path) return self.children[path] end
            local label = {
                name = 'Txt_OSHType',
                transform = {parent = layout},
                preferredWidth = preferredWidth,
            }
            return layout, label
        end
        local layout1, label1 = makeCard(180, true)
        local item = {
            _curSwitchTabType = 1,
            _curShowTabType = 4,
            uiCommonDerivativeCardChild = {},
            _rootTf = {
                GetComponentsInChildren = function(_, kind, includeInactive)
                    assert(kind == 'Text' and includeInactive == false)
                    return {[0] = label1, Length = 1}
                end,
            },
            SetSpinoffCardPlaceholder = function() end,
            HasDerivativeCard = function() return false end,
            Await = function() end,
            RefreshHistoryButton = function() end,
            LowerUIRefresh = function() lowerCalls = lowerCalls + 1 end,
        }
        refresh(item, true)
        local plate = layout1.children.HokAceSeriesBackground
        assert(lowerCalls == 1 and plate ~= nil and plate.firstSibling == true)
        assert(textureCount == 1 and objectCount == 1)
        assert(HOKACE_TalentSeriesGradient.pixels == 256 and HOKACE_TalentSeriesGradient.applied == true)
        assert(plate.sizeDelta.x == 245 and plate.sizeDelta.y == 44, plate.sizeDelta.x)
        assert(label1.color.r == 0.62 and label1.color.g == 0.86 and label1.color.b == 0.71)
        -- Re-running on a wider heading resizes the existing plate without duplicating objects/textures.
        label1.preferredWidth = 260
        refresh(item, true)
        assert(textureCount == 1 and objectCount == 1)
        assert(plate.sizeDelta.x == 276 and plate.sizeDelta.y == 44, plate.sizeDelta.x)
        -- A second card reuses the cached gradient texture.
        local layout2, label2 = makeCard(400, true)
        item._rootTf.GetComponentsInChildren = function() return {[0] = label2, Length = 1} end
        refresh(item, true)
        assert(textureCount == 1 and objectCount == 2)
        assert(layout2.children.HokAceSeriesBackground.sizeDelta.x == 373)
        -- Non-talent tabs do not create a background plate.
        local layout3, label3 = makeCard(180, true)
        item._curShowTabType = 1
        item._rootTf.GetComponentsInChildren = function() return {[0] = label3, Length = 1} end
        refresh(item, true)
        assert(layout3.children.HokAceSeriesBackground == nil)
    """,
}


if __name__ == "__main__":
    main()
