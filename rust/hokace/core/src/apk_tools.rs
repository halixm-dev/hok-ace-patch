//! `app/apk_tools.py`: the APK rewrite, its v2 signature, and the identity read from an APK's bytes.
//!
//! - [`sign_v2`], [`signed_with`] and [`apk_identity`] give Python's bytes and values (ADR-004).
//! - [`rewrite_apk`] copies each kept entry's compressed bytes as they are and deflates only the
//!   entries it replaces (ADR-023), where Python re-deflates every entry through CPython's zlib. It
//!   is held to Python by each entry's name, method and content, the stored entries' 4-byte
//!   alignment, and a valid v2 signature over the result, not by the archive's bytes.
//!
//! RSA is RustCrypto's `rsa` (PKCS#1 v1.5 over SHA-256 is deterministic, so the signature is
//! Python's). The key is the shipped re-signing key (`resources/key/`), so blinding is moot.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use rsa::PrivateKey as RsaPrivateKey;
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs1v15::SigningKey;
use rsa::pkcs8::{DecodePrivateKey, EncodePublicKey};
use rsa::sha2::Sha256 as RsaSha256;
use rsa::signature::Signer;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::axml;
use crate::pyzip::{Member, ZipFile};
use crate::scan::PyError;

pub const SIGNATURE_SUFFIXES: [&str; 5] = [".RSA", ".DSA", ".EC", ".SF", ".MF"];
pub const ALIGNMENT_EXTRA_ID: u16 = 0xD935;
pub const APK_SIG_BLOCK_MAGIC: &[u8; 16] = b"APK Sig Block 42";
pub const V2_BLOCK_ID: u32 = 0x7109_871A;
pub const RSA_PKCS1_SHA256: u32 = 0x0103;
const CHUNK: usize = 1024 * 1024;
const EOCD: &[u8; 4] = b"PK\x05\x06";
const LOCAL: u32 = 0x0403_4B50;
const CENTRAL: u32 = 0x0201_4B50;

fn value_error(message: impl Into<String>) -> PyError {
    PyError::new("ValueError", message)
}

fn struct_error(message: impl Into<String>) -> PyError {
    PyError::new("error", message)
}

fn os(error: &io::Error, path: &Path) -> PyError {
    PyError::os(error, path)
}

fn u16_at(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}

fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().expect("four bytes"))
}

fn u64_at(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(data[at..at + 8].try_into().expect("eight bytes"))
}

/// `struct.unpack_from` bounds: Python's text for a buffer too short at <offset>.
fn need(data: &[u8], offset: usize, size: usize) -> Result<(), PyError> {
    if offset + size > data.len() {
        return Err(struct_error(format!(
            "unpack_from requires a buffer of at least {} bytes for unpacking {size} bytes at offset \
             {offset} (actual buffer size is {})",
            offset + size,
            data.len()
        )));
    }
    Ok(())
}

fn lp(data: &[u8]) -> Vec<u8> {
    let mut out = (data.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(data);
    out
}

/// `_find_eocd`: the offset of the last `PK\x05\x06` in the file's final 64 KiB + 22 bytes.
fn find_eocd(file: &mut (impl Read + Seek), size: u64, path: &Path) -> Result<u64, PyError> {
    let tail_len = size.min(0xFFFF + 22);
    file.seek(SeekFrom::Start(size - tail_len))
        .map_err(|e| os(&e, path))?;
    let mut tail = vec![0; tail_len as usize];
    file.read_exact(&mut tail).map_err(|e| os(&e, path))?;
    let at = tail
        .windows(4)
        .rposition(|window| window == EOCD)
        .ok_or_else(|| value_error("not a zip file"))?;
    Ok(size - tail_len + at as u64)
}

fn chunk_digest(block: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update([0xA5]);
    hasher.update((block.len() as u32).to_le_bytes());
    hasher.update(block);
    hasher.finalize().into()
}

fn chunk_digests(
    file: &mut (impl Read + Seek),
    start: u64,
    end: u64,
    digests: &mut Vec<[u8; 32]>,
    path: &Path,
) -> Result<(), PyError> {
    file.seek(SeekFrom::Start(start))
        .map_err(|e| os(&e, path))?;
    let mut remaining = end.saturating_sub(start);
    let mut buffer = vec![0; CHUNK];
    while remaining > 0 {
        let want = remaining.min(CHUNK as u64) as usize;
        let n = read_up_to(file, &mut buffer[..want]).map_err(|e| os(&e, path))?;
        if n == 0 {
            // Python's `f.read` returns b"" at the end and loops on: a file shorter than its
            // directory claims never returns. Refuse instead of spinning.
            return Err(value_error("not a zip file"));
        }
        remaining -= n as u64;
        digests.push(chunk_digest(&buffer[..n]));
    }
    Ok(())
}

fn read_up_to(file: &mut impl Read, buffer: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match file.read(&mut buffer[filled..])? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}

/// The re-signing key from its DER (PKCS#8, or PKCS#1 as `load_der_private_key` also takes).
pub fn load_key(key_der: &[u8]) -> Result<RsaPrivateKey, PyError> {
    RsaPrivateKey::from_pkcs8_der(key_der)
        .or_else(|_| RsaPrivateKey::from_pkcs1_der(key_der))
        .map_err(|_| value_error("Could not deserialize key data."))
}

/// `sign_v2(source, target, key_der, cert_der)`: <target> = <source> plus an APK Signing Block
/// holding a v2 RSA/SHA-256 signature, replacing a signing block already there.
pub fn sign_v2(
    source: &Path,
    target: &Path,
    key_der: &[u8],
    cert_der: &[u8],
) -> Result<(), PyError> {
    let key = SigningKeyPair::new(key_der)?;
    sign_v2_with(source, target, cert_der, &key.public_key_der, &mut |data| {
        Ok(key.sign(data))
    })
}

/// The re-signing key with its DER public key.
pub struct SigningKeyPair {
    signer: SigningKey<RsaSha256>,
    public_key_der: Vec<u8>,
}

impl SigningKeyPair {
    pub fn new(key_der: &[u8]) -> Result<Self, PyError> {
        let key = load_key(key_der)?;
        let public_key_der = key
            .to_public_key()
            .to_public_key_der()
            .map_err(|error| value_error(error.to_string()))?
            .as_bytes()
            .to_vec();
        Ok(Self {
            signer: SigningKey::<RsaSha256>::new(key),
            public_key_der,
        })
    }

    pub fn public_key_der(&self) -> &[u8] {
        &self.public_key_der
    }

    /// RSA PKCS#1 v1.5 over SHA-256.
    pub fn sign(&self, data: &[u8]) -> Vec<u8> {
        Box::<[u8]>::from(self.signer.sign(data)).into_vec()
    }
}

/// `sign_v2(..., rsa_signer=..., public_key_der=...)`: the platform adapter's form. A signer that
/// fails stops the run before <target> is created, as the exception does in Python.
pub fn sign_v2_with(
    source: &Path,
    target: &Path,
    cert_der: &[u8],
    public_key: &[u8],
    rsa_signer: &mut dyn FnMut(&[u8]) -> Result<Vec<u8>, PyError>,
) -> Result<(), PyError> {
    if public_key.is_empty() {
        return Err(value_error(
            "A platform RSA adapter requires its DER public key",
        ));
    }
    let mut file = BufReader::new(File::open(source).map_err(|e| os(&e, source))?);
    let size = file.seek(SeekFrom::End(0)).map_err(|e| os(&e, source))?;
    let eocd_offset = find_eocd(&mut file, size, source)?;
    file.seek(SeekFrom::Start(eocd_offset))
        .map_err(|e| os(&e, source))?;
    let mut eocd = Vec::new();
    file.read_to_end(&mut eocd).map_err(|e| os(&e, source))?;
    need(&eocd, 12, 8)?;
    let cd_size = u64::from(u32_at(&eocd, 12));
    let cd_offset = u64::from(u32_at(&eocd, 16));
    // Python's `contents_end` is unbounded: a corrupt block size makes it negative, which reads
    // nothing and fails at the `<I` pack below.
    let mut contents_end = i128::from(cd_offset);
    if cd_offset >= 32 {
        file.seek(SeekFrom::Start(cd_offset - 24))
            .map_err(|e| os(&e, source))?;
        let mut footer = vec![0; 24];
        let n = read_up_to(&mut file, &mut footer).map_err(|e| os(&e, source))?;
        footer.truncate(n);
        if footer.len() == 24 && &footer[8..] == APK_SIG_BLOCK_MAGIC {
            contents_end = i128::from(cd_offset) - (i128::from(u64_at(&footer, 0)) + 8);
        }
    }
    let pack_u32 = |value: i128| {
        u32::try_from(value)
            .map_err(|_| struct_error("'I' format requires 0 <= number <= 4294967295"))
    };

    let mut digests = Vec::new();
    chunk_digests(
        &mut file,
        0,
        u64::try_from(contents_end).unwrap_or(0),
        &mut digests,
        source,
    )?;
    chunk_digests(
        &mut file,
        cd_offset,
        cd_offset + cd_size,
        &mut digests,
        source,
    )?;
    let contents_end32 = pack_u32(contents_end)?;
    let contents_end = u64::from(contents_end32);
    let mut eocd_for_digest = eocd.clone();
    eocd_for_digest[16..20].copy_from_slice(&contents_end32.to_le_bytes());
    for block in eocd_for_digest.chunks(CHUNK) {
        digests.push(chunk_digest(block));
    }
    let mut top = Sha256::new();
    top.update([0x5A]);
    top.update((digests.len() as u32).to_le_bytes());
    for digest in &digests {
        top.update(digest);
    }
    let top: [u8; 32] = top.finalize().into();

    let mut algorithm = RSA_PKCS1_SHA256.to_le_bytes().to_vec();
    algorithm.extend(lp(&top));
    let mut signed_data = lp(&lp(&algorithm));
    signed_data.extend(lp(&lp(cert_der)));
    signed_data.extend(lp(b""));
    let signature = rsa_signer(&signed_data)?;
    let mut signature_record = RSA_PKCS1_SHA256.to_le_bytes().to_vec();
    signature_record.extend(lp(&signature));
    let mut signer = lp(&signed_data);
    signer.extend(lp(&lp(&signature_record)));
    signer.extend(lp(public_key));
    let value = lp(&lp(&signer));
    let mut pairs = ((value.len() + 4) as u64).to_le_bytes().to_vec();
    pairs.extend(V2_BLOCK_ID.to_le_bytes());
    pairs.extend(&value);
    let block_size = (pairs.len() + 8 + APK_SIG_BLOCK_MAGIC.len()) as u64;
    let mut block = block_size.to_le_bytes().to_vec();
    block.extend(&pairs);
    block.extend(block_size.to_le_bytes());
    block.extend(APK_SIG_BLOCK_MAGIC);

    let new_cd = pack_u32(i128::from(contents_end) + block.len() as i128)?;
    eocd[16..20].copy_from_slice(&new_cd.to_le_bytes());
    let mut out = BufWriter::new(File::create(target).map_err(|e| os(&e, target))?);
    file.seek(SeekFrom::Start(0)).map_err(|e| os(&e, source))?;
    io::copy(&mut (&mut file).take(contents_end), &mut out).map_err(|e| os(&e, target))?;
    out.write_all(&block).map_err(|e| os(&e, target))?;
    file.seek(SeekFrom::Start(cd_offset))
        .map_err(|e| os(&e, source))?;
    io::copy(&mut (&mut file).take(cd_size), &mut out).map_err(|e| os(&e, target))?;
    out.write_all(&eocd).map_err(|e| os(&e, target))?;
    out.flush().map_err(|e| os(&e, target))?;
    Ok(())
}

fn is_v1_signer(name: &str, suffixes: &[&str]) -> bool {
    let upper = name.to_uppercase();
    upper.starts_with("META-INF/") && suffixes.iter().any(|suffix| upper.ends_with(suffix))
}

fn read_member(archive: &mut ZipFile, member: &Member) -> Result<Vec<u8>, PyError> {
    let mut data = Vec::with_capacity(member.file_size as usize);
    archive.copy_member(member, &mut data)?;
    Ok(data)
}

/// `zipfile`'s `NameToInfo`: the last member of each name.
fn by_name(archive: &ZipFile) -> HashMap<String, Member> {
    archive
        .members
        .iter()
        .map(|member| (member.filename.clone(), member.clone()))
        .collect()
}

/// `signed_with(apk, cert_der)`: a v1 signature file embeds <cert_der>, or the 64 KiB before the
/// central directory does (where this tool's v2 block sits).
pub fn signed_with(apk: &Path, cert_der: &[u8]) -> Result<bool, PyError> {
    let mut archive = ZipFile::open(apk)?;
    let names: Vec<String> = archive.members.iter().map(|m| m.filename.clone()).collect();
    let index = by_name(&archive);
    for name in &names {
        if is_v1_signer(name, &[".RSA", ".DSA", ".EC"]) {
            let data = read_member(&mut archive, &index[name])?;
            if contains(&data, cert_der) {
                return Ok(true);
            }
        }
    }
    let mut file = File::open(apk).map_err(|e| os(&e, apk))?;
    let size = file.seek(SeekFrom::End(0)).map_err(|e| os(&e, apk))?;
    let eocd_offset = find_eocd(&mut file, size, apk)?;
    file.seek(SeekFrom::Start(eocd_offset + 16))
        .map_err(|e| os(&e, apk))?;
    let mut word = vec![0; 4];
    let n = read_up_to(&mut file, &mut word).map_err(|e| os(&e, apk))?;
    if n < 4 {
        return Err(struct_error("unpack requires a buffer of 4 bytes"));
    }
    let cd_offset = u64::from(u32_at(&word, 0));
    let window = 64 * 1024;
    file.seek(SeekFrom::Start(cd_offset.saturating_sub(window)))
        .map_err(|e| os(&e, apk))?;
    let mut data = vec![0; cd_offset.min(window) as usize];
    let n = read_up_to(&mut file, &mut data).map_err(|e| os(&e, apk))?;
    data.truncate(n);
    Ok(contains(&data, cert_der))
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    needle.is_empty()
        || haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

/// A DER element at <at>: (tag, content start, end).
fn der(data: &[u8], at: usize) -> Option<(u8, usize, usize)> {
    let tag = *data.get(at)?;
    let first = *data.get(at + 1)?;
    let (length, start) = if first < 0x80 {
        (usize::from(first), at + 2)
    } else {
        let count = usize::from(first & 0x7F);
        if count == 0 || count > 4 {
            return None;
        }
        let mut length = 0usize;
        for i in 0..count {
            length = (length << 8) | usize::from(*data.get(at + 2 + i)?);
        }
        (length, at + 2 + count)
    };
    let end = start.checked_add(length)?;
    (end <= data.len()).then_some((tag, start, end))
}

/// `load_der_pkcs7_certificates`: each certificate of a PKCS#7 SignedData, as its DER.
pub fn pkcs7_certificates(data: &[u8]) -> Result<Vec<Vec<u8>>, PyError> {
    let refuse = || value_error("Unable to parse PKCS7 data");
    let (tag, start, _) = der(data, 0).ok_or_else(refuse)?;
    if tag != 0x30 {
        return Err(refuse());
    }
    let (oid_tag, _, oid_end) = der(data, start).ok_or_else(refuse)?;
    if oid_tag != 0x06 {
        return Err(refuse());
    }
    let (explicit, inner, _) = der(data, oid_end).ok_or_else(refuse)?;
    if explicit != 0xA0 {
        return Err(refuse());
    }
    let (signed, mut at, signed_end) = der(data, inner).ok_or_else(refuse)?;
    if signed != 0x30 {
        return Err(refuse());
    }
    let mut certificates = Vec::new();
    while at < signed_end {
        let (tag, content, end) = der(data, at).ok_or_else(refuse)?;
        if tag == 0xA0 {
            let mut cursor = content;
            while cursor < end {
                let (_, _, cert_end) = der(data, cursor).ok_or_else(refuse)?;
                certificates.push(data[cursor..cert_end].to_vec());
                cursor = cert_end;
            }
        }
        at = end;
    }
    Ok(certificates)
}

/// The exceptions `apk_identity` folds into `ValueError("Malformed APK identity")`.
fn malformed(error: PyError) -> PyError {
    match error.class {
        "error" | "IndexError" | "KeyError" | "UnicodeDecodeError" | "UnicodeError"
        | "StopIteration" | "OverflowError" => value_error("Malformed APK identity"),
        _ => error,
    }
}

fn from_axml(error: axml::PyErr) -> PyError {
    PyError::new(error.class, error.message)
}

fn index_error() -> PyError {
    PyError::new("IndexError", "list index out of range")
}

/// `apk_identity(apk)`: size, SHA-256, package, versionCode, signer certificate digests and the
/// debug flag, read from the APK's bytes.
pub fn apk_identity(apk: &Path) -> Result<Value, PyError> {
    identity(apk).map_err(malformed)
}

fn identity(apk: &Path) -> Result<Value, PyError> {
    let mut archive = ZipFile::open(apk)?;
    let names: Vec<String> = archive.members.iter().map(|m| m.filename.clone()).collect();
    if names.iter().collect::<HashSet<_>>().len() != names.len() {
        return Err(value_error("duplicate APK entries"));
    }
    let index = by_name(&archive);
    let manifest_member = index.get("AndroidManifest.xml").cloned().ok_or_else(|| {
        PyError::new(
            "KeyError",
            "There is no item named 'AndroidManifest.xml' in the archive",
        )
    })?;
    if !(8..=8 * 1024 * 1024).contains(&manifest_member.file_size) {
        return Err(value_error("unsupported manifest size"));
    }
    let manifest = read_member(&mut archive, &manifest_member)?;
    let mut signers: Vec<String> = Vec::new();
    for name in &names {
        if is_v1_signer(name, &[".RSA", ".DSA", ".EC"]) {
            let member = &index[name];
            if member.file_size > 4 * 1024 * 1024 {
                return Err(value_error("unsupported signature size"));
            }
            let data = read_member(&mut archive, member)?;
            for certificate in pkcs7_certificates(&data)? {
                signers.push(hex(&Sha256::digest(&certificate)));
            }
        }
    }
    drop(archive);

    let mut strings: Option<Vec<String>> = None;
    let mut attributes: Vec<(String, Value)> = Vec::new();
    need(&manifest, 2, 2)?;
    let mut pos = usize::from(u16_at(&manifest, 2));
    while pos < manifest.len() {
        need(&manifest, pos, 8)?;
        let kind = u16_at(&manifest, pos);
        let header = usize::from(u16_at(&manifest, pos + 2));
        let size = u32_at(&manifest, pos + 4) as usize;
        if size < header || size < 8 || pos + size > manifest.len() {
            return Err(value_error("invalid manifest chunk"));
        }
        let chunk = &manifest[pos..pos + size];
        if kind == 1 {
            strings = Some(axml::parse_string_pool(chunk).map_err(from_axml)?.0);
        }
        if kind == 0x102 {
            if let Some(strings) = &strings {
                need(chunk, header, 14)?;
                let name = u32_at(chunk, header + 4) as usize;
                let start = usize::from(u16_at(chunk, header + 8));
                let width = usize::from(u16_at(chunk, header + 10));
                let count = usize::from(u16_at(chunk, header + 12));
                if strings.get(name).ok_or_else(index_error)? == "manifest" {
                    for i in 0..count {
                        let at = header + start + i * width;
                        need(chunk, at, 20)?;
                        let key = u32_at(chunk, at + 4) as usize;
                        let value_type = chunk[at + 15];
                        let data = u32_at(chunk, at + 16);
                        let key = strings.get(key).ok_or_else(index_error)?.clone();
                        let value = if value_type == 3 {
                            json!(strings.get(data as usize).ok_or_else(index_error)?)
                        } else {
                            json!(data)
                        };
                        match attributes.iter_mut().find(|(k, _)| *k == key) {
                            Some(slot) => slot.1 = value,
                            None => attributes.push((key, value)),
                        }
                    }
                }
            }
        }
        pos += size;
    }
    let attribute = |name: &str| {
        attributes
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    };
    let package = attribute("package");
    let version = attribute("versionCode");
    if !package.as_ref().is_some_and(Value::is_string)
        || !version.as_ref().is_some_and(Value::is_u64)
    {
        return Err(value_error("APK package/version identity unavailable"));
    }

    let mut file = File::open(apk).map_err(|e| os(&e, apk))?;
    let size = file.seek(SeekFrom::End(0)).map_err(|e| os(&e, apk))?;
    let eocd = find_eocd(&mut file, size, apk)?;
    file.seek(SeekFrom::Start(eocd + 16))
        .map_err(|e| os(&e, apk))?;
    let mut word = vec![0; 4];
    if read_up_to(&mut file, &mut word).map_err(|e| os(&e, apk))? < 4 {
        return Err(struct_error("unpack requires a buffer of 4 bytes"));
    }
    let central = u64::from(u32_at(&word, 0));
    if central >= 24 {
        file.seek(SeekFrom::Start(central - 24))
            .map_err(|e| os(&e, apk))?;
        let mut footer = vec![0; 24];
        let n = read_up_to(&mut file, &mut footer).map_err(|e| os(&e, apk))?;
        footer.truncate(n);
        if footer.len() >= 8 && &footer[8..] == APK_SIG_BLOCK_MAGIC {
            let length = u64_at(&footer, 0);
            if !(24 <= length && length <= (16 * 1024 * 1024).min(central - 8)) {
                return Err(value_error("unsupported signing block"));
            }
            file.seek(SeekFrom::Start(central - length - 8))
                .map_err(|e| os(&e, apk))?;
            let mut block = vec![0; (length + 8) as usize];
            let n = read_up_to(&mut file, &mut block).map_err(|e| os(&e, apk))?;
            block.truncate(n);
            need(&block, 0, 8)?;
            if u64_at(&block, 0) != length {
                return Err(value_error("invalid signing block size"));
            }
            v2_signers(&block, &mut signers)?;
        }
    }
    if signers.is_empty() {
        return Err(value_error("APK signer identity unavailable"));
    }
    let mut digest = Sha256::new();
    file.seek(SeekFrom::Start(0)).map_err(|e| os(&e, apk))?;
    let mut buffer = vec![0; CHUNK];
    loop {
        let n = file.read(&mut buffer).map_err(|e| os(&e, apk))?;
        if n == 0 {
            break;
        }
        digest.update(&buffer[..n]);
    }
    let debuggable = axml::is_debuggable(&manifest).map_err(from_axml)?;
    let signers: Vec<String> = signers
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(json!({
        "size": size,
        "sha256": hex(&digest.finalize()),
        "package": package,
        "version": version,
        "signers": signers,
        "debuggable": debuggable,
    }))
}

/// The inner `lp(data, offset)`: a length-prefixed value and the offset after it.
fn lp_read(data: &[u8], offset: usize) -> Result<(&[u8], usize), PyError> {
    if offset + 4 > data.len() {
        return Err(value_error("truncated signing block"));
    }
    let length = u32_at(data, offset) as usize;
    let end = offset + 4 + length;
    if end > data.len() {
        return Err(value_error("truncated signing value"));
    }
    Ok((&data[offset + 4..end], end))
}

/// The v2 pair's signers replace the v1 ones: v2 is authoritative when present.
fn v2_signers(block: &[u8], signers: &mut Vec<String>) -> Result<(), PyError> {
    let limit = block.len() as i128 - 24;
    let mut offset: usize = 8;
    while (offset as i128) < limit {
        need(block, offset, 12)?;
        let pair_size = u64_at(block, offset);
        let pair_id = u32_at(block, offset + 4 + 4);
        if pair_size < 4 || offset as i128 + 8 + i128::from(pair_size) > limit {
            return Err(value_error("invalid signing pair"));
        }
        let pair_end = offset + 8 + pair_size as usize;
        if pair_id == V2_BLOCK_ID {
            let (sequence, _) = lp_read(&block[(offset + 12).min(pair_end)..pair_end], 0)?;
            let mut cursor = 0;
            signers.clear();
            while cursor < sequence.len() {
                let (signer, next) = lp_read(sequence, cursor)?;
                cursor = next;
                let (signed, _) = lp_read(signer, 0)?;
                let (_, cert_offset) = lp_read(signed, 0)?;
                let (certificates, _) = lp_read(signed, cert_offset)?;
                let (certificate, _) = lp_read(certificates, 0)?;
                signers.push(hex(&Sha256::digest(certificate)));
            }
        }
        offset = pair_end;
    }
    Ok(())
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// One central-directory record as read from the source, with what a copy keeps.
struct Record {
    version_made: u16,
    version_needed: u16,
    flags: u16,
    method: u16,
    time: u16,
    date: u16,
    crc: u32,
    compress_size: u64,
    file_size: u64,
    internal_attr: u16,
    external_attr: u32,
    name: Vec<u8>,
    comment: Vec<u8>,
    header_offset: u64,
}

fn central_records(
    file: &mut (impl Read + Seek),
    path: &Path,
) -> Result<(Vec<Record>, Vec<u8>), PyError> {
    let size = file.seek(SeekFrom::End(0)).map_err(|e| os(&e, path))?;
    let eocd_offset = find_eocd(file, size, path)?;
    file.seek(SeekFrom::Start(eocd_offset))
        .map_err(|e| os(&e, path))?;
    let mut eocd = Vec::new();
    file.read_to_end(&mut eocd).map_err(|e| os(&e, path))?;
    need(&eocd, 0, 22)?;
    let cd_size = u32_at(&eocd, 12) as usize;
    let cd_offset = u64::from(u32_at(&eocd, 16));
    let comment_len = usize::from(u16_at(&eocd, 20));
    let comment = eocd[22..(22 + comment_len).min(eocd.len())].to_vec();
    file.seek(SeekFrom::Start(cd_offset))
        .map_err(|e| os(&e, path))?;
    let mut directory = vec![0; cd_size];
    file.read_exact(&mut directory)
        .map_err(|_| PyError::new("BadZipFile", "Truncated central directory"))?;
    let mut records = Vec::new();
    let mut pos = 0;
    while pos + 46 <= directory.len() {
        if u32_at(&directory, pos) != CENTRAL {
            return Err(PyError::new(
                "BadZipFile",
                "Bad magic number for central directory",
            ));
        }
        let name_len = usize::from(u16_at(&directory, pos + 28));
        let extra_len = usize::from(u16_at(&directory, pos + 30));
        let comment_len = usize::from(u16_at(&directory, pos + 32));
        let name_start = pos + 46;
        let end = name_start + name_len + extra_len + comment_len;
        if end > directory.len() {
            return Err(PyError::new("BadZipFile", "Truncated central directory"));
        }
        let mut record = Record {
            version_made: u16_at(&directory, pos + 4),
            version_needed: u16_at(&directory, pos + 6),
            flags: u16_at(&directory, pos + 8),
            method: u16_at(&directory, pos + 10),
            time: u16_at(&directory, pos + 12),
            date: u16_at(&directory, pos + 14),
            crc: u32_at(&directory, pos + 16),
            compress_size: u64::from(u32_at(&directory, pos + 20)),
            file_size: u64::from(u32_at(&directory, pos + 24)),
            internal_attr: u16_at(&directory, pos + 36),
            external_attr: u32_at(&directory, pos + 38),
            name: directory[name_start..name_start + name_len].to_vec(),
            comment: directory[name_start + name_len + extra_len..end].to_vec(),
            header_offset: u64::from(u32_at(&directory, pos + 42)),
        };
        let extra = &directory[name_start + name_len..name_start + name_len + extra_len];
        let mut e = 0;
        while e + 4 <= extra.len() {
            let (id, len) = (u16_at(extra, e), usize::from(u16_at(extra, e + 2)));
            let body = &extra[e + 4..(e + 4 + len).min(extra.len())];
            if id == 1 {
                let mut b = 0;
                for value in [
                    &mut record.file_size,
                    &mut record.compress_size,
                    &mut record.header_offset,
                ] {
                    if *value == 0xFFFF_FFFF && b + 8 <= body.len() {
                        *value = u64_at(body, b);
                        b += 8;
                    }
                }
            }
            e += 4 + len;
        }
        records.push(record);
        pos = end;
    }
    Ok((records, comment))
}

fn too_large(what: &str) -> PyError {
    PyError::new(
        "LargeZipFile",
        format!("{what} would require ZIP64 extensions"),
    )
}

/// `rewrite_apk(source, target, replacements, progress)`: copy an APK, replacing entries,
/// dropping v1 signature files and 4-byte aligning stored data with a `0xD935` extra field.
///
/// A kept entry's compressed bytes are copied unchanged (ADR-023); a replaced one is stored or
/// deflated as its source entry was. Central records keep the source's times, attributes and
/// comments; only the extra fields are rewritten, as Python's `_align` empties them.
pub fn rewrite_apk(
    source: &Path,
    target: &Path,
    replacements: &HashMap<String, Vec<u8>>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<(), PyError> {
    rewrite_apk_controlled(source, target, replacements, &mut |done, total| {
        progress(done, total);
        Ok(())
    })
}

pub(crate) fn rewrite_apk_controlled(
    source: &Path,
    target: &Path,
    replacements: &HashMap<String, Vec<u8>>,
    progress: &mut dyn FnMut(usize, usize) -> Result<(), PyError>,
) -> Result<(), PyError> {
    // `zipfile.ZipFile(source)` first, for its refusals.
    drop(ZipFile::open(source)?);
    let mut input = BufReader::new(File::open(source).map_err(|e| os(&e, source))?);
    let (records, comment) = central_records(&mut input, source)?;
    let mut out = BufWriter::new(File::create(target).map_err(|e| os(&e, target))?);
    let mut offset: u64 = 0;
    let mut central = Vec::new();
    let mut count: u64 = 0;
    let total = records.len();
    for (index, record) in records.iter().enumerate() {
        let name = String::from_utf8_lossy(&record.name).into_owned();
        if is_v1_signer(&name, &SIGNATURE_SUFFIXES) {
            continue;
        }
        // Read the source's local header for where the data starts.
        input
            .seek(SeekFrom::Start(record.header_offset))
            .map_err(|e| os(&e, source))?;
        let mut local = [0u8; 30];
        input
            .read_exact(&mut local)
            .map_err(|_| PyError::new("BadZipFile", "Truncated file header"))?;
        if u32_at(&local, 0) != LOCAL {
            return Err(PyError::new(
                "BadZipFile",
                "Bad magic number for file header",
            ));
        }
        let skip = u64::from(u16_at(&local, 26)) + u64::from(u16_at(&local, 28));
        let data_start = record.header_offset + 30 + skip;

        let (crc, compress_size, file_size, body): (u32, u64, u64, Option<Vec<u8>>) =
            match replacements.get(&name) {
                Some(data) => {
                    let compressed = match record.method {
                        0 => data.clone(),
                        8 => {
                            let mut encoder = flate2::write::DeflateEncoder::new(
                                Vec::new(),
                                flate2::Compression::new(6),
                            );
                            encoder.write_all(data).map_err(|e| os(&e, target))?;
                            encoder.finish().map_err(|e| os(&e, target))?
                        }
                        other => {
                            return Err(PyError::new(
                                "NotImplementedError",
                                format!("That compression method is not supported ({other})"),
                            ));
                        }
                    };
                    let mut crc = flate2::Crc::new();
                    crc.update(data);
                    (
                        crc.sum(),
                        compressed.len() as u64,
                        data.len() as u64,
                        Some(compressed),
                    )
                }
                None => (record.crc, record.compress_size, record.file_size, None),
            };
        if compress_size > 0xFFFF_FFFE || file_size > 0xFFFF_FFFE {
            return Err(too_large("File size"));
        }
        if offset > 0xFFFF_FFFE {
            return Err(too_large("Zipfile size"));
        }
        let mut extra = Vec::new();
        if record.method == 0 {
            let header = 30 + record.name.len() as u64 + 4;
            let pad = ((4 - (offset + header) % 4) % 4) as u16;
            extra.extend(ALIGNMENT_EXTRA_ID.to_le_bytes());
            extra.extend(pad.to_le_bytes());
            extra.extend(std::iter::repeat_n(0u8, usize::from(pad)));
        }
        let flags = record.flags & !0x08;
        let mut header = Vec::with_capacity(30 + record.name.len() + extra.len());
        header.extend(LOCAL.to_le_bytes());
        header.extend(record.version_needed.to_le_bytes());
        header.extend(flags.to_le_bytes());
        header.extend(record.method.to_le_bytes());
        header.extend(record.time.to_le_bytes());
        header.extend(record.date.to_le_bytes());
        header.extend(crc.to_le_bytes());
        header.extend((compress_size as u32).to_le_bytes());
        header.extend((file_size as u32).to_le_bytes());
        header.extend((record.name.len() as u16).to_le_bytes());
        header.extend((extra.len() as u16).to_le_bytes());
        header.extend(&record.name);
        header.extend(&extra);
        out.write_all(&header).map_err(|e| os(&e, target))?;
        match body {
            Some(bytes) => out.write_all(&bytes).map_err(|e| os(&e, target))?,
            None => {
                input
                    .seek(SeekFrom::Start(data_start))
                    .map_err(|e| os(&e, source))?;
                let copied = io::copy(&mut (&mut input).take(compress_size), &mut out)
                    .map_err(|e| os(&e, target))?;
                if copied != compress_size {
                    return Err(PyError::new("EOFError", ""));
                }
            }
        }
        central.extend(CENTRAL.to_le_bytes());
        central.extend(record.version_made.to_le_bytes());
        central.extend(record.version_needed.to_le_bytes());
        central.extend(flags.to_le_bytes());
        central.extend(record.method.to_le_bytes());
        central.extend(record.time.to_le_bytes());
        central.extend(record.date.to_le_bytes());
        central.extend(crc.to_le_bytes());
        central.extend((compress_size as u32).to_le_bytes());
        central.extend((file_size as u32).to_le_bytes());
        central.extend((record.name.len() as u16).to_le_bytes());
        central.extend((extra.len() as u16).to_le_bytes());
        central.extend((record.comment.len() as u16).to_le_bytes());
        central.extend(0u16.to_le_bytes());
        central.extend(record.internal_attr.to_le_bytes());
        central.extend(record.external_attr.to_le_bytes());
        central.extend((offset as u32).to_le_bytes());
        central.extend(&record.name);
        central.extend(&extra);
        central.extend(&record.comment);
        offset += header.len() as u64 + compress_size;
        count += 1;
        progress(index + 1, total)?;
    }
    if count > 0xFFFF {
        return Err(too_large("Files count"));
    }
    if offset > 0xFFFF_FFFE || central.len() as u64 > 0xFFFF_FFFE {
        return Err(too_large("Central directory offset"));
    }
    out.write_all(&central).map_err(|e| os(&e, target))?;
    let mut eocd = EOCD.to_vec();
    eocd.extend(0u16.to_le_bytes());
    eocd.extend(0u16.to_le_bytes());
    eocd.extend((count as u16).to_le_bytes());
    eocd.extend((count as u16).to_le_bytes());
    eocd.extend((central.len() as u32).to_le_bytes());
    eocd.extend((offset as u32).to_le_bytes());
    eocd.extend((comment.len() as u16).to_le_bytes());
    eocd.extend(&comment);
    out.write_all(&eocd).map_err(|e| os(&e, target))?;
    out.flush().map_err(|e| os(&e, target))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn der_lengths() {
        assert_eq!(der(&[0x30, 0x03, 1, 2, 3], 0), Some((0x30, 2, 5)));
        assert_eq!(der(&[0x30, 0x81, 0x01, 9], 0), Some((0x30, 3, 4)));
        assert_eq!(der(&[0x30, 0x05, 1], 0), None);
    }

    #[test]
    fn lp_prefixes_length() {
        assert_eq!(lp(b"ab"), vec![2, 0, 0, 0, b'a', b'b']);
    }
}
