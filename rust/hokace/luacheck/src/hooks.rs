//! The S2 hook sources and their compiled form in `hokace-core`'s `data/extra_text.json`.
//!
//! Most hooks are derived from the 1.x `script_edits` in that file, so one edit serves both builds. The
//! rest are the files in `lua/hooks/`. A stripped function still records the line it starts on, so a
//! blank line before a hook is part of its bytecode.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Serialize;
use serde_json::{Map, Value};

use crate::vm::Vm;
use crate::{
    ATLAS_CARD_INFO, ATLAS_EFFECT, ATLAS_ITEMS, ATLAS_TABS, CAMP_BAR, CAMP_ITEM, CAREER,
    CAREER_STAT, Check, HERO_DETAIL, HERO_DETAIL_PAGE, LOBBY_BTN, LORD_DETAIL, LORD_LIST,
    LuaReader, MAIN_MENU, PREFAB, PRIVILEGE, TOP_CAMP_ITEM,
};

const CAMP_BAR_HOOK: &str = r#"function(item)
            pcall(function() rawset(_G, "HOKACE_CampTabSpace", item.layout.space.x) end)
        end"#;

/// Lua source with LF endings however git checked the file out.
fn lf(source: &str) -> String {
    source.replace("\r\n", "\n")
}

/// The body a 1.x edit added between its stock prefix and suffix.
fn between<'a>(text: &'a str, prefix: &str, suffix: &str) -> Check<&'a str> {
    text.strip_prefix(prefix)
        .and_then(|rest| rest.strip_suffix(suffix))
        .ok_or_else(|| "unexpected layout edit framing".into())
}

fn replace_once(text: &str, old: &str, new: &str, what: &str) -> Check<String> {
    if text.matches(old).count() != 1 {
        return Err(format!("unexpected {what}").into());
    }
    Ok(text.replace(old, new))
}

/// The first 1.x (stock, edited) pair for a script.
fn first_edit(extra_text: &Value, asset: u64) -> Check<(String, String)> {
    let hash = format!("{asset:016X}");
    let pair = extra_text["script_edits"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| {
            row[0]
                .as_str()
                .is_some_and(|hex| hex.eq_ignore_ascii_case(&hash))
        })
        .map(|row| &row[1][0])
        .ok_or_else(|| format!("{hash}: no script edit"))?;
    match (pair[0].as_str(), pair[1].as_str()) {
        (Some(old), Some(new)) => Ok((lf(old), lf(new))),
        _ => Err(format!("{hash}: malformed script edit").into()),
    }
}

/// The helper a 1.x edit put before the stock text, without the file-level cache it opened with.
fn helper_after(extra_text: &Value, asset: u64, cache: &str, what: &str) -> Check<String> {
    let (old, new) = first_edit(extra_text, asset)?;
    let helper = new.strip_suffix(old.as_str()).unwrap_or(&new);
    helper
        .strip_prefix(cache)
        .map(str::to_owned)
        .ok_or_else(|| format!("unexpected {what} helper").into())
}

fn camp_item(extra_text: &Value) -> Check<String> {
    let helper = helper_after(
        extra_text,
        CAMP_ITEM,
        "local _campTabNameSize = {}",
        "camp tab",
    )?;
    Ok(format!(
        r#"function(item)
local _campTabNameSize = rawget(_G, "HOKACE_CampTabNameSize")
if _campTabNameSize == nil then
    _campTabNameSize = {{}}
    rawset(_G, "HOKACE_CampTabNameSize", _campTabNameSize)
end{helper}_fitCampTabName(item)
end"#
    ))
}

fn lord_list(extra_text: &Value) -> Check<String> {
    let helper = helper_after(
        extra_text,
        LORD_LIST,
        "local _lordTabSize = {}\nlocal _lordTabBase = {}\nlocal _lordCheckBase = {}\n",
        "lord list",
    )?;
    let helper = replace_once(
        &helper,
        "    local list = page.uiLordCombatpowerListChild\n    local back = page.uiFullScreenViewTemplate_BackChild\n",
        "    local list = rawget(page, \"uiLordCombatpowerListChild\")\n    local back = rawget(page, \"uiFullScreenViewTemplate_BackChild\")\n",
        "lord list child lookup",
    )?;
    Ok(format!(
        r#"function(page)
local state = rawget(_G, "HOKACE_LordHeader")
if state == nil then
    state = {{size = {{}}, base = {{}}, check = {{}}}}
    rawset(_G, "HOKACE_LordHeader", state)
end
local _lordTabSize, _lordTabBase, _lordCheckBase = state.size, state.base, state.check
{helper}_fitLordHeaderNowAndNext(page)
end"#
    ))
}

fn main_menu(extra_text: &Value) -> Check<String> {
    let helper = helper_after(
        extra_text,
        MAIN_MENU,
        "local _mainMenuNameSize = {}\nlocal _mainMenuNames = setmetatable({}, { __mode = \"k\" })\n",
        "main menu",
    )?;
    Ok(format!(
        r#"function(item)
local state = rawget(_G, "HOKACE_MainMenuFit")
if state == nil then
    state = {{sizes = {{}}, names = setmetatable({{}}, {{__mode = "k"}})}}
    rawset(_G, "HOKACE_MainMenuFit", state)
end
local _mainMenuNameSize, _mainMenuNames = state.sizes, state.names
{helper}if item.cfg and not string.isNullOrEmpty(item.cfg.Name) then
    _mainMenuNames[item] = item.cfg.Name
    pcall(_fitMainMenuNames)
end
end"#
    ))
}

fn atlas_card_info(extra_text: &Value) -> Check<String> {
    let (_, new) = first_edit(extra_text, ATLAS_CARD_INFO)?;
    let rest = between(
        &new,
        "    self:LowerUIRefresh()
    if self._curShowTabType == ResData.V8CardType.CardType_Talent then
        pcall(function() self:_FitTalentSeriesHeading() end)
    end
end

local talentSeriesGradient
",
        "end\n",
    )?;
    let heading = "\nfunction UIGameAtlasCardInfoItemClass:_FitTalentSeriesHeading()\n";
    let (gradient, fit_heading) = rest
        .split_once(heading)
        .filter(|(_, body)| !body.contains(heading))
        .ok_or("unexpected talent series heading layout")?;
    let store = "    talentSeriesGradient = texture\n";
    let gradient = replace_once(
        gradient,
        store,
        &format!("{store}    rawset(_G, \"HOKACE_TalentSeriesGradient\", texture)\n"),
        "talent series gradient cache",
    )?;
    Ok(format!(
        r#"function(self)
    if self._curShowTabType ~= ResData.V8CardType.CardType_Talent then return end
    local talentSeriesGradient = rawget(_G, "HOKACE_TalentSeriesGradient")
{gradient}
    pcall(function()
{fit_heading}    end)
end"#
    ))
}

/// A hook that is the body a 1.x edit inserted into one method.
fn inserted(
    extra_text: &Value,
    asset: u64,
    head: &str,
    prefix: &str,
    suffix: &str,
) -> Check<String> {
    let (_, new) = first_edit(extra_text, asset)?;
    Ok(format!(
        "function(self)\n{head}{}end",
        between(&new, prefix, suffix)?
    ))
}

fn sources(extra_text: &Value) -> Check<Vec<(u64, String)>> {
    let hero_role = format!(
        "function(self)\n{}end",
        lf(include_str!("../lua/hooks/hero_role_fit.lua"))
    );
    Ok(vec![
        (CAMP_ITEM, camp_item(extra_text)?),
        (CAMP_BAR, lf(CAMP_BAR_HOOK)),
        (
            TOP_CAMP_ITEM,
            lf(include_str!("../lua/hooks/top_camp_item.lua")),
        ),
        (
            PREFAB,
            format!(
                "function()\n{}end",
                lf(include_str!("../lua/hooks/line_reset.lua"))
            ),
        ),
        (
            ATLAS_EFFECT,
            lf(include_str!("../lua/hooks/atlas_word_wrap.lua")),
        ),
        (LOBBY_BTN, lf(include_str!("../lua/hooks/lobby_btn.lua"))),
        (LORD_LIST, lord_list(extra_text)?),
        (MAIN_MENU, main_menu(extra_text)?),
        (
            CAREER,
            inserted(
                extra_text,
                CAREER,
                "",
                "    self.tabList01:SetOptions(optionList)\n",
                "    self:UnRegisterCareerBusinessCardRedDot()\n",
            )?,
        ),
        (
            CAREER_STAT,
            inserted(
                extra_text,
                CAREER_STAT,
                "    local data = self.data\n",
                "    self:SetLine(true)\n    self:SetType(index - 1)\n",
                "end\n",
            )?,
        ),
        (
            PRIVILEGE,
            inserted(
                extra_text,
                PRIVILEGE,
                "",
                "        self:SetPlatformType(false)\n    end\n",
                "end\n\nfunction UIPrivilegeInvitationItemClass:OnUIPrivilegeInvitationItemClickAction()\n",
            )?,
        ),
        (
            LORD_DETAIL,
            inserted(
                extra_text,
                LORD_DETAIL,
                "",
                "    self:_RefreshLayout()\n",
                "end\n\nfunction UILordOverviewInfoItemClass:_RefreshLayout()",
            )?,
        ),
        (HERO_DETAIL, hero_role.clone()),
        (HERO_DETAIL_PAGE, hero_role),
        (
            ATLAS_TABS,
            inserted(
                extra_text,
                ATLAS_TABS,
                "",
                "    self.mainMenu:SetOptions(optionList)\n",
                "    self.submenuListTimiList:SetSingleSelectMode()\n",
            )?,
        ),
        (ATLAS_CARD_INFO, atlas_card_info(extra_text)?),
    ])
}

/// Compiled hooks as `extra_text.json` stores them: hex of the prototype in the game's opcodes.
pub struct Hooks(BTreeMap<u64, String>);

impl Hooks {
    pub fn compile(vm: &Vm, extra_text: &Value) -> Check<Self> {
        let mut hooks = BTreeMap::new();
        for (asset, source) in sources(extra_text)? {
            let chunk = vm
                .dump(&format!("return {source}"))
                .map_err(|error| format!("{asset:016X}: {error}"))?;
            let mut reader = LuaReader::read(&chunk, 1)?;
            let &(start, end, count, descriptors) = reader
                .ranges
                .get(&vec![0])
                .ok_or_else(|| format!("{asset:016X}: no hook function"))?;
            if count != 1 || reader.raw[descriptors..descriptors + 3] != [0, 0, 0] {
                return Err(format!("{asset:016X}: the hook captures more than _ENV").into());
            }
            // The bar's async method and the Career stat cell keep _ENV in their second upvalue; the
            // rest use the first.
            reader.raw[descriptors + 1] = u8::from([CAMP_BAR, CAREER_STAT].contains(&asset));
            let hex = reader.raw[start..end]
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            hooks.insert(asset, hex);
        }
        Ok(Self(hooks))
    }

    fn hex(&self, asset_hex: &str) -> Check<&str> {
        let mut asset = u64::from_str_radix(asset_hex, 16)?;
        if ATLAS_ITEMS.contains(&asset) {
            asset = ATLAS_EFFECT;
        }
        self.0
            .get(&asset)
            .map(String::as_str)
            .ok_or_else(|| format!("{asset_hex}: no hook source").into())
    }

    /// The stored hook entries, once each one matches its compiled source.
    pub fn verify(&self, extra_text: &Value) -> Check<Map<String, Value>> {
        let scripts = extra_text["s2_scripts"]
            .as_object()
            .ok_or("extra_text.json has no s2_scripts")?;
        let mut matched = Map::new();
        for (asset, entry) in scripts.iter().filter(|(_, entry)| entry["kind"] == "hook") {
            if entry["hook"].as_str() != Some(self.hex(asset)?) {
                return Err(format!("{asset}: compiled hook differs from extra_text.json").into());
            }
            matched.insert(asset.clone(), entry.clone());
        }
        Ok(matched)
    }

    /// Store the compiled hooks in `extra_text` and its file.
    pub fn write(&self, extra_text: &mut Value, path: &Path) -> Check<()> {
        let scripts = extra_text["s2_scripts"]
            .as_object_mut()
            .ok_or("extra_text.json has no s2_scripts")?;
        for (asset, entry) in scripts
            .iter_mut()
            .filter(|(_, entry)| entry["kind"] == "hook")
        {
            entry["hook"] = self.hex(asset)?.into();
        }
        fs::write(path, to_json(extra_text)?)?;
        Ok(())
    }
}

/// JSON as `extra_text.json` is laid out: one-space indents and a final newline.
pub fn to_json(value: &impl Serialize) -> Check<String> {
    let mut out = Vec::new();
    let layout = serde_json::ser::PrettyFormatter::with_indent(b" ");
    value.serialize(&mut serde_json::Serializer::with_formatter(
        &mut out, layout,
    ))?;
    out.push(b'\n');
    Ok(String::from_utf8(out)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extra_text() -> Value {
        serde_json::from_str(include_str!("../../core/data/extra_text.json")).unwrap()
    }

    #[test]
    fn stored_hooks_match_their_sources() {
        let extra_text = extra_text();
        let hooks = Hooks::compile(&Vm::new(), &extra_text).unwrap();
        assert_eq!(hooks.verify(&extra_text).unwrap().len(), 19);
    }

    #[test]
    fn a_changed_hook_is_reported() {
        let mut extra_text = extra_text();
        let hooks = Hooks::compile(&Vm::new(), &extra_text).unwrap();
        extra_text["s2_scripts"]["A7D00B2D657BB71F"]["hook"] = "00".into();
        let error = hooks.verify(&extra_text).unwrap_err().to_string();
        assert!(error.contains("A7D00B2D657BB71F"), "{error}");
    }

    #[test]
    fn extra_text_keeps_its_layout() {
        let stored = include_str!("../../core/data/extra_text.json");
        assert_eq!(to_json(&extra_text()).unwrap(), lf(stored));
    }
}
