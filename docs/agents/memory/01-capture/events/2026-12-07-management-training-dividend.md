# Management Training and Dividend descriptions

The card screenshots showed garbled English from the catalog entries for `获得3{LordExp}，棋手升级时再次获得。` and `战斗结束时，你每存活1名英雄，获得1{Energy}。`. The source-keyed rewrites also cover the plain-text Management Training variant `获得3棋手经验，升级时再次获得。`. Both shipped catalogs carry the corrected wording, with tokens preserved until staging.

The catalog rebuild changed exactly those three entries per language and was idempotent. A three-row localization table passed runtime translation and resource substitution in both languages. In-game rendering is **Unverified** — inspect the Management Training and Dividend card descriptions in-game during a live [device cycle](../../../../runbooks/device-cycle.md#steps) or [PC cycle](../../../../runbooks/pc-cycle.md#steps).
