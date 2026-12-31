//! `tools/mobile_graphics.py`: port the catalog's English texture edits onto the Android ASTC
//! textures, and draw this repo's labels into the atlases and label textures the catalog has no edit
//! for. Both atlas functions also serve the PC edition (`codec = "bc7"`).
//!
//! Held to `rust/harness/graphics_tap.py`. The codecs are `hokace-codecs`' (the native ones the
//! Python runs when `hok_codecs` and `hok_astc` are built); the ASTC encoder is one process-wide
//! `AstcEncoder`, because upstream's first block sets a quirk for the whole process, so bytes agree
//! when the calls run in the app's order. `block_scan.stale_blocks` is ported here as written; the
//! Python's small-input encode cache only saves time and is left out.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use hokace_codecs::astc_encode::AstcEncoder;
use hokace_codecs::{bc7, png, texture};
use indexmap::IndexMap;
use serde_json::{Map, Value};

use crate::languages::{self, ENGLISH};
use crate::pyos::{self, Call};
use crate::scan::PyError;
use crate::sprite_table::REGION_SPRITE_ASSETS;

pub const ASTC_FOOTPRINTS: [(usize, usize); 6] =
    [(4, 4), (5, 5), (6, 6), (8, 8), (10, 10), (12, 12)];
pub const PC_FORMATS: [&str; 2] = ["bc7", "rgba32"];
pub const CODECS: [&str; 2] = ["astc", "bc7"];

pub const ALIGNMENT_SEARCH: i64 = 16;
pub const ALIGNMENT_MAX_MEAN: f64 = 12.0;
pub const ALIGNMENT_MIN_GAIN: f64 = 0.75;
pub const ALIGNMENT_STEP_X: usize = 8;
pub const ALIGNMENT_STEP_ROWS: usize = 4;
pub const LABEL_MATCH_MEAN: f64 = 12.0;
pub const LABEL_PASSES: usize = 4;
pub const LABEL_TEXTURE_KEEP: i32 = 2;
pub const BLOCK_MATCH_MEAN: f64 = 6.0;
pub const BC7_MATCH_MEAN: f64 = 14.0;
pub const RESTORE_MATCH_MEAN: f64 = 12.0;
pub const SPRITE_ART: &str = "sprites";

/// `MISSING_METADATA`: the six bare map banners, keyed by the catalog's uppercase hash.
pub const MISSING_METADATA: [(&str, (&str, usize, usize)); 6] = [
    ("04D47725DE379AD7", ("rgba32", 568, 70)),
    ("078D65B9906EAB4B", ("rgba32", 568, 70)),
    ("6A7F8C75A66ADE07", ("rgba32", 568, 70)),
    ("CAB4D44F77EE39BD", ("rgba32", 568, 70)),
    ("D2317B3C316126EE", ("rgba32", 568, 70)),
    ("EA2F803D955BE24F", ("rgba32", 568, 70)),
];

/// `DEVICE_REVISIONS`: device hash -> the catalog hash whose edit it carries.
pub const DEVICE_REVISIONS: [(u64, u64); 129] = [
    (0x9627_47E1_E5B7_3A93, 0x884E_0B45_81F4_7CF7),
    (0xC71F_EF8D_6BE0_3BBF, 0x89C7_71EC_FCDC_7FBE),
    (0x29B6_B172_4CC2_8DE0, 0x197C_C539_3D16_E3CB),
    // S2 (2.0.1.2) card faction bands in Android package 15.
    // Central Plains
    (0x02CB_5850_C1A0_91C2, 0x0C59_E242_3375_9210),
    (0x0767_A24B_A426_42B9, 0x0C59_E242_3375_9210),
    (0x0FAF_6D65_EDF7_6117, 0x87E7_2EF9_3983_B00B),
    (0x1BE5_FC8D_48A5_EEBF, 0xFFED_55F7_119B_ACC5),
    (0x1D6D_8BF2_24D6_A6E0, 0xFFED_55F7_119B_ACC5),
    (0x215D_36EB_E51E_15D9, 0x0C59_E242_3375_9210),
    (0x37F2_39DA_3300_0E88, 0x20E1_6258_6CD0_C14A),
    (0x399D_2953_4F13_67A1, 0x03E4_6A78_7872_0EAA),
    (0x39ED_BA9D_27AD_E52F, 0x0C59_E242_3375_9210),
    (0x3CD7_43FC_38D5_2A2E, 0x0C59_E242_3375_9210),
    (0x3D6D_492E_C796_BEBC, 0x963D_929A_8D0F_5B48),
    (0x47C6_9B25_5478_1E57, 0x6DD3_4823_A7E9_9791),
    (0x4CCB_1B61_AE16_9613, 0xC22D_875F_8214_ACAD),
    (0x4EFA_18EB_E224_7B59, 0x0C59_E242_3375_9210),
    (0x512A_6796_0E0B_9D44, 0x2317_76AC_8B92_F8FE),
    (0x5639_5F49_4B10_D97B, 0xC76A_D003_588E_69F1),
    (0x5702_6F4C_65A6_30DE, 0x70C0_E3AB_1A79_BA19),
    (0x5D63_6B8F_F802_05FD, 0x4753_0E67_9B68_1ED5),
    (0x5D76_D174_565C_3C26, 0x0C59_E242_3375_9210),
    (0x6566_3B68_2484_773A, 0x0C59_E242_3375_9210),
    (0x7DFD_2C8B_96E3_6579, 0x0C59_E242_3375_9210),
    (0x896B_21B3_5D13_E401, 0xFFED_55F7_119B_ACC5),
    (0x920D_B913_234C_2461, 0x0C59_E242_3375_9210),
    (0x97EE_7677_16B3_5F45, 0xFFED_55F7_119B_ACC5),
    (0x9852_84E4_E544_A136, 0xD28D_A0F9_C3AA_B70B),
    (0x9C41_A109_1F23_BEBB, 0x0C59_E242_3375_9210),
    (0x9F34_AF03_A0A9_5571, 0x0C59_E242_3375_9210),
    (0xA1A7_F109_B209_BFBB, 0x0C59_E242_3375_9210),
    (0xA89C_7B12_1669_6540, 0x4E2F_D980_2911_F292),
    (0xB0AA_2572_C03E_2160, 0x0C59_E242_3375_9210),
    (0xB5C2_4C21_7F8C_1653, 0x70C0_E3AB_1A79_BA19),
    (0xB996_6186_077C_8BD4, 0x0C59_E242_3375_9210),
    (0xB9EE_F245_4634_73F7, 0xD42C_6F7D_88BD_F18F),
    (0xBDCD_3289_9FC1_523B, 0xFE3A_EC8E_31A8_C7DC),
    (0xBE19_9C72_9809_7160, 0xFFED_55F7_119B_ACC5),
    (0xBEB4_F450_C2BF_6842, 0x4A40_391F_6A5D_B8ED),
    (0xCD90_3475_3669_C207, 0x20E1_6258_6CD0_C14A),
    (0xDD9E_4EA9_9AC5_F15B, 0x8F1D_CE37_26F6_D585),
    (0xE4C6_9A6F_B286_51DD, 0xDEE9_624D_CA61_EAFF),
    (0xEA0B_68CA_3F3D_4198, 0x20E1_6258_6CD0_C14A),
    (0xF551_2C6B_6673_9159, 0xC60A_2719_1D58_D72B),
    // Mecha
    (0xA6E5_5942_8D89_0910, 0x4881_EA52_49D5_1600),
    (0xB6AE_7DC3_6821_0431, 0x44FE_ED9A_265A_F448),
    // Riverlands
    (0x2076_C7B2_C1EF_0C20, 0x8FD5_64AC_DDFE_B97E),
    (0x20EA_B553_559C_90A1, 0x70FB_EC77_20E7_F4C5),
    (0x332B_5DDE_708D_2F8C, 0x531E_BFF4_9BEA_EA26),
    (0x437D_1CFE_DF1E_28EC, 0x11FC_277A_923F_AC68),
    (0x5670_6A6A_7D9E_1F78, 0x13A1_B8C3_ADDC_2DB1),
    (0x7FB5_3579_3BFA_588B, 0x9F30_0D17_D328_54E5),
    (0x85CB_2221_C86F_7153, 0xE77E_8539_B5E0_58CB),
    (0x8D4D_C6E9_D352_1D1B, 0x9F30_0D17_D328_54E5),
    (0x99B8_323D_21B8_7CCF, 0xC99A_8889_E900_C53B),
    (0xA74B_45BE_0600_40AC, 0x884E_0B45_81F4_7CF7),
    (0xACD1_3F86_6D8B_DA54, 0x13A1_B8C3_ADDC_2DB1),
    (0xB5A9_A5D5_6B3E_0567, 0x7E41_737C_2B11_1FAE),
    (0xC0F3_E956_C752_1684, 0xA723_CFDA_30A3_0B88),
    (0xD0B3_D6B5_49CE_E747, 0x9F30_0D17_D328_54E5),
    (0xDB06_B65E_CCEE_4E0C, 0x43FE_5B7D_E460_1A0F),
    (0xE027_DD45_3BF6_4AF7, 0x884E_0B45_81F4_7CF7),
    (0xE271_33A8_6837_727A, 0x8074_D2D4_94A4_20C6),
    (0xEEB3_F41C_22CA_2B8E, 0xC6E7_2A32_93DF_8E20),
    (0xF0F1_6445_C164_D1F7, 0x0ED1_A92C_8F03_C37E),
    // Sunset
    (0x0D29_B7D9_C1F0_54EB, 0x4053_A003_4244_8671),
    (0x10AA_1F70_9395_76A2, 0x543F_0503_DE48_7A71),
    (0x1739_2FB9_7F0E_9FCB, 0xB02E_8D8F_8D39_DDFD),
    (0x1A23_A385_5A3B_23B7, 0xB0AA_C8D3_7AD9_3AA1),
    (0x2232_1978_FA40_9B2A, 0x512E_7571_E2E4_5C03),
    (0x357E_4155_5B8A_80E7, 0xB7B2_C15B_27F1_1129),
    (0x3885_7630_13FF_F0E2, 0xF25E_12D7_A257_8B25),
    (0x4233_1BA9_529B_855B, 0x89C7_71EC_FCDC_7FBE),
    (0x548E_542A_B5D5_D4B8, 0x38C9_9581_82E3_7B33),
    (0x6216_2A0D_CF6A_C13F, 0x158B_F992_FE88_5FC0),
    (0xAD22_E5BD_FB62_13CF, 0x89C7_71EC_FCDC_7FBE),
    (0xCF15_E55A_5284_D588, 0xF40D_2DA2_156D_B830),
    (0xD8E5_2348_E29B_AF5A, 0xF61F_C299_B088_5EAB),
    (0xDEF6_2958_B314_704A, 0xC371_1786_A460_0DD4),
    (0xEDD3_66EE_ED19_417C, 0x6755_D630_BB60_71E2),
    // The First Lands
    (0x110A_5427_0415_C915, 0xC2DD_24B9_5B71_DACB), // Daji
    (0x2C81_23D6_9630_EF84, 0xE874_96FE_0CEC_BC6C),
    (0x850B_21E3_4C26_37D1, 0xE874_96FE_0CEC_BC6C),
    (0xA2DF_7D73_FE3A_C141, 0xE874_96FE_0CEC_BC6C),
    (0xB91C_DC67_3492_2455, 0xE874_96FE_0CEC_BC6C),
    (0xC9AE_CCCC_FF0F_F05E, 0xE874_96FE_0CEC_BC6C),
    (0xCB8C_1854_C393_9CC6, 0xE874_96FE_0CEC_BC6C),
    (0xD5B5_1BA1_8872_33D3, 0xE874_96FE_0CEC_BC6C),
    (0xDCF1_98E6_119C_FB74, 0xE874_96FE_0CEC_BC6C),
    // Three Kingdoms
    (0x0933_09A3_F1D2_3311, 0x7C9F_A82F_38C7_AB9D),
    (0x15BA_7683_C113_7EF1, 0x3839_A664_7C07_C336),
    (0x1F9E_5A22_C0D0_2830, 0x441D_3376_907B_7DE4),
    (0x2019_D41C_4EFE_C50E, 0x747A_5F24_462C_A4F6),
    (0x25BA_AFCD_8678_067F, 0xC812_F155_72D6_60E7),
    (0x2F04_9C15_0EB5_9BA7, 0x9DA1_4818_A045_518A), // Lady Sun
    (0x3717_25B1_FA90_A5C3, 0x086E_FD93_B4AE_30E1),
    (0x41D9_4F69_B12D_279B, 0xA63E_F9B1_F2CE_7443),
    (0x5118_AD58_8D0C_604A, 0xC963_D995_F163_C527),
    (0x6A50_B92C_24D2_BFFE, 0x086E_FD93_B4AE_30E1),
    (0x7A73_5B84_CC3B_8496, 0x086E_FD93_B4AE_30E1),
    (0x9579_6FAB_1275_4E99, 0x682C_6654_6C26_EB46),
    (0x9DE7_4D31_57B9_58C3, 0x086E_FD93_B4AE_30E1),
    (0xA7A2_8500_F0E0_CF92, 0x1977_C0CF_F09F_B03D),
    (0xC1C9_A5EC_2B42_663E, 0xDEB0_BA5C_FDF3_784E),
    (0xD2AD_3FBF_622A_8A0D, 0xBA21_C94A_F304_AF98),
    (0xD72A_6B76_BB8B_90E4, 0x197C_C539_3D16_E3CB),
    (0xD822_EE0E_F49A_6FDC, 0x80A6_AC19_2E25_492B),
    (0xF529_1101_560C_C4B3, 0x197C_C539_3D16_E3CB),
    (0xF680_0942_7A41_8110, 0x96EB_2DA2_BDE0_CA30),
    // Zhulu Plateau
    (0x0708_3369_C92A_0A9B, 0x091E_0F0F_1720_ACFD),
    (0x1785_1988_A3FC_CA9A, 0x0907_A5EA_8E2D_8378),
    (0x4523_2AF6_5D14_7764, 0x729B_BE12_F1F3_2640),
    (0x4E89_240C_00FA_801E, 0x0278_0C41_E529_3373),
    (0x5D2A_EEB3_0A4A_2081, 0x091E_0F0F_1720_ACFD),
    (0x5FC9_E37D_3EAA_348F, 0xB1AE_E43D_40A3_E84F),
    (0x7283_8633_DC3A_3681, 0x58C8_8132_E223_7BA0),
    (0x7B65_3DCF_8D0C_A83D, 0x7506_5343_7975_F831),
    (0x8249_69E5_01CF_6D17, 0x87C6_51E9_10C7_869B),
    (0x97D4_4501_DC75_BAB3, 0xF6C8_3FEB_FD9A_BDD9),
    (0x98CF_5D35_67F2_0BC7, 0x0907_A5EA_8E2D_8378),
    (0xB70C_B3FA_FB3C_A368, 0x091E_0F0F_1720_ACFD),
    (0xC875_5CDD_AAC9_5D6F, 0xF779_868E_E4DD_94DC),
    (0xCDC6_EA17_03ED_9265, 0x091E_0F0F_1720_ACFD),
    (0xE83F_4F20_97FA_5372, 0x736A_875F_D4F4_1DAD),
    (0xED40_A771_56B5_C083, 0x9D73_6387_745E_C6F5),
    (0xEDBA_9493_CDAD_7761, 0x6C02_F29A_29A4_6CC8),
    (0xEF68_C92D_898B_C45F, 0x9E7F_6AF9_D3B7_4C8B),
    (0xF102_2AB5_0674_87C7, 0x2732_A6BB_2B64_0B89),
    (0xF7A1_0993_8348_D261, 0x0278_0C41_E529_3373),
];

/// `ATLAS_LABELS`: the sprites each atlas draws from this repo's art (names only; the wording is in
/// the Python). Sprites per atlas, matching `ATLAS_WORDING`.
pub fn atlas_labels(texture: &str) -> &'static [&'static str] {
    match texture {
        "13C19E4E4486B31C" => &[
            "Image_410780920",
            "Image_920603129",
            "Image_1527400645",
            "Image_819182928",
            "Image_60939393",
            "Image_191298207",
        ],
        "0B4DA7A85D27E87A" => &[
            "Image_608660137",
            "Image_1014755469",
            "Image_619949291",
            "Image_336894947",
            "Image_1654187633",
            "Image_15320793",
            "Image_1758425074",
            "Image_963511269",
            "Image_1771257742",
            "Image_292161172",
            "Image_51264393",
            "Image_640166584",
            "Image_1172291315",
            "Image_1145440144",
            "Image_347002481",
            "Image_35289587",
            "Image_294352053",
            "Image_556948639",
            "Image_578928937",
            "Image_227256137",
            "Image_1183072799",
            "Image_123291907",
            "Image_1895375504",
            "Image_1416583751",
            "Image_1003624714",
            "Image_1554394989",
            "Image_1012260797",
            "Image_13884294",
            "Image_2140060307",
            "Image_68423477",
            "Image_753932360",
            "Image_115131202",
        ],
        "C9F49510F2F67402" => &["Image_2023783232", "Image_1495219937"],
        "E86DF43167CA2143" => &[
            "Image_1495219937",
            "Image_1015699062",
            "Image_1065242058",
            "Image_1109572705",
            "Image_627570639",
        ],
        "8DDCE9D259B27700" => &[
            "Image_616248075",
            "Image_634535985",
            "Image_751154642",
            "Image_1172927136",
            "Image_1350001395",
            "Image_1520351861",
            "Image_1971364952",
            "Image_2058140584",
        ],
        _ => &[],
    }
}

/// `ATLAS_LABELS` with their wording, in each atlas's order. The Secret Technique slice is `TITLES`
/// and its first entry (`Image_608660137`) is the title's index lookup.
pub const ATLAS_WORDING: &[(&str, &[(&str, &str)])] = &[
    (
        "13C19E4E4486B31C",
        &[
            ("Image_410780920", "MY SKINS"),
            ("Image_920603129", "TOTAL PROFIT"),
            ("Image_1527400645", "ACHIEVEMENT POINTS"),
            ("Image_819182928", "TOP CHESSPLAYERS"),
            ("Image_60939393", "TOTAL COLLECTION"),
            ("Image_191298207", "ACHIEVEMENT POINTS"),
        ],
    ),
    ("0B4DA7A85D27E87A", SECRET_TITLES),
    (
        "C9F49510F2F67402",
        &[
            ("Image_2023783232", "START GAME"),
            ("Image_1495219937", "SUPER WEEKEND"),
        ],
    ),
    (
        "E86DF43167CA2143",
        &[
            ("Image_1495219937", "SUPER WEEKEND"),
            ("Image_1015699062", "CONTINUE GAME"),
            ("Image_1065242058", "CANCEL READY"),
            ("Image_1109572705", "RANK MISMATCH"),
            ("Image_627570639", "MATCHING"),
        ],
    ),
    (
        "8DDCE9D259B27700",
        &[
            ("Image_616248075", "Exclusive Idle Animation"),
            ("Image_634535985", "Exclusive Skill Card Art"),
            ("Image_751154642", "Exclusive Pre-Battle Performance"),
            ("Image_1172927136", "Exclusive Shutdown Announcement"),
            ("Image_1350001395", "Exclusive Attack Effect"),
            ("Image_1520351861", "Exclusive Win Streak Announcement"),
            ("Image_1971364952", "Exclusive Elimination Effect"),
            ("Image_2058140584", "Exclusive Teleport Effect"),
        ],
    ),
];

/// The Secret Technique titles (`TITLES` in atlas_sprites), in `ATLAS_WORDING` order.
pub const SECRET_TITLES: &[(&str, &str)] = &[
    ("Image_608660137", "SYMPHONY OF TIDES"),
    ("Image_1014755469", "ETERNAL TIME LOOP"),
    ("Image_619949291", "SUPER GACHA MACHINE"),
    ("Image_336894947", "HARNESS MOMENTUM"),
    ("Image_1654187633", "ULTIMATE TREASURE IS HERE"),
    ("Image_15320793", "PARANORMAL DETECTION MOD"),
    ("Image_1758425074", "MAGICAL DEERIE: RESONANCE"),
    ("Image_963511269", "MYRIAD MIRRORS"),
    ("Image_1771257742", "MAGICAL DEERIE: HEAVY ARMOR"),
    ("Image_292161172", "MAGICAL DEERIE: DEVOTION"),
    ("Image_51264393", "MAGICAL DEERIE: TWIN"),
    ("Image_640166584", "MAGICAL DEERIE: TAUNT"),
    ("Image_1172291315", "DEEP FREEZE"),
    ("Image_1145440144", "MAPLE STEPS: AFTERGLOW"),
    ("Image_347002481", "MAPLE STEPS: CHARGE"),
    ("Image_35289587", "MAPLE STEPS: EVOLUTION"),
    ("Image_294352053", "WEAPON MODIFICATION"),
    ("Image_556948639", "MAPLE STEPS: REBIRTH"),
    ("Image_578928937", "MAPLE STEPS: FLOW"),
    ("Image_227256137", "BUNNY'S BLESSING"),
    ("Image_1183072799", "PUFFERFISH BACKPACK"),
    ("Image_123291907", "CONSTRUCT UPGRADE"),
    ("Image_1895375504", "DREAM ILLUSION"),
    ("Image_1416583751", "MAKE IT MY WAY"),
    ("Image_1003624714", "MOMENT OF SANCTIFICATION"),
    ("Image_1554394989", "TAOTIE APOCALYPSE"),
    ("Image_1012260797", "FATE'S FAVOR"),
    ("Image_13884294", "HEART'S GRAVITY"),
    ("Image_2140060307", "ULTIMATE DECREE"),
    ("Image_68423477", "FRIENDS GALORE"),
    ("Image_753932360", "TIME LOOP"),
    ("Image_115131202", "JING HONG DIAO"),
];

/// Art exceptions, matching `GREY_LABELS` / `SHADED_LABELS` in tools/mobile_graphics.py.
pub const GREY_LABELS: &[&str] = &["Image_1109572705"];
pub const SHADED_LABELS: &[&str] = &["Image_191298207"];

/// `LABEL_ATLASES`: hash -> (width, height).
pub const LABEL_ATLASES: [(u64, (usize, usize)); 2] = [
    (0x0B4D_A7A8_5D27_E87A, (1024, 1024)),
    // UIResources/Lord/Atlas/LordAtlas, baked skin-feature labels.
    (0x8DDC_E9D2_59B2_7700, (1024, 1024)),
];
/// `LABEL_TEXTURES`: hash -> (width, height, name).
/// Keep in sync with `tools/mobile_graphics.py` for the native PC renderer.
pub const LABEL_TEXTURES: [(u64, (usize, usize, &str)); 27] = [
    (0xA71C_734D_3EFA_FBFF, (372, 102, "start_game")),
    // S2 GameCenter room buttons.
    (0x4E75_1D42_1104_6310, (445, 120, "start_game")),
    (0x988B_DA9F_AB37_7FED, (445, 120, "start_game")),
    (0xE7F2_AF42_8543_D390, (445, 120, "start_match")),
    (0x1729_A033_67A7_2F81, (445, 120, "cancel_match")),
    (0x1B80_ABF0_0287_EAA2, (445, 120, "waiting_to_start")),
    (0x20CD_DE5F_32C8_642D, (445, 120, "super_weekend")),
    (0x5654_7E55_F6B3_6DE7, (445, 120, "waiting_for_players")),
    (0x90B9_061A_36D8_79C8, (445, 120, "start_training")),
    (0xC596_D1E6_E63B_9AF4, (445, 120, "battle_training")),
    (0xD9CF_45B5_BB45_72C7, (445, 120, "ready_up")),
    (0x0256_CEBD_40F4_574F, (445, 120, "confirm_choice")),
    // S2 UICommonRightBottom lobby buttons.
    (0x0D58_16D5_C889_3667, (380, 120, "start_game")),
    (0x23E4_FDE2_7B9D_CFF0, (380, 120, "start_game")),
    (0xDD01_E765_D992_CE97, (380, 120, "start_match")),
    (0x7D5B_5371_4F67_3C03, (380, 120, "cancel_match")),
    (0x90CD_CC9C_D3CB_160E, (380, 120, "waiting_to_start")),
    (0x8415_6563_72C8_EA51, (380, 120, "super_weekend")),
    (0xC2E3_BF9E_D1A0_EC4C, (380, 120, "waiting_for_players")),
    (0x774D_6796_B06C_3444, (380, 120, "start_training")),
    (0x606D_7D57_EE71_A525, (380, 120, "battle_training")),
    (0x6436_802F_44F8_FD1D, (380, 120, "ready_up")),
    (0x62F1_DDD9_46B0_4CEB, (380, 120, "confirm_choice")),
    (0xB489_EB91_4A80_19A3, (380, 120, "continue_game")),
    (0x2AAD_E146_401A_9E14, (380, 120, "cancel_ready")),
    (0xB707_8959_E763_5A6B, (380, 120, "rank_mismatch")),
    (0xD92B_A85D_3659_5AEF, (380, 120, "matching")),
];

pub fn label_atlas_size(hash: u64) -> Option<(usize, usize)> {
    LABEL_ATLASES
        .iter()
        .find(|(h, _)| *h == hash)
        .map(|(_, size)| *size)
}

pub fn label_texture_size(hash: u64) -> Option<(usize, usize, &'static str)> {
    LABEL_TEXTURES
        .iter()
        .find(|(h, _)| *h == hash)
        .map(|(_, size)| *size)
}

/// A device sprite table: name -> top-down `(x0, y0, x1, y1)`, in the table's order.
pub type Sprites = IndexMap<String, [i64; 4]>;
/// Sprite name -> top-down RGBA art.
pub type Art = IndexMap<String, Vec<u8>>;
/// A catalog graphic record.
pub type Graphic = Map<String, Value>;

fn value_error(message: impl Into<String>) -> PyError {
    PyError::value(message)
}

fn codec_error(message: String) -> PyError {
    value_error(message)
}

static ENCODER: LazyLock<Mutex<AstcEncoder>> = LazyLock::new(|| {
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    Mutex::new(AstcEncoder::new(threads))
});

/// `catalog_graphics(graphics)`: plus each edit's device revision, keyed by the device's hash.
pub fn catalog_graphics(graphics: &IndexMap<i128, Graphic>) -> IndexMap<i128, Graphic> {
    let mut merged = graphics.clone();
    for (device, catalog) in DEVICE_REVISIONS {
        if let Some(graphic) = graphics.get(&i128::from(catalog)) {
            merged
                .entry(i128::from(device))
                .or_insert_with(|| graphic.clone());
        }
    }
    merged
}

/// `oodle_stored(raw)`: <raw> as uncompressed Oodle blocks.
pub fn oodle_stored(raw: &[u8]) -> Vec<u8> {
    hokace_oodle::encode_stored(raw)
}

/// `oodle_decompress(payload, raw_size)`.
pub fn oodle_decompress(payload: &[u8], raw_size: usize) -> Result<Vec<u8>, PyError> {
    hokace_oodle::decode(payload, raw_size).map_err(|error| value_error(format!("{error:?}")))
}

/// `astc_layout(raw_size, width, height)`.
pub fn astc_layout(raw_size: usize, width: usize, height: usize) -> Option<(usize, usize)> {
    ASTC_FOOTPRINTS
        .into_iter()
        .find(|&(bx, by)| width.div_ceil(bx) * height.div_ceil(by) * 16 == raw_size)
}

fn ints(value: &Value) -> Vec<i64> {
    value
        .as_array()
        .map(|items| items.iter().map(|v| v.as_i64().unwrap_or(0)).collect())
        .unwrap_or_default()
}

/// `label_rows(graphic, height)`: the label's rows in the bottom-up payload buffer.
pub fn label_rows(graphic: &Graphic, height: i64) -> Option<(i64, i64)> {
    let label = graphic.get("label_box").filter(|b| pyos::truthy(b))?;
    let label = ints(label);
    let (top, bottom) = (height - label[3], height - label[1]);
    if top >= bottom || top < 0 {
        return None;
    }
    Some((top, bottom))
}

/// `offset_layouts(raw_size, width, height)`: (device_height, bx, by).
pub fn offset_layouts(raw_size: usize, width: usize, height: usize) -> Vec<(usize, usize, usize)> {
    let mut layouts = Vec::new();
    for (bx, by) in ASTC_FOOTPRINTS {
        let blocks_x = width.div_ceil(bx);
        if blocks_x == 0 || !raw_size.is_multiple_of(blocks_x * 16) {
            continue;
        }
        let blocks_y = raw_size / (blocks_x * 16);
        let tallest = (blocks_y * by) as i64;
        let lowest = (blocks_y as i64 - 1) * by as i64 + 1;
        let height = height as i64;
        if lowest - ALIGNMENT_SEARCH <= height && height <= tallest + ALIGNMENT_SEARCH {
            layouts.push((tallest as usize, bx, by));
        }
    }
    layouts
}

fn byte(data: &[u8], at: usize) -> Result<i64, PyError> {
    data.get(at)
        .map(|&b| i64::from(b))
        .ok_or_else(|| PyError::new("IndexError", "index out of range"))
}

fn row_diff(
    left: &[u8],
    right: &[u8],
    width: usize,
    left_row: usize,
    right_row: usize,
) -> Result<f64, PyError> {
    let (left_at, right_at) = (left_row * width * 4, right_row * width * 4);
    let (mut total, mut count) = (0i64, 0i64);
    for x in (0..width * 4).step_by(ALIGNMENT_STEP_X * 4) {
        for channel in 0..3 {
            total +=
                (byte(left, left_at + x + channel)? - byte(right, right_at + x + channel)?).abs();
            count += 1;
        }
    }
    Ok(total as f64 / count as f64)
}

/// `align_rows(...)`: the offset putting catalog row y at device row y+offset, or None.
pub fn align_rows(
    catalog_rgba: &[u8],
    device_rgba: &[u8],
    width: usize,
    catalog_height: usize,
    device_height: usize,
    rows: (i64, i64),
) -> Result<Option<i64>, PyError> {
    let step = ALIGNMENT_STEP_ROWS;
    let mut compared: Vec<i64> = (0..rows.0.max(0)).step_by(step).collect();
    compared.extend((rows.1.max(0)..catalog_height as i64).step_by(step));
    let mut scored: Vec<(i64, f64)> = Vec::new();
    for offset in -ALIGNMENT_SEARCH..=ALIGNMENT_SEARCH {
        let (mut total, mut count) = (0.0f64, 0.0f64);
        for &y in &compared {
            let target = y + offset;
            if (0..device_height as i64).contains(&target) {
                total += row_diff(
                    catalog_rgba,
                    device_rgba,
                    width,
                    y as usize,
                    target as usize,
                )?;
                count += 1.0;
            }
        }
        scored.push((
            offset,
            if count != 0.0 {
                total / count
            } else {
                f64::INFINITY
            },
        ));
    }
    let usable: Vec<(i64, f64)> = scored
        .into_iter()
        .filter(|item| item.1 != f64::INFINITY)
        .collect();
    if usable.is_empty() {
        return Ok(None);
    }
    let mut best = usable[0];
    for &item in &usable[1..] {
        if item.1 < best.1 {
            best = item;
        }
    }
    let mut values: Vec<f64> = usable.iter().map(|item| item.1).collect();
    values.sort_by(f64::total_cmp);
    let median = values[usable.len() / 2];
    if best.1 > ALIGNMENT_MAX_MEAN || best.1 > ALIGNMENT_MIN_GAIN * median {
        return Ok(None);
    }
    Ok(Some(best.0))
}

fn label_diff(
    catalog_rgba: &[u8],
    device_rgba: &[u8],
    width: usize,
    device_height: usize,
    rows: (i64, i64),
    label: &[i64],
    offset: i64,
) -> Result<Option<f64>, PyError> {
    let stride = width as i64 * 4;
    let left = label[0] * 4;
    let length = (label[2] - label[0]) * 4;
    let (mut total, mut count) = (0i64, 0i64);
    for y in (rows.0..rows.1).step_by(2) {
        let target = y + offset;
        if !(0..device_height as i64).contains(&target) {
            return Ok(None);
        }
        let (source_at, target_at) = (y * stride + left, target * stride + left);
        for x in (0..length.max(0)).step_by(ALIGNMENT_STEP_X * 4) {
            for channel in 0..3 {
                total += (byte(catalog_rgba, (source_at + x + channel) as usize)?
                    - byte(device_rgba, (target_at + x + channel) as usize)?)
                .abs();
                count += 1;
            }
        }
    }
    Ok(if count != 0 {
        Some(total as f64 / count as f64)
    } else {
        None
    })
}

fn read_payload(catalog: &Path, name: &str) -> Result<Vec<u8>, PyError> {
    let path = languages::payload_path(catalog, name);
    fs::read(&path).map_err(|e| pyos::os_error(&e, Call::Crt, &[&path]))
}

fn payload_name(graphic: &Graphic) -> &str {
    graphic.get("payload").and_then(Value::as_str).unwrap_or("")
}

/// `bytearray[start:end] = value`, which inserts or shrinks when the lengths differ.
fn assign(data: &mut Vec<u8>, start: usize, end: usize, value: &[u8]) {
    crate::qts_relocate::assign(data, start as u64, end as u64, value);
}

fn slice(data: &[u8], start: usize, end: usize) -> &[u8] {
    let len = data.len();
    let start = start.min(len);
    &data[start..end.min(len).max(start)]
}

/// `splice_label(...)`: land the label on a device texture whose geometry moved, or None.
pub fn splice_label(
    mobile_raw: &[u8],
    graphic: &Graphic,
    catalog: &Path,
    width: usize,
    height: usize,
    fmt: &str,
) -> Result<Option<Vec<u8>>, PyError> {
    let Some(rows) = label_rows(graphic, height as i64) else {
        return Ok(None);
    };
    let label = ints(&graphic["label_box"]);
    let payload = read_payload(catalog, payload_name(graphic))?;
    let catalog_rgba = decode_pc(&payload, width, height, fmt)?;
    for (device_height, bx, by) in offset_layouts(mobile_raw.len(), width, height) {
        let mut device_rgba = decode_astc(mobile_raw, width, device_height, bx, by)?;
        let Some(offset) = align_rows(
            &catalog_rgba,
            &device_rgba,
            width,
            height,
            device_height,
            rows,
        )?
        else {
            continue;
        };
        let existing = label_diff(
            &catalog_rgba,
            &device_rgba,
            width,
            device_height,
            rows,
            &label,
            offset,
        )?;
        if existing.is_some_and(|mean| mean <= LABEL_MATCH_MEAN) {
            return Ok(Some(mobile_raw.to_vec()));
        }
        let mut touched: HashSet<(i64, i64)> = HashSet::new();
        let stride = width as i64 * 4;
        for y in rows.0..rows.1 {
            let target = y + offset;
            if !(0..device_height as i64).contains(&target) {
                return Ok(None);
            }
            let (source_at, target_at) =
                (y * stride + label[0] * 4, target * stride + label[0] * 4);
            let length = (label[2] - label[0]) * 4;
            let piece = slice(
                &catalog_rgba,
                source_at as usize,
                (source_at + length) as usize,
            )
            .to_vec();
            assign(
                &mut device_rgba,
                target_at as usize,
                (target_at + length) as usize,
                &piece,
            );
            for x in (label[0]..label[2]).step_by(bx) {
                touched.insert((x.div_euclid(bx as i64), target.div_euclid(by as i64)));
            }
        }
        let encoded = encode_astc(&device_rgba, width, device_height, bx, by)?;
        let blocks_x = width.div_ceil(bx) as i64;
        let mut out = mobile_raw.to_vec();
        for (block_x, block_y) in touched {
            let at = ((block_y * blocks_x + block_x) * 16) as usize;
            let piece = slice(&encoded, at, at + 16).to_vec();
            assign(&mut out, at, at + 16, &piece);
        }
        return Ok(Some(out));
    }
    Ok(None)
}

/// `encode_astc(rgba, width, height, bx, by)`.
pub fn encode_astc(
    rgba: &[u8],
    width: usize,
    height: usize,
    bx: usize,
    by: usize,
) -> Result<Vec<u8>, PyError> {
    let mut encoder = ENCODER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    encoder
        .encode(rgba, width as u32, height as u32, bx as u32, by as u32)
        .map_err(codec_error)
}

/// `decode_pc(raw, width, height, fmt)`: PC texture data -> RGBA8, bottom-up.
pub fn decode_pc(raw: &[u8], width: usize, height: usize, fmt: &str) -> Result<Vec<u8>, PyError> {
    texture::decode_pc(raw, width, height, fmt).map_err(codec_error)
}

/// `decode_astc(raw, width, height, bx, by)`.
pub fn decode_astc(
    raw: &[u8],
    width: usize,
    height: usize,
    bx: usize,
    by: usize,
) -> Result<Vec<u8>, PyError> {
    texture::decode_astc(raw, width, height, bx, by).map_err(codec_error)
}

fn py_int(value: Option<&Value>) -> Option<usize> {
    match value {
        None | Some(Value::Null) => Some(0),
        Some(Value::Number(n)) => n.as_u64().map(|v| v as usize),
        Some(Value::String(s)) => {
            if s.is_empty() {
                Some(0)
            } else {
                s.trim().parse().ok()
            }
        }
        Some(Value::Bool(b)) => Some(usize::from(*b)),
        _ => None,
    }
}

/// `_dimensions(graphic)`: width, height and format, with `MISSING_METADATA`'s fallback.
pub fn dimensions(graphic: &Graphic) -> (usize, usize, Option<String>) {
    let (Some(mut width), Some(mut height)) =
        (py_int(graphic.get("width")), py_int(graphic.get("height")))
    else {
        return (0, 0, None);
    };
    let mut fmt = graphic
        .get("format")
        .and_then(Value::as_str)
        .map(str::to_lowercase);
    if width == 0 || height == 0 || !fmt.as_deref().is_some_and(|f| PC_FORMATS.contains(&f)) {
        let hash = graphic.get("hash").and_then(Value::as_str).unwrap_or("");
        if let Some((_, (f, w, h))) = MISSING_METADATA.iter().find(|(key, _)| *key == hash) {
            (fmt, width, height) = (Some((*f).to_owned()), *w, *h);
        }
    }
    (width, height, fmt)
}

fn decode(raw: &[u8], width: usize, height: usize, codec: &str) -> Result<Vec<u8>, PyError> {
    if codec == "bc7" {
        decode_pc(raw, width, height, "bc7")
    } else {
        decode_astc(raw, width, height, 4, 4)
    }
}

fn ranges(graphic: &Graphic) -> Vec<(usize, usize)> {
    graphic
        .get("patch_ranges")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|r| {
                    (
                        r[0].as_u64().unwrap_or(0) as usize,
                        r[1].as_u64().unwrap_or(0) as usize,
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn apply_blocks(raw: &[u8], graphic: &Graphic, payload: &[u8]) -> Vec<u8> {
    let mut out = raw.to_vec();
    let mut cursor = 0;
    for (offset, length) in ranges(graphic) {
        let piece = slice(payload, cursor, cursor + length).to_vec();
        assign(&mut out, offset, offset + length, &piece);
        cursor += length;
    }
    out
}

fn port_blocks(mobile_raw: &[u8], graphic: &Graphic, payload: &[u8]) -> Result<Vec<u8>, PyError> {
    let mut out = mobile_raw.to_vec();
    let mut cursor = 0;
    for (offset, length) in ranges(graphic) {
        let row = slice(payload, cursor, cursor + length).to_vec();
        cursor += length;
        let blocks = length / 16;
        let rgba = decode_pc(&row, blocks * 4, 4, "bc7")?;
        let encoded = encode_astc(&rgba, blocks * 4, 4, 4, 4)?;
        assign(&mut out, offset, offset + length, &encoded);
    }
    Ok(out)
}

/// The filename stem of a PNG named `<prefix><stem>.png` (case-insensitive on Windows, matching
/// `glob`). `prefix` is expected in its canonical case (e.g. `Image_`); on Windows the match ignores
/// case. Returns `None` when the name does not match.
pub fn png_stem<'a>(filename: &'a str, prefix: &str) -> Option<&'a str> {
    let (stem, extension) = filename.rsplit_once('.')?;
    let ext_ok = if cfg!(windows) {
        extension.eq_ignore_ascii_case("png")
    } else {
        extension == "png"
    };
    let prefix_ok = if cfg!(windows) {
        stem.get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    } else {
        stem.starts_with(prefix)
    };
    (ext_ok && prefix_ok).then_some(stem)
}

/// The stem of a plain `.png` filename (`<name>.png`, case-insensitive extension on Windows). For a
/// dotfile like `.png` the whole filename is returned, matching `Path.file_stem` on Python.
pub fn png_name(filename: &str) -> Option<&str> {
    let (stem, extension) = filename.rsplit_once('.')?;
    let ext_ok = if cfg!(windows) {
        extension.eq_ignore_ascii_case("png")
    } else {
        extension == "png"
    };
    ext_ok.then_some(if stem.is_empty() { filename } else { stem })
}

/// `codec_backend.png_pixels(path, size)`: RGBA when the art has the expected size.
fn png_pixels(path: &Path, size: (i64, i64)) -> Result<Option<Vec<u8>>, PyError> {
    let data = fs::read(path).map_err(|e| pyos::os_error(&e, Call::Crt, &[path]))?;
    let (width, height, pixels) = png::decode_rgba(&data).map_err(codec_error)?;
    Ok(((i64::from(width), i64::from(height)) == size).then_some(pixels))
}

fn language_codes(catalog: &Path, blank: bool) -> Vec<&'static str> {
    let mut codes: Vec<&'static str> = Vec::new();
    let all = [languages::for_catalog(catalog).code, ENGLISH.code, ""];
    for code in all.into_iter().take(if blank { 3 } else { 2 }) {
        if !codes.contains(&code) {
            codes.push(code);
        }
    }
    codes
}

/// `atlas_art(catalog, texture, sprites)`: (labels, restorations), top-down RGBA each.
pub fn atlas_art(catalog: &Path, texture: &str, sprites: &Sprites) -> Result<(Art, Art), PyError> {
    let root = catalog
        .parent()
        .unwrap_or(Path::new(""))
        .join(SPRITE_ART)
        .join(texture);
    let codes = language_codes(catalog, true);
    let mut names: Vec<&str> = atlas_labels(texture).to_vec();
    names.sort_unstable();
    let labels: Vec<PathBuf> = names
        .iter()
        .map(|name| {
            codes
                .iter()
                .map(|code| {
                    let folder = root.join("labels");
                    let folder = if code.is_empty() {
                        folder
                    } else {
                        folder.join(code)
                    };
                    folder.join(format!("{name}.png"))
                })
                .find(|path| path.is_file())
                .unwrap_or_else(|| root.join("labels").join(format!("{name}.png")))
        })
        .collect();
    // `glob("Image_*.png")`, which matches without regard to case on Windows.
    let mut restore: Vec<PathBuf> = fs::read_dir(root.join("restore"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| png_stem(name, "Image_").is_some())
        })
        .collect();
    restore.sort();
    let mut art = (IndexMap::new(), IndexMap::new());
    for (found, paths) in [(&mut art.0, labels), (&mut art.1, restore)] {
        for path in paths {
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let Some(rect) = sprites.get(&stem) else {
                continue;
            };
            if !path.is_file() {
                continue;
            }
            if let Some(pixels) = png_pixels(&path, (rect[2] - rect[0], rect[3] - rect[1]))? {
                found.insert(stem, pixels);
            }
        }
    }
    Ok(art)
}

/// Top-down pixel arithmetic over a bottom-up texture.
struct Grid {
    width: i64,
    height: i64,
}

impl Grid {
    fn block_of(&self, x: i64, y: i64) -> i64 {
        (self.height - 1 - y).div_euclid(4) * (self.width / 4) + x.div_euclid(4)
    }

    fn at(&self, x: i64, y: i64) -> usize {
        ((self.height - 1 - y) * self.width * 4 + x * 4) as usize
    }
}

fn put4(target: &mut [u8], here: usize, source: &[u8], from: usize) -> Result<(), PyError> {
    let value = source
        .get(from..from + 4)
        .ok_or_else(|| PyError::new("IndexError", "index out of range"))?;
    target
        .get_mut(here..here + 4)
        .ok_or_else(|| PyError::new("IndexError", "index out of range"))?
        .copy_from_slice(value);
    Ok(())
}

/// `port_atlas(mobile_raw, graphic, catalog, sprites, codec)`: a regioned atlas edit ported sprite by
/// sprite at the device's own rects, or None.
pub fn port_atlas(
    mobile_raw: &[u8],
    graphic: &Graphic,
    catalog: &Path,
    sprites: &Sprites,
    codec: &str,
) -> Result<Option<Vec<u8>>, PyError> {
    port_atlas_with_encoder(
        mobile_raw,
        graphic,
        catalog,
        sprites,
        codec,
        &mut bc7::encode_block,
    )
}

/// Encodes one 4 by 4 block of RGBA pixels as BC7.
pub type Bc7Encoder<'a> = dyn FnMut(&[u8; 64]) -> Result<[u8; 16], String> + 'a;

/// Port a regioned atlas with a caller-supplied BC7 encoder.
pub fn port_atlas_with_encoder(
    mobile_raw: &[u8],
    graphic: &Graphic,
    catalog: &Path,
    sprites: &Sprites,
    codec: &str,
    encode_bc7: &mut Bc7Encoder<'_>,
) -> Result<Option<Vec<u8>>, PyError> {
    let (width, height, fmt) = dimensions(graphic);
    let payload_file = payload_name(graphic);
    if !CODECS.contains(&codec)
        || fmt.as_deref() != Some("bc7")
        || !payload_file.ends_with(".blocks")
        || width % 4 != 0
        || height % 4 != 0
        || astc_layout(mobile_raw.len(), width, height) != Some((4, 4))
    {
        return Ok(None);
    }
    let regions = graphic
        .get("regions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut moves: Vec<([i64; 4], [i64; 4])> = Vec::new();
    for region in &regions {
        let pc = ints(&region["box"]);
        let pc = [pc[0], pc[1], pc[2], pc[3]];
        let name = region.get("sprite").and_then(Value::as_str).unwrap_or("");
        let Some(&device) = sprites.get(name) else {
            continue;
        };
        if (device[2] - device[0], device[3] - device[1]) != (pc[2] - pc[0], pc[3] - pc[1]) {
            return Ok(None);
        }
        moves.push((pc, device));
    }
    let hash = graphic.get("hash").and_then(Value::as_str).unwrap_or("");
    let (labels, restorations) = atlas_art(catalog, hash, sprites)?;
    if moves.is_empty() && labels.is_empty() {
        return Ok(None);
    }
    if codec == "bc7" && moves.is_empty() {
        // The PC atlas dropped every catalog sprite. Its new labels have no old port to repair.
        return render_labels(
            mobile_raw,
            &labels,
            sprites,
            (width, height),
            codec,
            encode_bc7,
        )
        .map(Some);
    }
    let payload = read_payload(catalog, payload_file)?;
    if moves.len() == regions.len()
        && moves.iter().all(|(pc, d)| pc == d)
        && labels.is_empty()
        && restorations.is_empty()
    {
        return if codec == "bc7" {
            Ok(Some(apply_blocks(mobile_raw, graphic, &payload)))
        } else {
            port_blocks(mobile_raw, graphic, &payload).map(Some)
        };
    }
    let grid = Grid {
        width: width as i64,
        height: height as i64,
    };
    let (blocks_x, stride) = (width / 4, width * 4);
    let mut english = vec![0u8; width * height * 4];
    let mut damaged: BTreeSet<i64> = BTreeSet::new();
    let mut cursor = 0;
    for (offset, length) in ranges(graphic) {
        let (first, count) = (offset / 16, length / 16);
        let strip = decode_pc(
            slice(&payload, cursor, cursor + length),
            count * 4,
            4,
            "bc7",
        )?;
        cursor += length;
        let (raw_row, column) = ((first / blocks_x) * 4, (first % blocks_x) * 4);
        for row in 0..4 {
            let start = (raw_row + row) * stride + column * 4;
            let piece = slice(&strip, row * count * 16, (row + 1) * count * 16).to_vec();
            assign(&mut english, start, start + count * 16, &piece);
        }
        damaged.extend(first as i64..(first + count) as i64);
    }
    for (pc, _) in &moves {
        for y in pc[1]..pc[3] {
            for x in pc[0]..pc[2] {
                if !damaged.contains(&grid.block_of(x, y)) {
                    return Ok(None);
                }
            }
        }
    }
    let device_rgba = decode(mobile_raw, width, height, codec)?;
    let mut target = device_rgba.clone();
    let mut decided = vec![0u8; width * height];
    for &block in &damaged {
        let block = block as usize;
        let (raw_row, column) = ((block / blocks_x) * 4, (block % blocks_x) * 4);
        for row in raw_row..raw_row + 4 {
            let at = row * stride + column * 4;
            assign(&mut target, at, at + 16, &[0; 16]);
            assign(
                &mut decided,
                row * width + column,
                row * width + column + 4,
                &[1; 4],
            );
        }
    }
    let mut owned: HashSet<&str> = regions
        .iter()
        .filter_map(|r| r.get("sprite").and_then(Value::as_str))
        .collect();
    owned.extend(labels.keys().map(String::as_str));
    for (name, rect) in sprites {
        if owned.contains(name.as_str()) {
            continue;
        }
        let [x0, y0, x1, y1] = *rect;
        let mut inside = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                if damaged.contains(&grid.block_of(x, y)) {
                    inside.push((x, y));
                }
            }
        }
        if inside.is_empty() {
            continue;
        }
        let mut crop = restorations.get(name);
        if let Some(art) = crop
            && !same_art(art, &device_rgba, *rect, &damaged, &grid)?
        {
            crop = None;
        }
        for (x, y) in inside {
            let here = grid.at(x, y);
            match crop {
                None => {
                    put4(&mut target, here, &device_rgba, here)?;
                    decided[here / 4] = 0;
                }
                Some(art) => {
                    put4(
                        &mut target,
                        here,
                        art,
                        (((y - y0) * (x1 - x0) + x - x0) * 4) as usize,
                    )?;
                    decided[here / 4] = 1;
                }
            }
        }
    }
    draw_labels(&mut target, &mut decided, &labels, sprites, width, height);
    for (pc, device) in &moves {
        for dy in 0..pc[3] - pc[1] {
            for dx in 0..pc[2] - pc[0] {
                let here = grid.at(device[0] + dx, device[1] + dy);
                put4(&mut target, here, &english, grid.at(pc[0] + dx, pc[1] + dy))?;
                decided[here / 4] = 1;
            }
        }
    }
    let mut boxes: Vec<[i64; 4]> = labels.keys().map(|name| sprites[name]).collect();
    boxes.extend(moves.iter().map(|(_, d)| *d));
    let mut touched = damaged;
    touched.extend(box_blocks(&boxes, width, height));
    reencode(
        mobile_raw,
        &target,
        &device_rgba,
        &decided,
        &touched,
        width,
        codec,
        encode_bc7,
    )
    .map(Some)
}

/// `label_atlas(mobile_raw, texture, catalog, sprites, codec)`.
pub fn label_atlas(
    mobile_raw: &[u8],
    texture: &str,
    catalog: &Path,
    sprites: &Sprites,
    codec: &str,
) -> Result<Option<Vec<u8>>, PyError> {
    label_atlas_with_encoder(
        mobile_raw,
        texture,
        catalog,
        sprites,
        codec,
        &mut bc7::encode_block,
    )
}

/// Draw title labels with a caller-supplied BC7 encoder.
pub fn label_atlas_with_encoder(
    mobile_raw: &[u8],
    texture: &str,
    catalog: &Path,
    sprites: &Sprites,
    codec: &str,
    encode_bc7: &mut Bc7Encoder<'_>,
) -> Result<Option<Vec<u8>>, PyError> {
    let hash = u64::from_str_radix(texture, 16).map_err(|e| value_error(e.to_string()))?;
    let (width, height) =
        label_atlas_size(hash).ok_or_else(|| PyError::new("KeyError", hash.to_string()))?;
    if !CODECS.contains(&codec)
        || width % 4 != 0
        || height % 4 != 0
        || astc_layout(mobile_raw.len(), width, height) != Some((4, 4))
    {
        return Ok(None);
    }
    let (labels, _) = atlas_art(catalog, texture, sprites)?;
    let want: HashSet<&str> = atlas_labels(texture).iter().copied().collect();
    if labels.is_empty() || labels.keys().map(String::as_str).collect::<HashSet<_>>() != want {
        return Ok(None);
    }
    render_labels(
        mobile_raw,
        &labels,
        sprites,
        (width, height),
        codec,
        encode_bc7,
    )
    .map(Some)
}

fn render_labels(
    source: &[u8],
    labels: &Art,
    sprites: &Sprites,
    (width, height): (usize, usize),
    codec: &str,
    encode_bc7: &mut Bc7Encoder<'_>,
) -> Result<Vec<u8>, PyError> {
    let boxes: Vec<[i64; 4]> = labels.keys().map(|name| sprites[name]).collect();
    let touched = box_blocks(&boxes, width, height);
    let mut raw = source.to_vec();
    for _ in 0..LABEL_PASSES {
        let device_rgba = decode(&raw, width, height, codec)?;
        let (mut target, mut decided) = (device_rgba.clone(), vec![0u8; width * height]);
        draw_labels(&mut target, &mut decided, labels, sprites, width, height);
        let drawn = reencode(
            &raw,
            &target,
            &device_rgba,
            &decided,
            &touched,
            width,
            codec,
            encode_bc7,
        )?;
        if drawn == raw {
            break;
        }
        raw = drawn;
    }
    Ok(raw)
}

/// `label_texture_art(catalog, texture)`.
pub fn label_texture_art(catalog: &Path, texture: &str) -> Result<Option<Vec<u8>>, PyError> {
    let hash = u64::from_str_radix(texture, 16).map_err(|e| value_error(e.to_string()))?;
    let (width, height, name) =
        label_texture_size(hash).ok_or_else(|| PyError::new("KeyError", hash.to_string()))?;
    let labels = catalog
        .parent()
        .unwrap_or(Path::new(""))
        .join(SPRITE_ART)
        .join(texture)
        .join("labels");
    for code in language_codes(catalog, false) {
        let path = labels.join(code).join(format!("{name}.png"));
        if path.is_file() {
            return png_pixels(&path, (width as i64, height as i64));
        }
    }
    Ok(None)
}

/// `label_texture(raw, texture, catalog, codec)`.
pub fn label_texture(
    raw: &[u8],
    texture: &str,
    catalog: &Path,
    codec: &str,
) -> Result<Option<Vec<u8>>, PyError> {
    let hash = u64::from_str_radix(texture, 16).map_err(|e| value_error(e.to_string()))?;
    let (width, height, _) =
        label_texture_size(hash).ok_or_else(|| PyError::new("KeyError", hash.to_string()))?;
    let Some(art) = label_texture_art(catalog, texture)? else {
        return Ok(None);
    };
    if codec == "bc7" {
        if width % 4 != 0 || height % 4 != 0 || raw.len() != width * height {
            return Ok(None);
        }
        let labels = Art::from([(texture.to_owned(), art)]);
        let sprites = Sprites::from([(texture.to_owned(), [0, 0, width as i64, height as i64])]);
        return render_labels(
            raw,
            &labels,
            &sprites,
            (width, height),
            codec,
            &mut bc7::encode_block,
        )
        .map(Some);
    }
    let stride = width * 4;
    let rows: Vec<u8> = (0..height)
        .rev()
        .flat_map(|row| slice(&art, row * stride, (row + 1) * stride).to_vec())
        .collect();
    if codec == "rgba32" {
        return Ok((raw.len() == rows.len()).then_some(rows));
    }
    if codec != "astc" {
        return Ok(None);
    }
    let Some((bx, by)) = astc_layout(raw.len(), width, height) else {
        return Ok(None);
    };
    let new = encode_astc(&rows, width, height, bx, by)?;
    if new != raw {
        let (old, drawn) = (
            decode_astc(raw, width, height, bx, by)?,
            decode_astc(&new, width, height, bx, by)?,
        );
        let worst = old
            .iter()
            .zip(&drawn)
            .map(|(a, b)| (i32::from(*a) - i32::from(*b)).abs())
            .max();
        let Some(worst) = worst else {
            return Err(value_error("max() iterable argument is empty"));
        };
        if worst <= LABEL_TEXTURE_KEEP {
            return Ok(Some(raw.to_vec()));
        }
    }
    Ok(Some(new))
}

fn draw_labels(
    target: &mut Vec<u8>,
    decided: &mut Vec<u8>,
    labels: &IndexMap<String, Vec<u8>>,
    sprites: &Sprites,
    width: usize,
    height: usize,
) {
    let (width, height) = (width as i64, height as i64);
    for (name, pixels) in labels {
        let [x0, y0, x1, y1] = sprites[name];
        for y in y0..y1 {
            let row = (height - 1 - y) * width;
            let source = ((y - y0) * (x1 - x0) * 4) as usize;
            let piece = slice(pixels, source, source + ((x1 - x0) * 4) as usize).to_vec();
            assign(
                target,
                ((row + x0) * 4) as usize,
                ((row + x1) * 4) as usize,
                &piece,
            );
            assign(
                decided,
                (row + x0) as usize,
                (row + x1) as usize,
                &vec![1u8; (x1 - x0).max(0) as usize],
            );
        }
    }
}

fn box_blocks(boxes: &[[i64; 4]], width: usize, height: usize) -> BTreeSet<i64> {
    let (blocks_x, height) = (width as i64 / 4, height as i64);
    let mut touched = BTreeSet::new();
    for &[x0, y0, x1, y1] in boxes {
        for y in y0..y1 {
            let row = (height - 1 - y).div_euclid(4) * blocks_x;
            let mut x = x0 - x0.rem_euclid(4);
            while x < x1 {
                touched.insert(row + x.div_euclid(4));
                x += 4;
            }
        }
    }
    touched
}

/// `block_scan.premultiplied_diff`.
fn premultiplied_diff(left: &[u8], right: &[u8], at: usize) -> i64 {
    let (la, ra) = (i64::from(left[at + 3]), i64::from(right[at + 3]));
    let mut worst = (la - ra).abs();
    for channel in 0..3 {
        worst = worst.max(
            (i64::from(left[at + channel]) * la - i64::from(right[at + channel]) * ra).abs() / 255,
        );
    }
    worst
}

/// `block_scan.stale_blocks(target, device, decided, blocks, width, threshold)`.
pub fn stale_blocks(
    target: &[u8],
    device: &[u8],
    decided: &[u8],
    blocks: &[i64],
    width: usize,
    threshold: f64,
) -> Vec<i64> {
    let blocks_x = (width / 4) as i64;
    blocks
        .iter()
        .copied()
        .filter(|&block| {
            let (raw_row, column) = (
                block.div_euclid(blocks_x) * 4,
                block.rem_euclid(blocks_x) * 4,
            );
            let (mut total, mut count) = (0i64, 0i64);
            for row in raw_row..raw_row + 4 {
                for x in column..column + 4 {
                    let pixel = (row * width as i64 + x) as usize;
                    if decided[pixel] != 0 {
                        total += premultiplied_diff(target, device, pixel * 4);
                        count += 1;
                    }
                }
            }
            let mean = if count != 0 {
                total as f64 / count as f64
            } else {
                0.0
            };
            mean > threshold
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn reencode(
    mobile_raw: &[u8],
    target: &[u8],
    device_rgba: &[u8],
    decided: &[u8],
    touched: &BTreeSet<i64>,
    width: usize,
    codec: &str,
    encode_bc7: &mut Bc7Encoder<'_>,
) -> Result<Vec<u8>, PyError> {
    let (blocks_x, stride) = (width / 4, width * 4);
    let threshold = if codec == "bc7" {
        BC7_MATCH_MEAN
    } else {
        BLOCK_MATCH_MEAN
    };
    let blocks: Vec<i64> = touched.iter().copied().collect();
    let stale = stale_blocks(target, device_rgba, decided, &blocks, width, threshold);
    if stale.is_empty() {
        return Ok(mobile_raw.to_vec());
    }
    let mut out = mobile_raw.to_vec();
    if codec == "bc7" {
        for block in stale {
            let block = block as usize;
            let (raw_row, column) = ((block / blocks_x) * 4, (block % blocks_x) * 4);
            let mut pixels = [0u8; 64];
            for (i, row) in (raw_row..raw_row + 4).enumerate() {
                let start = row * stride + column * 4;
                pixels[i * 16..i * 16 + 16].copy_from_slice(&target[start..start + 16]);
            }
            let encoded = encode_bc7(&pixels).map_err(codec_error)?;
            assign(&mut out, block * 16, block * 16 + 16, &encoded);
        }
        return Ok(out);
    }
    let mut rows: IndexMap<usize, Vec<usize>> = IndexMap::new();
    for block in stale {
        let block = block as usize;
        rows.entry(block / blocks_x)
            .or_default()
            .push(block % blocks_x);
    }
    for (block_row, columns) in rows {
        let first = *columns.iter().min().unwrap_or(&0);
        let last = columns.iter().max().map_or(0, |m| m + 1);
        let mut strip = Vec::new();
        for row in block_row * 4..block_row * 4 + 4 {
            strip.extend_from_slice(slice(
                target,
                row * stride + first * 16,
                row * stride + last * 16,
            ));
        }
        let encoded = encode_astc(&strip, (last - first) * 4, 4, 4, 4)?;
        for column in columns {
            let block = block_row * blocks_x + column;
            let piece = slice(&encoded, (column - first) * 16, (column - first + 1) * 16).to_vec();
            assign(&mut out, block * 16, block * 16 + 16, &piece);
        }
    }
    Ok(out)
}

fn same_art(
    crop: &[u8],
    device: &[u8],
    rect: [i64; 4],
    damaged: &BTreeSet<i64>,
    grid: &Grid,
) -> Result<bool, PyError> {
    let [x0, y0, x1, y1] = rect;
    let (mut total, mut count) = (0i64, 0i64);
    for y in y0..y1 {
        for x in x0..x1 {
            if damaged.contains(&grid.block_of(x, y)) {
                continue;
            }
            let (crop_at, here) = (
                (((y - y0) * (x1 - x0) + x - x0) * 4) as usize,
                grid.at(x, y),
            );
            let (la, ra) = (byte(crop, crop_at + 3)?, byte(device, here + 3)?);
            let mut worst = (la - ra).abs();
            for c in 0..3 {
                worst = worst.max(
                    (byte(crop, crop_at + c)? * la - byte(device, here + c)? * ra).abs() / 255,
                );
            }
            total += worst;
            count += 1;
        }
    }
    Ok(count == 0 || total as f64 / count as f64 <= RESTORE_MATCH_MEAN)
}

fn region_atlas(hash: u64) -> bool {
    REGION_SPRITE_ASSETS.iter().any(|(atlas, _)| *atlas == hash)
}

/// `english_raw(mobile_raw, graphic, catalog, sprites)`: the Android texture with the English edit
/// applied, or None if unsupported.
pub fn english_raw(
    mobile_raw: &[u8],
    graphic: &Graphic,
    catalog: &Path,
    sprites: Option<&Sprites>,
) -> Result<Option<Vec<u8>>, PyError> {
    let (width, height, fmt) = dimensions(graphic);
    let Some(fmt) = fmt.filter(|f| PC_FORMATS.contains(&f.as_str())) else {
        return Ok(None);
    };
    if width == 0 || height == 0 {
        return Ok(None);
    }
    let hash_text = graphic
        .get("hash")
        .and_then(Value::as_str)
        .filter(|h| !h.is_empty())
        .unwrap_or("0");
    let hash = u64::from_str_radix(hash_text, 16).map_err(|_| {
        value_error(format!(
            "invalid literal for int() with base 16: {}",
            crate::catalog::py_repr(hash_text)
        ))
    })?;
    if region_atlas(hash) {
        return match sprites.filter(|s| !s.is_empty()) {
            Some(sprites) => port_atlas(mobile_raw, graphic, catalog, sprites, "astc"),
            None => Ok(None),
        };
    }
    let payload_file = payload_name(graphic);
    let Some((bx, by)) = astc_layout(mobile_raw.len(), width, height) else {
        if payload_file.ends_with(".assets") {
            return splice_label(mobile_raw, graphic, catalog, width, height, &fmt);
        }
        return Ok(None);
    };
    let payload = read_payload(catalog, payload_file)?;
    if payload_file.ends_with(".blocks") && fmt == "bc7" && (bx, by) == (4, 4) {
        return port_blocks(mobile_raw, graphic, &payload).map(Some);
    }
    if payload_file.ends_with(".blocks") {
        if fmt != "rgba32" {
            return Ok(None);
        }
        let mut rgba = decode_astc(mobile_raw, width, height, bx, by)?;
        let mut touched: BTreeMap<(usize, usize), ()> = BTreeMap::new();
        let mut cursor = 0;
        for (offset, length) in ranges(graphic) {
            let piece = slice(&payload, cursor, cursor + length).to_vec();
            assign(&mut rgba, offset, offset + length, &piece);
            cursor += length;
            for pixel in offset / 4..(offset + length).div_ceil(4) {
                touched.insert(((pixel % width) / bx, (pixel / width) / by), ());
            }
        }
        let encoded = encode_astc(&rgba, width, height, bx, by)?;
        let blocks_x = width.div_ceil(bx);
        let mut out = mobile_raw.to_vec();
        for (block_x, block_y) in touched.into_keys() {
            let at = (block_y * blocks_x + block_x) * 16;
            let piece = slice(&encoded, at, at + 16).to_vec();
            assign(&mut out, at, at + 16, &piece);
        }
        return Ok(Some(out));
    }
    let rgba = decode_pc(&payload, width, height, &fmt)?;
    encode_astc(&rgba, width, height, bx, by).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_follow_the_block_count() {
        assert_eq!(astc_layout(64 * 16, 32, 32), Some((4, 4)));
        assert_eq!(astc_layout(17, 32, 32), None);
        assert_eq!(
            offset_layouts(16 * 8 * 3, 32, 12),
            vec![(12, 4, 4), (24, 6, 6)]
        );
    }

    #[test]
    fn boxes_cover_their_blocks() {
        let touched = box_blocks(&[[2, 0, 6, 1]], 8, 8);
        assert_eq!(touched.into_iter().collect::<Vec<_>>(), vec![2, 3]);
    }

    #[test]
    fn png_stem_matches_prefixed_png_names() {
        assert_eq!(png_stem("Image_123.png", "Image_"), Some("Image_123"));
        assert_eq!(png_stem("Image_123.PNG", "Image_"), Some("Image_123"));
        assert_eq!(png_stem("image_123.png", "Image_"), Some("image_123"));
        assert_eq!(png_stem("Other_123.png", "Image_"), None);
        assert_eq!(png_stem("Image_123.jpg", "Image_"), None);
        assert_eq!(png_stem("Image_123", "Image_"), None);
        assert_eq!(png_stem(".png", "Image_"), None);
    }

    #[test]
    fn png_name_takes_any_png_stem() {
        assert_eq!(png_name("Image_123.png"), Some("Image_123"));
        assert_eq!(png_name("Image_123.PNG"), Some("Image_123"));
        assert_eq!(png_name("foo.bar.png"), Some("foo.bar"));
        assert_eq!(png_name(".png"), Some(".png"));
        assert_eq!(png_name("Image_123.jpg"), None);
        assert_eq!(png_name("Image_123"), None);
    }
}
