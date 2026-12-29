//! Quick editing of text files in the preview pane.
//!
//! The whole file is loaded, its encoding (UTF-8 with or without BOM,
//! UTF-16 LE / BE with BOM, or ANSI Windows-1252) and its line endings
//! (CRLF / LF) are kept, and it is written back in place (attributes,
//! permissions and creation date stay as they were).

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Larger files are only previewed (the editor lays out the whole text).
pub const EDIT_MAX: u64 = 4 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    /// Windows-1252 ("ANSI" on Western Windows).
    Ansi,
}

impl Encoding {
    pub fn label(self) -> &'static str {
        match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf8Bom => "UTF-8 BOM",
            Encoding::Utf16Le => "UTF-16 LE",
            Encoding::Utf16Be => "UTF-16 BE",
            Encoding::Ansi => "ANSI",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Doc {
    pub path: PathBuf,
    /// Edited text, with '\n' line endings.
    pub text: String,
    /// Text as last loaded / saved (to know whether there are changes).
    pub saved: String,
    pub encoding: Encoding,
    pub crlf: bool,
    pub mtime: Option<SystemTime>,
}

impl Doc {
    pub fn dirty(&self) -> bool {
        self.text != self.saved
    }

    pub fn name(&self) -> String {
        crate::util::file_name_of(&self.path)
    }
}

#[derive(Debug, PartialEq)]
pub enum SaveError {
    /// The file changed on disk since it was opened (another program).
    Changed,
    Io(String),
}

pub fn load(path: &Path) -> Result<Doc, String> {
    let md = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if md.len() > EDIT_MAX {
        return Err(crate::i18n::t("This file is too large to be edited here (4 MB maximum).").to_string());
    }
    if md.permissions().readonly() {
        return Err(crate::i18n::t("This file is read-only.").to_string());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let (text, encoding) = decode(&bytes).ok_or_else(|| crate::i18n::t("This file is not a text file.").to_string())?;
    // Mixed line endings are left exactly as they are.
    let crlf = text.contains("\r\n") && text.matches('\n').count() == text.matches("\r\n").count();
    let text = if crlf { text.replace("\r\n", "\n") } else { text };
    Ok(Doc {
        path: path.to_path_buf(),
        saved: text.clone(),
        text,
        encoding,
        crlf,
        mtime: md.modified().ok(),
    })
}

/// Writes the text back; `force` overwrites a file changed on disk since it
/// was opened. Returns a note when the encoding had to change (characters
/// that ANSI cannot hold: saved as UTF-8).
pub fn save(doc: &mut Doc, force: bool) -> Result<Option<String>, SaveError> {
    if !force {
        let now = std::fs::metadata(&doc.path).and_then(|m| m.modified()).ok();
        if now.is_some() && doc.mtime.is_some() && now != doc.mtime {
            return Err(SaveError::Changed);
        }
    }
    // (Pasted text may bring its own "\r\n".)
    let text = if doc.crlf { doc.text.replace("\r\n", "\n").replace('\n', "\r\n") } else { doc.text.clone() };
    let mut note = None;
    let bytes = match encode(&text, doc.encoding) {
        Some(b) => b,
        None => {
            // ANSI cannot hold some of the typed characters.
            doc.encoding = Encoding::Utf8;
            note = Some(crate::i18n::t("Saved as UTF-8: the text contains characters that ANSI cannot hold.").to_string());
            text.into_bytes()
        }
    };
    write_safely(&doc.path, &bytes).map_err(SaveError::Io)?;
    doc.saved = doc.text.clone();
    doc.mtime = std::fs::metadata(&doc.path).and_then(|m| m.modified()).ok();
    Ok(note)
}

/// Rewrites a file in place (attributes, creation date and permissions
/// kept), after writing the new text in full next to it: if the disk is full
/// nothing is touched, and if the rewrite is cut short the text is not lost.
fn write_safely(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let copy = path.with_file_name(format!("{}.fen-save", crate::util::file_name_of(path)));
    let written = std::fs::File::create(&copy).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_all()
    });
    match written {
        Ok(()) => {}
        // Files cannot be created in this folder: rewrite directly.
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            return std::fs::write(path, bytes).map_err(|e| e.to_string());
        }
        Err(e) => {
            let _ = std::fs::remove_file(&copy);
            return Err(e.to_string());
        }
    }
    let res = std::fs::OpenOptions::new().write(true).open(path).and_then(|mut f| {
        f.write_all(bytes)?;
        f.set_len(bytes.len() as u64)?;
        f.sync_all()
    });
    match res {
        Ok(()) => {
            let _ = std::fs::remove_file(&copy);
            Ok(())
        }
        Err(e) => Err(format!("{e}\n{} {}", crate::i18n::t("The new text was kept in:"), copy.display())),
    }
}

pub fn decode(b: &[u8]) -> Option<(String, Encoding)> {
    if let Some(rest) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return std::str::from_utf8(rest).ok().map(|s| (s.to_string(), Encoding::Utf8Bom));
    }
    if let Some(rest) = b.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(rest, u16::from_le_bytes).map(|s| (s, Encoding::Utf16Le));
    }
    if let Some(rest) = b.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(rest, u16::from_be_bytes).map(|s| (s, Encoding::Utf16Be));
    }
    if b.contains(&0) {
        return None; // binary
    }
    match std::str::from_utf8(b) {
        Ok(s) => Some((s.to_string(), Encoding::Utf8)),
        Err(_) => Some((b.iter().map(|&c| cp1252_char(c)).collect(), Encoding::Ansi)),
    }
}

pub fn encode(text: &str, enc: Encoding) -> Option<Vec<u8>> {
    Some(match enc {
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf8Bom => [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat(),
        Encoding::Utf16Le => [0xFF, 0xFE].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect(),
        Encoding::Utf16Be => [0xFE, 0xFF].into_iter().chain(text.encode_utf16().flat_map(u16::to_be_bytes)).collect(),
        Encoding::Ansi => text.chars().map(cp1252_byte).collect::<Option<Vec<u8>>>()?,
    })
}

fn utf16(b: &[u8], f: fn([u8; 2]) -> u16) -> Option<String> {
    if b.len() % 2 != 0 {
        return None;
    }
    let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| f(*c)).collect();
    String::from_utf16(&units).ok()
}

/// Windows-1252 bytes 0x80..=0x9F (undefined ones map to the C1 controls,
/// like browsers do, so every byte round-trips).
const CP1252_HIGH: [char; 32] = [
    '\u{20AC}', '\u{81}', '\u{201A}', '\u{192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{2C6}', '\u{2030}', '\u{160}',
    '\u{2039}', '\u{152}', '\u{8D}', '\u{17D}', '\u{8F}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}',
    '\u{2013}', '\u{2014}', '\u{2DC}', '\u{2122}', '\u{161}', '\u{203A}', '\u{153}', '\u{9D}', '\u{17E}', '\u{178}',
];

fn cp1252_char(b: u8) -> char {
    match b {
        0x80..=0x9F => CP1252_HIGH[(b - 0x80) as usize],
        _ => b as char,
    }
}

fn cp1252_byte(c: char) -> Option<u8> {
    let u = c as u32;
    if u < 0x80 || (0xA0..=0xFF).contains(&u) {
        return Some(u as u8);
    }
    CP1252_HIGH.iter().position(|&x| x == c).map(|i| 0x80 + i as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodings_round_trip() {
        let text = "Café — 100 € « ok »\nligne 2";
        for enc in [Encoding::Utf8, Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be, Encoding::Ansi] {
            let bytes = encode(text, enc).unwrap();
            assert_eq!(decode(&bytes), Some((text.to_string(), enc)), "{enc:?}");
        }
        // Every ANSI byte round-trips.
        let all: Vec<u8> = (1..=255).collect();
        let (s, enc) = decode(&all).unwrap();
        assert_eq!(enc, Encoding::Ansi);
        assert_eq!(encode(&s, Encoding::Ansi).unwrap(), all);
        assert_eq!(encode("日本", Encoding::Ansi), None);
        assert_eq!(decode(b"a\0b"), None);
    }

    #[test]
    fn edit_keeps_crlf_bom_and_detects_changes() {
        let dir = std::env::temp_dir().join(format!("fen-textedit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("notes.txt");
        std::fs::write(&path, b"\xEF\xBB\xBFun\r\ndeux\r\n").unwrap();
        let mut doc = load(&path).unwrap();
        assert_eq!((doc.encoding, doc.crlf, doc.text.as_str()), (Encoding::Utf8Bom, true, "un\ndeux\n"));
        assert!(!doc.dirty());
        doc.text.push_str("trois é\n");
        assert!(doc.dirty());
        assert_eq!(save(&mut doc, false), Ok(None));
        assert!(!doc.dirty());
        assert_eq!(std::fs::read(&path).unwrap(), "\u{FEFF}un\r\ndeux\r\ntrois é\r\n".as_bytes());
        doc.text = "un\r\ndeux\n".into();
        assert_eq!(save(&mut doc, false), Ok(None));
        assert_eq!(std::fs::read(&path).unwrap(), "\u{FEFF}un\r\ndeux\r\n".as_bytes());

        // Changed by another program meanwhile: not overwritten without force.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&path, b"other").unwrap();
        let t = SystemTime::now() + std::time::Duration::from_secs(5);
        let f = std::fs::File::options().write(true).open(&path).unwrap();
        f.set_modified(t).unwrap();
        drop(f);
        doc.text.push('x');
        assert_eq!(save(&mut doc, false), Err(SaveError::Changed));
        assert_eq!(std::fs::read(&path).unwrap(), b"other");
        assert_eq!(save(&mut doc, true), Ok(None));

        // ANSI file with a character ANSI cannot hold: saved as UTF-8.
        std::fs::write(&path, b"caf\xE9").unwrap();
        let mut doc = load(&path).unwrap();
        assert_eq!((doc.encoding, doc.text.as_str()), (Encoding::Ansi, "café"));
        doc.text.push('日');
        assert!(save(&mut doc, false).unwrap().is_some());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "café日");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mixed_line_endings_and_shorter_text() {
        let d = std::env::temp_dir().join(format!("fen-edit-mixed-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("m.txt");
        std::fs::write(&p, b"a\r\nb\nc\r\n").unwrap();
        let mut doc = load(&p).unwrap();
        save(&mut doc, true).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"a\r\nb\nc\r\n");
        doc.text = "x".into();
        save(&mut doc, true).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"x");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "no temporary file left");
        let _ = std::fs::remove_dir_all(&d);
    }
}
