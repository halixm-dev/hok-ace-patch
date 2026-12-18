//! `tools/catalog_updates.py`: exact updates for earlier translations and untranslated format rows,
//! and the measured copies of catalog tables a mode reads, merged into the catalog in memory.

use serde_json::{Map, Value, json};

/// The card text tables ACE Quick Match reads (game data 1.11.0.2), with what each copies.
pub const MODE_TABLE_COPIES: &[(&str, &str)] = &[
    (
        "39E980368CABE4A4",
        "card names and effects; a copy of C13DF45E3492CA0C, 9C4EC654D5454B46, ...",
    ),
    (
        "FABFEBEB801B5CD9",
        "Chessplayer, faction and mode texts; a copy of 42E8DB43608C2FF1, 04F21C6735D0D555, ...",
    ),
];

/// Package 1 text tables S2 (game data 2.0.1.2) moved to a new hash and row-key prefix: the table, the
/// one it replaces, the rows it shares with it and that table's rows.
pub const SEASON_TABLE_SUCCESSORS: &[(&str, &str, u32, u32)] = &[
    ("0CD7F7F4E024C086", "39E980368CABE4A4", 8146, 8211),
    ("0D284D2EE38751DC", "39E980368CABE4A4", 8151, 8211),
    ("1CC66D83A30F20B1", "39E980368CABE4A4", 8146, 8211),
    ("26816ECE82BAA63C", "39E980368CABE4A4", 8111, 8211),
    ("2D613E9ADC2E2388", "FABFEBEB801B5CD9", 4043, 4102),
    ("33D324E818D7523A", "4476EC307E0F2142", 8152, 8212),
    ("35BD8168FDC2341A", "A336359CD92A858E", 9970, 10077),
    ("383153676167EC95", "39E980368CABE4A4", 8146, 8211),
    ("4094B74D87557EFF", "39E980368CABE4A4", 8146, 8211),
    ("44D25A051A81C0B7", "3EA77516C19C61A4", 335, 345),
    ("45FEE38788FD9935", "39E980368CABE4A4", 8146, 8211),
    ("475D2C155E5247A7", "EABE356D0A0BB65F", 4712, 4769),
    ("573908110E4A6423", "FABFEBEB801B5CD9", 4043, 4102),
    ("582A6DC66582E534", "C13DF45E3492CA0C", 8243, 8303),
    ("5A03763B9674ECC9", "FABFEBEB801B5CD9", 4043, 4102),
    ("5BA255E416B563B6", "8D167C92A38E79A0", 474, 550),
    ("61ADAF0CF69AE47E", "39E980368CABE4A4", 8146, 8211),
    ("633294F4B546C826", "7F7F60ACED822B5E", 2343, 2373),
    ("6405C17ED5E830EC", "FABFEBEB801B5CD9", 4043, 4102),
    ("64131F023FF6CE10", "3D889D9ABCEDE2A8", 8166, 8237),
    ("68E00D6C514C921E", "39E980368CABE4A4", 8146, 8211),
    ("6FDD05E66111CCF4", "8D167C92A38E79A0", 550, 550),
    ("7042B58913A0BFBB", "FABFEBEB801B5CD9", 4043, 4102),
    ("7BD613463C1F4AB4", "39E980368CABE4A4", 8146, 8211),
    ("836783028C4E8670", "7F7F60ACED822B5E", 2343, 2373),
    ("862D3F6DA593281F", "9BE81CD52C660467", 4034, 4088),
    ("8890073B93495749", "42E8DB43608C2FF1", 4095, 4150),
    ("8EB485D31643BE21", "FABFEBEB801B5CD9", 4047, 4102),
    ("A3490871118F9743", "C4E32B49AE8B7FFB", 4044, 4099),
    ("A9E9013049378D62", "FABFEBEB801B5CD9", 4043, 4102),
    ("B08D33392777698B", "EABE356D0A0BB65F", 4712, 4769),
    ("B0AC7529B33A0D5B", "39E980368CABE4A4", 8146, 8211),
    ("B79996FA434537E8", "FABFEBEB801B5CD9", 4043, 4102),
    ("B91D26C481D7BB36", "A336359CD92A858E", 9970, 10077),
    ("B984D5F06AA10222", "9CAA7228F782AB5A", 8146, 8206),
    ("BAEAA5B19A661683", "7F7F60ACED822B5E", 2324, 2373),
    ("BCD2DD0AE6AA7018", "8D167C92A38E79A0", 550, 550),
    ("C499549A2073AE68", "FABFEBEB801B5CD9", 4043, 4102),
    ("CA2FB43572919F87", "7F7F60ACED822B5E", 2324, 2373),
    ("CD7445DF7C9A666D", "27BBF8CDFFFA177F", 4050, 4107),
    ("D9225F54696AD586", "F628F40CE23D983E", 4051, 4106),
    ("DD6F067556F49B07", "27BBF8CDFFFA177F", 4052, 4107),
    ("EFD31C1AEA1FAD08", "6B4BE06E1593DD1C", 2347, 2377),
    ("F62440F64A0DF1E4", "6B4BE06E1593DD1C", 2347, 2377),
    ("51CC8F17B11178A5", "6F2B902FC9DD911D", 60, 60),
    ("EA74145EADCBE7AC", "6F2B902FC9DD911D", 60, 60),
];

/// Package 1 of the S2 APK: localization tables with Chinese display strings, measured one by one.
pub const S2_PRIME_TEXT_TABLES: &[&str] = &[
    "00DD6EC7D2022CF5",
    "01D86793D7281421",
    "02F4744DBCB34FFF",
    "08215972BA317260",
    "0BED0FFA45F2CCE8",
    "0ED1C998C84B284A",
    "160A9220F0463FD2",
    "1747EC0F493AC53D",
    "1A15ABBCF6442FEE",
    "1AFA908E841D239C",
    "208EB55AC54A1948",
    "2BD89BDE4B71924C",
    "2D3B867C190B60AE",
    "35B391C4EE928C16",
    "35F8DF17E4C85165",
    "3914DBBFECD1E54D",
    "39C3BB20943AD9F2",
    "40E3056B6D237E99",
    "4137B222FBDFDA50",
    "44E02B67CECDE495",
    "495E2A5880E4C62A",
    "49DB2918075041EA",
    "4AB21B26728382B4",
    "4AFC5FFA76CA8808",
    "4C2C79C76FC040B5",
    "4CA38F86B0689B94",
    "4EA75F70FC0759A2",
    "50AF6CEAE6D23098",
    "537740B09D8CBE42",
    "5AF886385CE4DACA",
    "60AA59A13CEE1253",
    "634D9AA81CB5BC5A",
    "63922EF4D4C86526",
    "646892040236DB76",
    "668AA2543847F5A6",
    "67F6E9F26070A8E0",
    "698442F23DAD9CE0",
    "6BBE694ABE4DF438",
    "702666B0177C1142",
    "7152D784DFABAE56",
    "746E5F9AAEB9D968",
    "7629592FE43A7EDD",
    "77A17DCDAE26967F",
    "7C64CD10FBE1E462",
    "7DA8E60E1E02D91C",
    "826BE52D1CB2C19F",
    "8CE94F69F3B55E5B",
    "8D4988EA16E66D18",
    "90E25A659A4A4657",
    "93EB656E674693FC",
    "96BC3E8148905DB3",
    "96D08EB15C0CE203",
    "978253240BACE676",
    "9961C0CFE7D7E6BD",
    "9C8A3B680196A31A",
    "9CEC6E93E357E9A1",
    "A1EB9420808676F2",
    "A4AB7240B391AA12",
    "A643A4EE2C9D287C",
    "A885D179D1DAA3CB",
    "AB0E618B0D476B39",
    "AD638D487954AA1A",
    "AE17BE8CA991205E",
    "B4D124053B184AB7",
    "B4D4B77F99F3CE8D",
    "B4D72FE9BFB8F25B",
    "B552DBCDF7E22F7F",
    "B56C243D71D1468F",
    "B73092EF8571579D",
    "B789BD13668A85E1",
    "B83F29919E0A21A3",
    "B915CFC634111F34",
    "BB9B70027567B990",
    "BCAF1463EF49FD91",
    "BDFD9E2A5F0BE6B8",
    "BF7887F28FFFBF60",
    "C462C86332056611",
    "C4A294D299CC7B20",
    "C78374A49EA8E1F6",
    "C83F084DD44B0DFF",
    "C86C3CBC6075DF4E",
    "CABF01542BFD9A86",
    "CEFDD0E69443B9F4",
    "CF5C15A5A8D81597",
    "D2A19EEBC1043099",
    "D986DAEB8A78EB99",
    "DABF3C084E13817A",
    "DFC8D8481368AEBA",
    "E257B57F89764D0D",
    "E404A0C766A769B5",
    "E494C5FA3121EBE8",
    "E8D51438526C9A4A",
    "E92C32202AA5FA72",
    "EAECA54E7CC4BABC",
    "EDAB80C7C5C6F5F5",
    "EE612007FC0F9535",
    "F15B5B884F49847A",
    "F1DBD881831854B3",
    "F5821567895B5415",
    "F6BC5C0F44A53D3D",
    "FFDA3AE15F496453",
];
pub const S2_OVERRIDE_LINEUP_TEXT_TABLE: &str = "EC965FAABDD109D8";

/// New in package 1's override layer with game data 2.1.0.1 (2026-12-17).
pub const DATA_2_1_0_1_TEXT_TABLES: &[&str] = &["6CDFBF8FB6396D7D"];

/// Measured in both layers of package 1 on 2026-10-17 (game data 1.6.0.1).
pub const YAO_ROWS: &[(&str, [&str; 2])] = &[
    (
        "23C9A9DEBB3BF40C",
        ["#FCC727E86456E964#", "#FCC762A70B7CDE1F#"],
    ),
    (
        "28D9F8B02CAA94E2",
        ["#23F727E86456E964#", "#23F762A70B7CDE1F#"],
    ),
    (
        "3D889D9ABCEDE2A8",
        ["#5AD127E86456E964#", "#5AD162A70B7CDE1F#"],
    ),
    (
        "4476EC307E0F2142",
        ["#801D27E86456E964#", "#801D62A70B7CDE1F#"],
    ),
    (
        "57C03656175B0904",
        ["#6D3B27E86456E964#", "#6D3B62A70B7CDE1F#"],
    ),
    (
        "9799DF91AB4F4FA3",
        ["#5A2E27E86456E964#", "#5A2E62A70B7CDE1F#"],
    ),
    (
        "9C4EC654D5454B46",
        ["#182527E86456E964#", "#182562A70B7CDE1F#"],
    ),
    (
        "9CAA7228F782AB5A",
        ["#BC6D27E86456E964#", "#BC6D62A70B7CDE1F#"],
    ),
    (
        "A07B2B9F994FB0ED",
        ["#6E6027E86456E964#", "#6E6062A70B7CDE1F#"],
    ),
    (
        "A336359CD92A858E",
        ["#8E5527E86456E964#", "#8E5562A70B7CDE1F#"],
    ),
    (
        "C13DF45E3492CA0C",
        ["#FBF327E86456E964#", "#FBF362A70B7CDE1F#"],
    ),
];
pub const YAO_SOURCE: &str =
    "你的英雄<a href=13><color=#ffffff>╦<b>合成</b></color></a>提升的等级+1。";
pub const YAO_PREVIOUS: &str =
    "Your Heroes gain +1 Level when <a href=13><color=#ffffff>╦<b>upgraded</b></color></a>.";

/// The Card Stats panel's format row, which joins operation and card name with no space.
pub const CARD_OPERATE_ROW: (&str, &str) = ("DD5B5EDFBB69FEED", "Dps_CardOperate");
pub const CARD_OPERATE_PREVIOUS: &str = "<color=#ffffff>{0}</color><color=#FFFFFFB2>{1}</color>";
pub const CARD_OPERATE_TARGET: &str = "<color=#ffffff>{0}</color> <color=#FFFFFFB2>{1}</color>";

fn object(data: &mut Value) -> Result<&mut Map<String, Value>, String> {
    data.as_object_mut()
        .ok_or_else(|| "the catalog is not an object".to_owned())
}

fn list<'a>(data: &'a mut Value, key: &str) -> Result<&'a mut Vec<Value>, String> {
    object(data)?
        .entry(key)
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or_else(|| format!("the catalog's {key} is not a list"))
}

/// Every measured table the catalog does not list, in the order Python admits them.
fn measured() -> impl Iterator<Item = &'static str> {
    MODE_TABLE_COPIES
        .iter()
        .map(|(hash, _)| *hash)
        .chain(SEASON_TABLE_SUCCESSORS.iter().map(|(hash, ..)| *hash))
        .chain(S2_PRIME_TEXT_TABLES.iter().copied())
        .chain([S2_OVERRIDE_LINEUP_TEXT_TABLE])
        .chain(DATA_2_1_0_1_TEXT_TABLES.iter().copied())
}

/// `admit_tables`: list the measured copies, successors and later text tables among the catalog's
/// tables; how many were added.
pub fn admit_tables(data: &mut Value) -> Result<u64, String> {
    let known = list(data, "table_hashes")?;
    let added: Vec<Value> = measured()
        .map(|hash| json!(hash))
        .filter(|hash| !known.contains(hash))
        .collect();
    let count = added.len() as u64;
    known.extend(added);
    Ok(count)
}

/// `row[:3]` as a key: Python compares the tuple of values.
fn head(row: &Value) -> Vec<Value> {
    row.as_array()
        .map(|row| row.iter().take(3).cloned().collect())
        .unwrap_or_default()
}

/// `apply`: add missing exact update rows after terminology; upstream rows win.
pub fn apply(data: &mut Value, code: &str) -> Result<u64, String> {
    let known: Vec<Value> = match object(data)?.get("table_hashes") {
        Some(Value::Array(hashes)) => hashes.clone(),
        _ => Vec::new(),
    };
    let target = data
        .get("unique")
        .and_then(|unique| unique.get(YAO_SOURCE))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let rows = list(data, "english_updates")?;
    let mut existing: Vec<Vec<Value>> = rows.iter().map(head).collect();
    let mut added = 0;
    let mut add = |row: Vec<&str>| {
        let row = json!(row);
        let key = head(&row);
        if known.contains(&row[0]) && !existing.contains(&key) {
            rows.push(row);
            existing.push(key);
            added += 1;
        }
    };
    add(vec![
        CARD_OPERATE_ROW.0,
        CARD_OPERATE_ROW.1,
        CARD_OPERATE_PREVIOUS,
        CARD_OPERATE_TARGET,
    ]);
    let target = target.filter(|target| !target.is_empty());
    match target {
        Some(target) if code == "en" && target != YAO_PREVIOUS => {
            for (asset, keys) in YAO_ROWS {
                for key in keys {
                    add(vec![asset, key, YAO_PREVIOUS, &target, YAO_SOURCE]);
                }
            }
        }
        _ => {}
    }
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_only_for_known_tables_and_once() {
        let mut data = json!({"table_hashes": ["DD5B5EDFBB69FEED", "C13DF45E3492CA0C"],
                              "unique": {YAO_SOURCE: "Combine!"}});
        assert_eq!(admit_tables(&mut data).unwrap(), measured().count() as u64);
        assert_eq!(admit_tables(&mut data).unwrap(), 0);
        assert_eq!(apply(&mut data, "en").unwrap(), 3);
        assert_eq!(apply(&mut data, "en").unwrap(), 0);
        assert_eq!(
            apply(&mut json!({"table_hashes": ["DD5B5EDFBB69FEED"]}), "id").unwrap(),
            1
        );
    }

    /// Python stays the reference until the lift, and a data update adds tables there first: a table
    /// missing here leaves its screens Chinese without any error.
    #[test]
    fn measured_tables_match_the_python_lists() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../tools/catalog_updates.py"
        );
        let source = std::fs::read_to_string(path).unwrap();
        let (lists, _) = source.split_once("YAO_ROWS").unwrap();
        let is_hash =
            |part: &&str| part.len() == 16 && part.bytes().all(|byte| byte.is_ascii_hexdigit());
        let mut python = Vec::new();
        for line in lists.lines().filter(|line| !line.trim().starts_with('#')) {
            let mut hashes = line.split('"').filter(is_hash);
            if line.contains("\": ") {
                python.extend(hashes.next()); // a dict entry: the rest names what it replaces
            } else {
                python.extend(hashes);
            }
        }
        assert_eq!(python, measured().collect::<Vec<_>>());
    }
}
