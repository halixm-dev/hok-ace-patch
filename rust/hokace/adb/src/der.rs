//! Minimal DER encoder used to build self-signed X.509 v3 certificates for ADB TLS auth.

pub(crate) const NULL: [u8; 2] = [0x05, 0x00];

pub(crate) fn sequence(parts: &[&[u8]]) -> Vec<u8> {
    tagged(0x30, parts)
}

pub(crate) fn set(parts: &[&[u8]]) -> Vec<u8> {
    tagged(0x31, parts)
}

pub(crate) fn explicit(number: u8, part: &[u8]) -> Vec<u8> {
    tagged(0xa0 | number, &[part])
}

pub(crate) fn integer_u64(value: u64) -> Vec<u8> {
    let bytes = value.to_be_bytes();
    let trimmed: Vec<u8> = bytes
        .iter()
        .copied()
        .skip_while(|&b| b == 0)
        .collect();
    let mut body = if trimmed.is_empty() {
        vec![0]
    } else {
        trimmed
    };
    if body[0] & 0x80 != 0 {
        body.insert(0, 0);
    }
    tagged(0x02, &[&body])
}

pub(crate) fn utf8(value: &str) -> Vec<u8> {
    tagged(0x0c, &[value.as_bytes()])
}

pub(crate) fn utc_time(value: &str) -> Vec<u8> {
    tagged(0x17, &[value.as_bytes()])
}

pub(crate) fn generalized_time(value: &str) -> Vec<u8> {
    tagged(0x18, &[value.as_bytes()])
}

pub(crate) fn bit_string(value: &[u8]) -> Vec<u8> {
    tagged(0x03, &[&[0], value])
}

pub(crate) fn oid(arcs: &[u32]) -> Vec<u8> {
    let mut body = vec![(arcs[0] * 40 + arcs[1]) as u8];
    for &arc in &arcs[2..] {
        let mut groups = Vec::new();
        let mut v = arc;
        loop {
            groups.push((v & 0x7f) as u8);
            v >>= 7;
            if v == 0 {
                break;
            }
        }
        groups.reverse();
        for (i, group) in groups.iter().enumerate() {
            if i + 1 < groups.len() {
                body.push(group | 0x80);
            } else {
                body.push(*group);
            }
        }
    }
    tagged(0x06, &[&body])
}

fn tagged(tag: u8, parts: &[&[u8]]) -> Vec<u8> {
    let len: usize = parts.iter().map(|p| p.len()).sum();
    let mut out = Vec::with_capacity(1 + 4 + len);
    out.push(tag);
    if len < 0x80 {
        out.push(len as u8);
    } else {
        let len_bytes = (len as u64).to_be_bytes();
        let trimmed: Vec<u8> = len_bytes
            .iter()
            .copied()
            .skip_while(|&b| b == 0)
            .collect();
        out.push(0x80 | (trimmed.len() as u8));
        out.extend_from_slice(&trimmed);
    }
    for part in parts {
        out.extend_from_slice(part);
    }
    out
}
