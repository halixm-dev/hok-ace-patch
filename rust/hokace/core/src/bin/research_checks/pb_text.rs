//! Counterpart to `tools/research/check_pb_text.py`: parameterized protobuf string walker,
//! Config bin translation + resealing, and resource-token expansion.

use hokace_core::catalog::CatalogData;
use hokace_core::config_bin::{
    self, CHECKSUM_FIELD, DIGEST_FIELD, Field, INDEX_FIELD, ROW_FIELD, Value,
};
use hokace_core::extra_text;
use hokace_core::languages::RESOURCE_TOKENS;
use hokace_core::pb_text;
use hokace_core::resource_tokens;

use super::CheckResult;

fn require(ok: bool, message: impl Into<String>) -> CheckResult<()> {
    if !ok {
        return Err(message.into().into());
    }
    Ok(())
}

fn varint(value: u128) -> Vec<u8> {
    let mut out = Vec::new();
    config_bin::put_varint(value, &mut out);
    out
}

fn field_varint(field: u128, value: u128) -> Vec<u8> {
    [varint(field << 3), varint(value)].concat()
}

fn field_fixed64(field: u128, raw: &[u8; 8]) -> Vec<u8> {
    [varint((field << 3) | 1), raw.to_vec()].concat()
}

fn field_fixed32(field: u128, raw: &[u8; 4]) -> Vec<u8> {
    [varint((field << 3) | 5), raw.to_vec()].concat()
}

fn field_bytes(field: u128, payload: &[u8]) -> Vec<u8> {
    [
        varint((field << 3) | 2),
        varint(payload.len() as u128),
        payload.to_vec(),
    ]
    .concat()
}

fn field_str(field: u128, text: &str) -> Vec<u8> {
    field_bytes(field, text.as_bytes())
}

fn nested_msg(inner: &[u8]) -> Vec<u8> {
    let body = [field_bytes(9, b"\xff\xfe"), inner.to_vec()].concat();
    field_bytes(2, &body)
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn test_parameterized_predicate_and_transform() -> CheckResult<()> {
    let msg = [
        field_varint(1, 42),
        field_str(2, "keep_me"),
        field_str(3, "TAG:alpha"),
        field_fixed64(4, b"\x01\x02\x03\x04\x05\x06\x07\x08"),
        field_fixed32(5, b"\x0a\x0b\x0c\x0d"),
    ]
    .concat();
    let (out, changed) = pb_text::walk_strings(
        &msg,
        &mut |s| s.starts_with("TAG:"),
        &mut |s| Some(s.replace("TAG:", "EXPANDED:")),
        0,
    )
    .map_err(|e| format!("{e:?}"))?;
    require(changed == 1, format!("expected changed=1, got {changed}"))?;
    let expected = [
        field_varint(1, 42),
        field_str(2, "keep_me"),
        field_str(3, "EXPANDED:alpha"),
        field_fixed64(4, b"\x01\x02\x03\x04\x05\x06\x07\x08"),
        field_fixed32(5, b"\x0a\x0b\x0c\x0d"),
    ]
    .concat();
    require(
        out == expected,
        "parameterized walk_strings output mismatch",
    )
}

fn test_unchanged_passthrough_when_no_match_or_none() -> CheckResult<()> {
    let msg = [field_varint(1, 7), field_str(2, "plain ascii")].concat();
    let (out_no_match, changed_no_match) = pb_text::walk_strings(
        &msg,
        &mut |s| s.contains("TARGET"),
        &mut |_| Some("REPLACED".to_owned()),
        0,
    )
    .map_err(|e| format!("{e:?}"))?;
    require(
        out_no_match == msg && changed_no_match == 0,
        "no-match passthrough mismatch",
    )?;

    let (out_none, changed_none) = pb_text::walk_strings(&msg, &mut |_| true, &mut |_| None, 0)
        .map_err(|e| format!("{e:?}"))?;
    require(
        out_none == msg && changed_none == 0,
        "None transform passthrough mismatch",
    )?;

    let (out_same, changed_same) =
        pb_text::walk_strings(&msg, &mut |_| true, &mut |s| Some(s.to_owned()), 0)
            .map_err(|e| format!("{e:?}"))?;
    require(
        out_same == msg && changed_same == 0,
        "identity transform passthrough mismatch",
    )
}

fn test_nested_messages_and_depth_cap() -> CheckResult<()> {
    let leaf = [field_bytes(9, b"\xff\xfe"), field_str(1, "HIT:one")].concat();
    let mut msg15 = leaf.clone();
    for _ in 0..15 {
        msg15 = nested_msg(&msg15);
    }
    let (out15, changed15) = pb_text::walk_strings(
        &msg15,
        &mut |s| s.starts_with("HIT:"),
        &mut |_| Some("DONE".to_owned()),
        0,
    )
    .map_err(|e| format!("{e:?}"))?;
    require(
        changed15 == 1 && contains_bytes(&out15, b"DONE"),
        "depth 15 nested walk failed",
    )?;

    let mut msg20 = leaf;
    for _ in 0..20 {
        msg20 = nested_msg(&msg20);
    }
    let (out20, changed20) = pb_text::walk_strings(
        &msg20,
        &mut |s| s.starts_with("HIT:"),
        &mut |_| Some("DONE".to_owned()),
        0,
    )
    .map_err(|e| format!("{e:?}"))?;
    require(
        out20 == msg20 && changed20 == 0,
        "depth 20 should exceed depth cap and stay untouched",
    )
}

fn test_opaque_non_message_bytes_preserved() -> CheckResult<()> {
    let opaque = b"\xff\x00\xfe\x80\x81";
    let msg = [field_bytes(1, opaque), field_str(2, "HIT:ok")].concat();
    let (out, changed) = pb_text::walk_strings(
        &msg,
        &mut |s| s.starts_with("HIT:"),
        &mut |_| Some("REPLACED".to_owned()),
        0,
    )
    .map_err(|e| format!("{e:?}"))?;
    let expected = [field_bytes(1, opaque), field_str(2, "REPLACED")].concat();
    require(
        changed == 1 && out == expected,
        "opaque bytes preservation mismatch",
    )
}

fn test_invalid_wire_bytes_raise_not_message() -> CheckResult<()> {
    let bad_inputs: Vec<Vec<u8>> = vec![
        field_varint(0, 1),
        varint((1 << 3) | 3),
        b"\x08\x80".to_vec(),
        [varint((1 << 3) | 2), varint(99), b"abc".to_vec()].concat(),
    ];
    for (idx, bad) in bad_inputs.iter().enumerate() {
        let res = pb_text::walk_strings(bad, &mut |_| true, &mut |_| Some("x".to_owned()), 0);
        require(
            res == Err(pb_text::NotMessage),
            format!("bad input {idx} did not return NotMessage"),
        )?;
    }
    Ok(())
}

fn test_rewrite_and_collect_cjk() -> CheckResult<()> {
    let nested = [field_bytes(9, b"\xff\xfe"), field_str(1, "获得能量")].concat();
    let msg = [
        field_str(1, "Already English"),
        field_bytes(2, &nested),
        field_str(3, "未知词条"),
    ]
    .concat();
    let collected = pb_text::collect(&msg, 0).map_err(|e| format!("{e:?}"))?;
    require(
        collected == vec!["获得能量".to_owned(), "未知词条".to_owned()],
        format!("collect mismatch: {collected:?}"),
    )?;

    let (out, changed) = pb_text::rewrite(
        &msg,
        &mut |s| (s == "获得能量").then(|| "Gain Energy".to_owned()),
        0,
    )
    .map_err(|e| format!("{e:?}"))?;
    let expected_nested = [field_bytes(9, b"\xff\xfe"), field_str(1, "Gain Energy")].concat();
    let expected = [
        field_str(1, "Already English"),
        field_bytes(2, &expected_nested),
        field_str(3, "未知词条"),
    ]
    .concat();
    require(changed == 1 && out == expected, "rewrite CJK mismatch")
}

fn test_not_message_is_shared_with_pb_text() -> CheckResult<()> {
    let identity: fn(pb_text::NotMessage) -> resource_tokens::NotMessage = |err| err;
    require(
        identity(pb_text::NotMessage) == resource_tokens::NotMessage,
        "NotMessage type mismatch",
    )
}

fn test_expand_tokens_in_flat_and_nested_messages() -> CheckResult<()> {
    let nested = [
        field_bytes(9, b"\xff\xfe"),
        field_str(1, "Gain 1{Energy}and {LordExp}+{3|2}"),
    ]
    .concat();
    let msg = [
        field_varint(1, 99),
        field_str(2, "{HeroName} keeps {0|1}"),
        field_bytes(3, &nested),
        field_str(4, "Restore {LordHp}"),
    ]
    .concat();
    let (out, changed) = resource_tokens::expand_tokens_in_message(&msg, RESOURCE_TOKENS)
        .map_err(|e| format!("{e:?}"))?;
    let expected_nested = [
        field_bytes(9, b"\xff\xfe"),
        field_str(1, "Gain 1 Energy and Chessplayer EXP +{3|2}"),
    ]
    .concat();
    let expected = [
        field_varint(1, 99),
        field_str(2, "{HeroName} keeps {0|1}"),
        field_bytes(3, &expected_nested),
        field_str(4, "Restore Chessplayer HP"),
    ]
    .concat();
    require(
        changed == 2 && out == expected,
        "expand_tokens_in_message mismatch",
    )?;

    let (out2, changed2) = resource_tokens::expand_tokens_in_message(&out, RESOURCE_TOKENS)
        .map_err(|e| format!("{e:?}"))?;
    require(
        out2 == out && changed2 == 0,
        "expand_tokens_in_message is not idempotent",
    )
}

fn test_unchanged_passthrough_without_tokens() -> CheckResult<()> {
    let raw = b"\x00\xffnot a protobuf";
    let (out, changed) = resource_tokens::expand_tokens_in_message(raw, RESOURCE_TOKENS)
        .map_err(|e| format!("{e:?}"))?;
    require(
        out == raw && changed == 0,
        "no-token raw bytes should pass through untouched",
    )
}

fn test_invalid_wire_bytes_with_token() -> CheckResult<()> {
    let bad = [field_varint(0, 1), b"{Energy}".to_vec()].concat();
    require(
        resource_tokens::expand_tokens_in_message(&bad, RESOURCE_TOKENS)
            == Err(pb_text::NotMessage),
        "invalid wire bytes with token should return NotMessage",
    )?;

    let mut logs = Vec::new();
    let mut push = |line: &str| logs.push(line.to_owned());
    let expanded = resource_tokens::expand_tokens(&bad, Some(&mut push), RESOURCE_TOKENS);
    require(
        expanded == bad,
        "expand_tokens should return original bytes on NotMessage",
    )?;
    require(
        logs.len() == 1 && logs[0].contains("token expand skipped"),
        format!("unexpected expand_tokens logs: {logs:?}"),
    )
}

fn test_rewrite_config_translates_expands_tokens_and_reseals() -> CheckResult<()> {
    let row = [field_varint(1, 1001), field_str(2, "获得{Energy}")].concat();
    let index = field_bytes(1, &1001u32.to_le_bytes());
    let entries = vec![
        Field {
            number: DIGEST_FIELD,
            wire: 2,
            value: Value::Bytes(Vec::new()),
        },
        Field {
            number: ROW_FIELD,
            wire: 2,
            value: Value::Bytes(row),
        },
        Field {
            number: INDEX_FIELD,
            wire: 2,
            value: Value::Bytes(index),
        },
        Field {
            number: CHECKSUM_FIELD,
            wire: 0,
            value: Value::Int(0),
        },
    ];
    let sealed = config_bin::reseal(&entries).map_err(|e| format!("{e:?}"))?;
    let unsealed = config_bin::encode(&sealed).map_err(|e| format!("{e:?}"))?;
    require(
        config_bin::is_sealed(&unsealed).map_err(|e| format!("{e:?}"))?,
        "initial config bin should be sealed",
    )?;

    let mut catalog = CatalogData::default();
    catalog
        .unique
        .insert("获得{Energy}".to_owned(), "Gain{Energy}".to_owned());
    let mut logs = Vec::new();
    let rewritten = extra_text::rewrite_config(
        0x1234_5678_9ABC_DEF0,
        &unsealed,
        &catalog,
        &mut |line| logs.push(line),
        None,
    )
    .map_err(|e| format!("{e:?}"))?;
    let Some(rewritten) = rewritten else {
        return Err("rewrite_config returned None".into());
    };
    require(
        config_bin::is_sealed(&rewritten).map_err(|e| format!("{e:?}"))?,
        "rewritten config bin should be sealed",
    )?;
    require(
        contains_bytes(&rewritten, b"Gain Energy") && !contains_bytes(&rewritten, b"{Energy}"),
        "rewritten config bin did not expand {Energy} to Gain Energy",
    )
}

pub fn run() -> CheckResult<u8> {
    test_parameterized_predicate_and_transform()?;
    test_unchanged_passthrough_when_no_match_or_none()?;
    test_nested_messages_and_depth_cap()?;
    test_opaque_non_message_bytes_preserved()?;
    test_invalid_wire_bytes_raise_not_message()?;
    test_rewrite_and_collect_cjk()?;
    test_not_message_is_shared_with_pb_text()?;
    test_expand_tokens_in_flat_and_nested_messages()?;
    test_unchanged_passthrough_without_tokens()?;
    test_invalid_wire_bytes_with_token()?;
    test_rewrite_config_translates_expands_tokens_and_reseals()?;
    println!("check_pb_text: 11/11 checks passed");
    Ok(0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn check_pb_text_passes() {
        assert_eq!(super::run().unwrap(), 0);
    }
}
