# 01: Translate the chessplayer detail panel's "专属攻击特效" label

**What to build:** on a chessplayer's detail page (Overview tab, a skin that has its own attack effect,
such as Zhuang Xiaoyu's second skin), the effect banner under the tabs reads `专属攻击特效` in English and
Indonesian builds. It should read **Exclusive Attack Effect** (Indonesian **Efek Serangan Eksklusif**).
Found on 2026-12-10, data 2.0.1.2, Redmi (English), after the detail tab fit (PR 68).

- Where the text comes from: the prefab `UIPrefab/.../UICommonShopShowSpecialListItem` in package 19
  (asset `9BBC9EA4D0D0AB36`, 5,135 bytes, Unity 2022.3.5f1) stores it as the default text of its
  `specialEffectName` Text. The build leaves this asset unchanged.
- Already translated, but not what the banner draws: the text-table key `PersonalizationTips21` in
  `DD5B5EDFBB69FEED` (package 1) reads "Exclusive attack effects" in the English build. The catalog has
  专属攻击特效 → "Exclusive attack effects" / "Efek serangan eksklusif".
- First check whether the item's Lua binds `specialEffectName` at runtime (for example from a skin config
  field) and is left with the prefab default only when that value is empty. If so, translate the source
  value. Otherwise, rewrite the serialized string in the package 19 prefab, through whichever pass already
  edits prefab text, and keep the asset on that pass's safe list only after a device cycle.
- Optionally, title-case the catalog value ("Exclusive Attack Effect") to match the panel's other labels.

**Blocked by:** nothing

**Status:** needs-triage

- [ ] Source of the drawn text confirmed (prefab default or runtime binding)
- [ ] English and Indonesian builds show the translated label on the detail page
- [ ] Device cycle on the Redmi: detail page with an effect skin, no QTS repair or failure popup
- [ ] Feature record and the 2026-12-10 S2 evidence file updated
