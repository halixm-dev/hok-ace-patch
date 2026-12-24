//! Apply measured S2 Lua 5.4 edits using offsets and hook bytes exported from Python.

use serde_json::Value;
use sha2::{Digest, Sha256};

pub(crate) const SIGNATURE: &[u8] = b"\x1bLua";

pub(crate) struct Script {
    sha256: Vec<u8>,
    edit: Edit,
    previous: Vec<Script>,
}

enum Edit {
    Filter,
    Rank,
    Splices(Vec<(usize, usize, Vec<u8>)>),
    Hook(Hook),
}

struct Hook {
    count_at: usize,
    code_at: usize,
    insert_at: usize,
    children_at: usize,
    debug_end: usize,
    count: Vec<u8>,
    instructions: Vec<u8>,
    prototype: Vec<u8>,
}

impl Script {
    pub(crate) fn from_generated(row: &Value) -> Self {
        let offset = |key: &str| {
            usize::try_from(row[key].as_u64().expect("Lua offset")).expect("offset fits usize")
        };
        let decode_bytes = |value: &Value| {
            let hex = value.as_str().expect("hex Lua bytes");
            (0..hex.len())
                .step_by(2)
                .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("hex byte"))
                .collect()
        };
        let bytes = |key: &str| decode_bytes(&row[key]);
        let edit = match row["kind"].as_str() {
            Some("filter") => Edit::Filter,
            Some("rank") => Edit::Rank,
            Some("splices") => Edit::Splices(
                row["splices"]
                    .as_array()
                    .expect("Lua splices")
                    .iter()
                    .map(|splice| {
                        let start = usize::try_from(splice[0].as_u64().expect("Lua splice start"))
                            .expect("offset fits usize");
                        let end = usize::try_from(splice[1].as_u64().expect("Lua splice end"))
                            .expect("offset fits usize");
                        (start, end, decode_bytes(&splice[2]))
                    })
                    .collect(),
            ),
            Some("hook") => Edit::Hook(Hook {
                count_at: offset("count_at"),
                code_at: offset("code_at"),
                insert_at: offset("insert_at"),
                children_at: offset("children_at"),
                debug_end: offset("debug_end"),
                count: bytes("count"),
                instructions: bytes("instructions"),
                prototype: bytes("hook"),
            }),
            _ => panic!("unknown generated S2 Lua edit"),
        };
        let previous = row
            .get("previous")
            .and_then(Value::as_array)
            .map(|entries| entries.iter().map(Self::from_generated).collect())
            .unwrap_or_default();
        Self {
            sha256: bytes("sha256"),
            edit,
            previous,
        }
    }

    pub(crate) fn rewrite(
        &self,
        raw: &[u8],
        general: impl FnOnce() -> Option<String>,
    ) -> Option<Vec<u8>> {
        let digest = Sha256::digest(raw);
        let target = std::iter::once(self)
            .chain(self.previous.iter())
            .find(|script| digest[..] == script.sha256)?;
        target.apply(raw, general)
    }

    fn apply(
        &self,
        raw: &[u8],
        general: impl FnOnce() -> Option<String>,
    ) -> Option<Vec<u8>> {
        match &self.edit {
            Edit::Filter => {
                let label = general()?;
                if label.is_empty() || label == "通用" || label.len() > 40 {
                    return None;
                }
                Some(replace_string(raw, "通用".as_bytes(), label.as_bytes()))
            }
            Edit::Rank => Some(replace_string(raw, b"%s%s", b"%s %s")),
            Edit::Splices(splices) => {
                let mut patched = Vec::with_capacity(raw.len());
                let mut cursor = 0;
                for (start, end, replacement) in splices {
                    patched.extend_from_slice(raw.get(cursor..*start)?);
                    patched.extend_from_slice(replacement);
                    cursor = *end;
                }
                patched.extend_from_slice(raw.get(cursor..)?);
                Some(patched)
            }
            Edit::Hook(hook) => hook.insert(raw),
        }
    }
}

fn short_string(value: &[u8]) -> Vec<u8> {
    let size = u8::try_from(value.len() + 1).expect("short Lua string");
    [&[0x04, 0x80 | size], value].concat()
}

fn replace_string(mut raw: &[u8], old: &[u8], new: &[u8]) -> Vec<u8> {
    let old = short_string(old);
    let new = short_string(new);
    let mut patched = Vec::with_capacity(raw.len());
    while let Some(at) = raw.windows(old.len()).position(|window| window == old) {
        patched.extend_from_slice(&raw[..at]);
        patched.extend_from_slice(&new);
        raw = &raw[at + old.len()..];
    }
    patched.extend_from_slice(raw);
    patched
}

/// Read a Lua 5.4 count and advance past it. The final base-128 digit has its high bit set.
fn read_size(raw: &mut &[u8]) -> Option<usize> {
    let mut value = 0;
    while let Some((&byte, rest)) = raw.split_first() {
        *raw = rest;
        value = (value << 7) | usize::from(byte & 0x7f);
        if byte & 0x80 != 0 {
            return Some(value);
        }
    }
    None
}

fn skip_name(raw: &mut &[u8]) -> Option<()> {
    let length = read_size(raw)?.saturating_sub(1);
    *raw = raw.get(length..)?;
    Some(())
}

fn upvalue_names(mut debug: &[u8]) -> Option<&[u8]> {
    let deltas = read_size(&mut debug)?;
    debug = debug.get(deltas..)?;
    for _ in 0..read_size(&mut debug)? {
        read_size(&mut debug)?; // absolute line pair
        read_size(&mut debug)?;
    }
    for _ in 0..read_size(&mut debug)? {
        skip_name(&mut debug)?;
        read_size(&mut debug)?; // first and last instruction for this local
        read_size(&mut debug)?;
    }
    let names = debug;
    for _ in 0..read_size(&mut debug)? {
        skip_name(&mut debug)?;
    }
    debug.is_empty().then_some(names)
}

impl Hook {
    fn insert(&self, raw: &[u8]) -> Option<Vec<u8>> {
        // Keep _ENV's name for the game's class library. The line and local offsets are now stale.
        let names = upvalue_names(raw.get(self.children_at + 1..self.debug_end)?)?;
        Some(
            [
                raw.get(..self.count_at)?,
                &self.count,
                raw.get(self.code_at..self.insert_at)?,
                &self.instructions,
                raw.get(self.insert_at..self.children_at)?,
                &[0x81], // one child prototype
                &self.prototype,
                &[0x80; 3], // empty line delta, absolute line and local tables
                names,
                raw.get(self.debug_end..)?,
            ]
            .concat(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sha256_hex(raw: &[u8]) -> String {
        Sha256::digest(raw)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    #[test]
    fn rewrite_matches_primary_previous_and_rejects_unknown_sha() {
        let primary_raw = [SIGNATURE, b"_v2_", &short_string(b"%s%s")].concat();
        let previous_raw = [SIGNATURE, b"_v1_", &short_string(b"%s%s")].concat();
        let unknown_raw = [SIGNATURE, b"_v0_", &short_string(b"%s%s")].concat();

        let script = Script::from_generated(&json!({
            "sha256": sha256_hex(&primary_raw),
            "kind": "rank",
            "previous": [
                {
                    "sha256": sha256_hex(&previous_raw),
                    "kind": "rank"
                }
            ]
        }));

        let expected_primary = [SIGNATURE, b"_v2_", &short_string(b"%s %s")].concat();
        let expected_previous = [SIGNATURE, b"_v1_", &short_string(b"%s %s")].concat();

        assert_eq!(script.rewrite(&primary_raw, || None), Some(expected_primary));
        assert_eq!(
            script.rewrite(&previous_raw, || None),
            Some(expected_previous)
        );
        assert_eq!(script.rewrite(&unknown_raw, || None), None);
    }
}
