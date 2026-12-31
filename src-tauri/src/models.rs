use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};

pub const TINYASR_REV: &str = "c2e03f26442ab2e4b9e14c3919a85eede2f86d84";

pub struct ModelFile {
    pub name: &'static str,
    pub gz_name: &'static str,
    pub raw_size: u64,
    pub sha256: &'static str,
}

impl ModelFile {
    pub fn url(&self) -> String {
        format!(
            "https://raw.githubusercontent.com/dkaraush/tinyasr/{TINYASR_REV}/models/{}",
            self.gz_name
        )
    }

    pub fn path(&self, dir: &Path) -> PathBuf {
        dir.join(self.name)
    }
}

pub const VAD_FILE: ModelFile = ModelFile {
    name: "silero_vad.onnx",
    gz_name: "silero_vad.onnx.gz",
    raw_size: 2_204_103,
    sha256: "f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31",
};

pub const LID_FILE: ModelFile = ModelFile {
    name: "tinylid.bin",
    gz_name: "tinylid.bin.gz",
    raw_size: 4_443_098,
    sha256: "fd4535843d26625a3267b5ca269e145007c62188da718672930bb409653e64bc",
};

pub const EN_MODEL_FILE: ModelFile = ModelFile {
    name: "en-es-it-pt.tzf",
    gz_name: "en-es-it-pt.tzf.gz",
    raw_size: 36_923_569,
    sha256: "93d31b5893148bc52012611ad0075fd84d1b51eee5b32bac8fca39fa1c8afdf3",
};

pub const HI_UR_MODEL_FILE: ModelFile = ModelFile {
    name: "hi-mr-ur.tzf",
    gz_name: "hi-mr-ur.tzf.gz",
    raw_size: 42_916_681,
    sha256: "8b936c34c4aa1857425c016e5e304db87419129d3509835fd539ade5ddd4a133",
};

pub fn asr_model_for_lang(lang: &str) -> &'static ModelFile {
    match lang {
        "hi" | "ur" | "mr" => &HI_UR_MODEL_FILE,
        _ => &EN_MODEL_FILE,
    }
}

#[cfg(test)]
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    to_hex(&hasher.finalize())
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("read failed: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("read failed: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(to_hex(&hasher.finalize()))
}

fn verify_file(path: &Path, file: &ModelFile) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if meta.len() != file.raw_size {
        return false;
    }
    sha256_file(path)
        .map(|hash| hash.eq_ignore_ascii_case(file.sha256))
        .unwrap_or(false)
}

fn write_verified_gzip(
    reader: impl Read,
    part: &Path,
    name: &str,
    raw_size: u64,
    sha256_hex: &str,
    on_progress: &mut dyn FnMut(u64),
) -> Result<(), String> {
    let mut decoder = GzDecoder::new(reader);
    let mut out = File::create(part).map_err(|e| format!("write failed: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut written = 0u64;
    loop {
        let n = decoder
            .read(&mut buf)
            .map_err(|e| format!("gzip decode failed: {e}"))?;
        if n == 0 {
            break;
        }
        written += n as u64;
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])
            .map_err(|e| format!("write failed: {e}"))?;
        on_progress(written);
    }
    out.flush().map_err(|e| format!("write failed: {e}"))?;
    drop(out);

    if written != raw_size {
        return Err(format!(
            "size mismatch for {name}: expected {raw_size} bytes, got {written}"
        ));
    }
    let got = to_hex(&hasher.finalize());
    if !got.eq_ignore_ascii_case(sha256_hex) {
        return Err(format!("checksum mismatch for {name}"));
    }
    Ok(())
}

pub(crate) fn install_gzip_model(
    reader: impl Read,
    target_dir: &Path,
    name: &str,
    raw_size: u64,
    sha256_hex: &str,
    on_progress: &mut dyn FnMut(u64),
) -> Result<PathBuf, String> {
    fs::create_dir_all(target_dir).map_err(|e| format!("create model directory failed: {e}"))?;
    let part = target_dir.join(format!("{name}.part"));
    let target = target_dir.join(name);
    let result = write_verified_gzip(reader, &part, name, raw_size, sha256_hex, on_progress);
    if let Err(err) = result {
        let _ = fs::remove_file(&part);
        return Err(err);
    }
    if let Err(e) = fs::rename(&part, &target) {
        let _ = fs::remove_file(&part);
        return Err(format!("rename failed: {e}"));
    }
    Ok(target)
}

pub fn ensure_model_file(
    dir: &Path,
    file: &ModelFile,
    on_progress: &mut dyn FnMut(Option<u8>),
) -> Result<PathBuf, String> {
    let target = file.path(dir);
    if verify_file(&target, file) {
        on_progress(Some(100));
        return Ok(target);
    }

    let response = ureq::get(&file.url())
        .call()
        .map_err(|e| format!("download failed: {e}"))?;
    let reader = response.into_reader();
    let mut last: Option<u8> = None;
    let path = install_gzip_model(
        reader,
        dir,
        file.name,
        file.raw_size,
        file.sha256,
        &mut |written| {
            let pct = (written
                .min(file.raw_size)
                .saturating_mul(100)
                .checked_div(file.raw_size)
                .unwrap_or(100)) as u8;
            if last != Some(pct) {
                last = Some(pct);
                on_progress(Some(pct));
            }
        },
    )?;
    on_progress(Some(100));
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;

    fn gzip(data: &[u8]) -> Vec<u8> {
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(data).unwrap();
        enc.finish().unwrap()
    }

    #[test]
    fn maps_languages_to_asr_models() {
        assert_eq!(asr_model_for_lang("en").name, EN_MODEL_FILE.name);
        assert_eq!(asr_model_for_lang("hi").name, HI_UR_MODEL_FILE.name);
        assert_eq!(asr_model_for_lang("ur").name, HI_UR_MODEL_FILE.name);
        assert_eq!(asr_model_for_lang("unknown").name, EN_MODEL_FILE.name);
    }

    #[test]
    fn installs_verified_gzip_model() {
        let payload = b"hello model";
        let dir = tempfile::tempdir().unwrap();
        let seen = std::cell::RefCell::new(Vec::<u64>::new());
        let path = install_gzip_model(
            &gzip(payload)[..],
            dir.path(),
            "test.bin",
            payload.len() as u64,
            &sha256_hex(payload),
            &mut |n| seen.borrow_mut().push(n),
        )
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), payload);
        assert!(!dir.path().join("test.bin.part").exists());
        assert!(!seen.borrow().is_empty());
    }

    #[test]
    fn rejects_wrong_hash_and_keeps_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("test.bin");
        std::fs::write(&target, b"old").unwrap();
        let err = install_gzip_model(
            &gzip(b"new")[..],
            dir.path(),
            "test.bin",
            3,
            "0000000000000000000000000000000000000000000000000000000000000000",
            &mut |_| {},
        )
        .unwrap_err();
        assert!(err.contains("checksum"), "{err}");
        assert_eq!(std::fs::read(&target).unwrap(), b"old");
        assert!(!dir.path().join("test.bin.part").exists());
    }

    #[test]
    fn rejects_wrong_size_and_truncated_gzip() {
        let dir = tempfile::tempdir().unwrap();
        let payload = b"hello";
        let sha = sha256_hex(payload);
        let err = install_gzip_model(
            &gzip(payload)[..],
            dir.path(),
            "size.bin",
            999,
            &sha,
            &mut |_| {},
        )
        .unwrap_err();
        assert!(err.contains("size"), "{err}");
        assert!(!dir.path().join("size.bin").exists());

        let err = install_gzip_model(
            &b"not gzip"[..],
            dir.path(),
            "bad.bin",
            5,
            &sha,
            &mut |_| {},
        )
        .unwrap_err();
        assert!(err.contains("gzip"), "{err}");
        assert!(!dir.path().join("bad.bin").exists());
    }
}
