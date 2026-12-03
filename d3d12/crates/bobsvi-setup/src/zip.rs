//! A small zip reader for the archives the fetch commands open: NuGet's package of the Agility SDK and NVIDIA's
//! Streamline release. Entries are stored or deflated (raw inflate through zlib-rs); each is checked against the
//! size and CRC-32 its directory gives. The archive is read through [`Source`], a file on disk or a file on a
//! server read by byte ranges, so the few entries wanted come out of a large archive without the rest of it.
//!
//! Entry names are untrusted: [`safe_path`] refuses any that would leave the folder they are extracted into.

use std::borrow::Cow;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};

/// What a zip is read from: bytes by their place.
pub(crate) trait Source {
    /// The whole length in bytes.
    fn size(&self) -> u64;
    /// Bytes `first..=last` (`last` below [`Source::size`]).
    fn range(&mut self, first: u64, last: u64) -> Result<Vec<u8>>;
}

/// A zip in memory.
impl Source for &[u8] {
    fn size(&self) -> u64 {
        self.len() as u64
    }

    fn range(&mut self, first: u64, last: u64) -> Result<Vec<u8>> {
        let first = usize::try_from(first)?;
        let last = usize::try_from(last)?;
        self.get(first..=last)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| anyhow!("bytes {first}-{last} are past the end"))
    }
}

/// A zip on disk.
pub(crate) struct FileSource {
    file: File,
    size: u64,
}

impl FileSource {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        let file =
            File::open(path).with_context(|| format!("could not open {}", path.display()))?;
        let size = file.metadata()?.len();
        Ok(Self { file, size })
    }
}

impl Source for FileSource {
    fn size(&self) -> u64 {
        self.size
    }

    fn range(&mut self, first: u64, last: u64) -> Result<Vec<u8>> {
        if last < first || last >= self.size {
            bail!("bytes {first}-{last} are past the end");
        }
        let mut bytes = vec![0; usize::try_from(last - first + 1)?];
        self.file.seek(SeekFrom::Start(first))?;
        self.file.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

/// How much of the end is read to find the directory (the end record's comment can be up to 64 KB long; the
/// script read 2 MB, which usually holds the whole directory too).
const TAIL: u64 = 2 << 20;

/// An entry larger than this is refused: none of the files wanted is near it, and a damaged or hostile
/// archive could otherwise claim gigabytes.
const MAX_ENTRY: u64 = 1 << 30;

const END_SIGNATURE: u32 = 0x0605_4b50;
const DIRECTORY_SIGNATURE: u32 = 0x0201_4b50;
const HEADER_SIGNATURE: u32 = 0x0403_4b50;

/// One file in the archive's directory.
#[derive(Debug, Clone)]
pub(crate) struct Entry {
    /// Its path in the archive, as written there (UTF-8; '/' between folders, by the format).
    pub(crate) name: String,
    method: u16,
    flags: u16,
    crc: u32,
    packed: u64,
    /// Its length unpacked.
    pub(crate) size: u64,
    header_at: u64,
    name_len: u64,
    /// One of its numbers is in a zip64 extra field, which this reader does not read.
    zip64: bool,
}

#[cfg(test)]
impl Entry {
    /// A folder rather than a file.
    pub(crate) fn is_dir(&self) -> bool {
        self.name.ends_with(['/', '\\'])
    }
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// Where the end-of-directory record starts in the archive's last bytes: the last place that carries its
/// signature with room for the record after it.
fn find_end(tail: &[u8]) -> Option<usize> {
    (0..=tail.len().checked_sub(22)?)
        .rev()
        .find(|&i| u32_at(tail, i) == END_SIGNATURE)
}

/// The directory's entries, read up to the first that does not carry the directory's signature.
fn parse_directory(dir: &[u8]) -> Result<Vec<Entry>> {
    let mut entries = Vec::new();
    let mut at = 0;
    while at + 46 <= dir.len() && u32_at(dir, at) == DIRECTORY_SIGNATURE {
        let name_len = usize::from(u16_at(dir, at + 28));
        let extra_len = usize::from(u16_at(dir, at + 30));
        let note_len = usize::from(u16_at(dir, at + 32));
        let name = dir
            .get(at + 46..at + 46 + name_len)
            .context("the zip directory is cut short")?;
        let (packed, size, header_at) = (
            u32_at(dir, at + 20),
            u32_at(dir, at + 24),
            u32_at(dir, at + 42),
        );
        entries.push(Entry {
            name: String::from_utf8_lossy(name).into_owned(),
            method: u16_at(dir, at + 10),
            flags: u16_at(dir, at + 8),
            crc: u32_at(dir, at + 16),
            packed: u64::from(packed),
            size: u64::from(size),
            header_at: u64::from(header_at),
            name_len: name_len as u64,
            zip64: [packed, size, header_at].contains(&u32::MAX),
        });
        at += 46 + name_len + extra_len + note_len;
    }
    Ok(entries)
}

/// An archive open for reading.
pub(crate) struct Archive<S: Source> {
    source: S,
    entries: Vec<Entry>,
}

impl<S: Source> Archive<S> {
    /// Reads the directory: the archive's last bytes (2 MB at most) for its end record, then the directory
    /// itself where those bytes do not already hold it.
    pub(crate) fn open(mut source: S) -> Result<Self> {
        let size = source.size();
        if size < 22 {
            bail!("no zip directory found");
        }
        let tail_len = size.min(TAIL);
        let tail = source.range(size - tail_len, size - 1)?;
        let tail_at = size - tail.len() as u64;
        let end = find_end(&tail).context("no zip directory found")?;
        let dir_size = u64::from(u32_at(&tail, end + 12));
        let dir_at = u64::from(u32_at(&tail, end + 16));
        if dir_at == u64::from(u32::MAX) {
            bail!("a zip64 archive");
        }
        if dir_at + dir_size > size {
            bail!("the zip directory runs past the end of the archive");
        }
        let dir: Cow<[u8]> = if dir_size == 0 {
            Cow::Borrowed(&[])
        } else if dir_at >= tail_at {
            let from = usize::try_from(dir_at - tail_at)?;
            Cow::Borrowed(&tail[from..from + usize::try_from(dir_size)?])
        } else {
            Cow::Owned(source.range(dir_at, dir_at + dir_size - 1)?)
        };
        let entries = parse_directory(&dir)?;
        Ok(Self { source, entries })
    }

    pub(crate) fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The index of the entry named `name` (case ignored, as the file system and PowerShell's -eq ignore it).
    pub(crate) fn find(&self, name: &str) -> Option<usize> {
        self.entries
            .iter()
            .position(|e| e.name.eq_ignore_ascii_case(name))
    }

    /// Entry `index` unpacked, checked against its directory's length and CRC-32. Its own header and bytes are
    /// asked for at once, with 2 KB of room for the header's extra field as the script asked; a longer one
    /// costs a second read.
    pub(crate) fn read(&mut self, index: usize) -> Result<Vec<u8>> {
        let entry = self.entries.get(index).context("no such entry")?.clone();
        let name = &entry.name;
        if entry.zip64 {
            bail!("{name} is in zip64 form, which this does not read");
        }
        if entry.flags & 1 != 0 {
            bail!("{name} is encrypted");
        }
        if entry.method != 0 && entry.method != 8 {
            bail!(
                "{name} is packed in a way this does not know ({})",
                entry.method
            );
        }
        if entry.size > MAX_ENTRY {
            bail!(
                "{name} is larger than this takes out ({} bytes)",
                entry.size
            );
        }
        let size = self.source.size();
        if entry.header_at + 30 > size {
            bail!("no file header for {name}");
        }
        let last = (entry.header_at + 30 + entry.name_len + 2048 + entry.packed - 1).min(size - 1);
        let piece = self.source.range(entry.header_at, last)?;
        if piece.len() < 30 || u32_at(&piece, 0) != HEADER_SIGNATURE {
            bail!("no file header for {name}");
        }
        let data_at = 30 + u64::from(u16_at(&piece, 26)) + u64::from(u16_at(&piece, 28));
        let packed: Cow<[u8]> = if data_at + entry.packed <= piece.len() as u64 {
            let from = usize::try_from(data_at)?;
            Cow::Borrowed(&piece[from..from + usize::try_from(entry.packed)?])
        } else {
            let first = entry.header_at + data_at;
            if first + entry.packed > size {
                bail!("{name} runs past the end of the archive");
            }
            if entry.packed == 0 {
                Cow::Borrowed(&[])
            } else {
                Cow::Owned(self.source.range(first, first + entry.packed - 1)?)
            }
        };
        let bytes = if entry.method == 0 {
            packed.into_owned()
        } else {
            inflate(&packed, entry.size, name)?
        };
        if bytes.len() as u64 != entry.size {
            bail!(
                "{name} came out {} bytes long, not {}",
                bytes.len(),
                entry.size
            );
        }
        if zlib_rs::crc32::crc32(0, &bytes) != entry.crc {
            bail!("{name} is damaged: its CRC-32 does not match");
        }
        Ok(bytes)
    }
}

/// Raw deflate data unpacked; refused where it comes out longer than `size` or stops short of its end.
pub(crate) fn inflate(packed: &[u8], size: u64, name: &str) -> Result<Vec<u8>> {
    use zlib_rs::{Inflate, InflateFlush, Status};
    let mut stream = Inflate::new(false, 15);
    let mut out = Vec::with_capacity(usize::try_from(size.min(64 << 20))?);
    let mut chunk = vec![0u8; 256 << 10];
    let mut input = packed;
    loop {
        let (before_in, before_out) = (stream.total_in(), stream.total_out());
        let status = stream
            .decompress(input, &mut chunk, InflateFlush::NoFlush)
            .map_err(|e| anyhow!("{name} is damaged: {}", e.as_str()))?;
        let used = usize::try_from(stream.total_in() - before_in)?;
        let made = usize::try_from(stream.total_out() - before_out)?;
        input = &input[used..];
        out.extend_from_slice(&chunk[..made]);
        if out.len() as u64 > size {
            bail!("{name} comes out longer than its directory says ({size} bytes)");
        }
        match status {
            Status::StreamEnd => return Ok(out),
            Status::Ok | Status::BufError if used == 0 && made == 0 => {
                bail!("{name} is damaged: its data ends early")
            }
            Status::Ok | Status::BufError => {}
        }
    }
}

/// Names Windows keeps for devices, refused as file names whatever their extension.
const DEVICE_NAMES: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// An entry's name as a path below the folder it goes into, or an error where it would leave that folder or
/// cannot be a Windows file name: an absolute path, a drive or stream (`:`), a `..` (also with the dots and
/// spaces Windows drops from the end of a name), a device name, or characters Windows refuses. `/` and `\`
/// both separate folders.
pub(crate) fn safe_path(name: &str) -> Result<PathBuf> {
    let refuse = |why: &str| Err(anyhow!("refused {name:?} from the archive: {why}"));
    if name.starts_with(['/', '\\']) {
        return refuse("an absolute path");
    }
    let mut path = PathBuf::new();
    for part in name.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part.trim_end_matches(['.', ' ']).is_empty() {
            return refuse("it points outside the folder");
        }
        if part.contains(':') {
            return refuse("a drive or a stream");
        }
        if part.chars().any(|c| c < ' ' || "<>\"|?*".contains(c)) {
            return refuse("characters Windows does not take in a name");
        }
        let stem = part
            .split('.')
            .next()
            .unwrap_or(part)
            .trim_end()
            .to_ascii_lowercase();
        if DEVICE_NAMES.contains(&stem.as_str()) {
            return refuse("a device's name");
        }
        path.push(part);
    }
    if path.as_os_str().is_empty() {
        return refuse("an empty name");
    }
    Ok(path)
}

/// Unpacks every entry of the zip at `zip` into `into`. Every name is checked first: one unsafe name and
/// nothing is written. The files written, in the archive's order. (The commands take named entries only;
/// this whole-archive form is what the tests unpack Compress-Archive's and hand-made zips with.)
#[cfg(test)]
pub(crate) fn extract_all(zip: &Path, into: &Path) -> Result<Vec<PathBuf>> {
    let mut archive = Archive::open(FileSource::open(zip)?)?;
    let targets = archive
        .entries()
        .iter()
        .map(|e| Ok((into.join(safe_path(&e.name)?), e.is_dir())))
        .collect::<Result<Vec<_>>>()?;
    let mut written = Vec::new();
    for (index, (target, is_dir)) in targets.into_iter().enumerate() {
        if is_dir {
            std::fs::create_dir_all(&target)?;
            continue;
        }
        let bytes = archive.read(index)?;
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&target, bytes)
            .with_context(|| format!("could not write {}", target.display()))?;
        written.push(target);
    }
    Ok(written)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A zip of `files` (name, bytes, deflated or stored), with the given comment after its directory.
    pub(crate) fn build_zip(files: &[(&str, &[u8], bool)], comment: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut dir = Vec::new();
        for &(name, data, deflate) in files {
            let packed = if deflate {
                let config = zlib_rs::DeflateConfig {
                    window_bits: -15,
                    ..zlib_rs::DeflateConfig::new(6)
                };
                let mut buf = vec![0u8; zlib_rs::compress_bound(data.len()) + 64];
                let (packed, rc) = zlib_rs::compress_slice(&mut buf, data, config);
                assert_eq!(rc, zlib_rs::ReturnCode::Ok);
                packed.to_vec()
            } else {
                data.to_vec()
            };
            let method: u16 = if deflate { 8 } else { 0 };
            let crc = zlib_rs::crc32::crc32(0, data);
            let header_at = out.len() as u32;
            let mut common = Vec::new();
            common.extend_from_slice(&20u16.to_le_bytes()); // version needed
            common.extend_from_slice(&0u16.to_le_bytes()); // flags
            common.extend_from_slice(&method.to_le_bytes());
            common.extend_from_slice(&0u32.to_le_bytes()); // time and date
            common.extend_from_slice(&crc.to_le_bytes());
            common.extend_from_slice(&(packed.len() as u32).to_le_bytes());
            common.extend_from_slice(&(data.len() as u32).to_le_bytes());
            common.extend_from_slice(&(name.len() as u16).to_le_bytes());
            common.extend_from_slice(&0u16.to_le_bytes()); // extra field
            out.extend_from_slice(&HEADER_SIGNATURE.to_le_bytes());
            out.extend_from_slice(&common);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&packed);
            dir.extend_from_slice(&DIRECTORY_SIGNATURE.to_le_bytes());
            dir.extend_from_slice(&20u16.to_le_bytes()); // made by
            dir.extend_from_slice(&common);
            dir.extend_from_slice(&[0; 6]); // comment length, disk, internal attributes
            dir.extend_from_slice(&0u32.to_le_bytes()); // external attributes
            dir.extend_from_slice(&header_at.to_le_bytes());
            dir.extend_from_slice(name.as_bytes());
        }
        let dir_at = out.len() as u32;
        out.extend_from_slice(&dir);
        out.extend_from_slice(&END_SIGNATURE.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(dir.len() as u32).to_le_bytes());
        out.extend_from_slice(&dir_at.to_le_bytes());
        out.extend_from_slice(&(comment.len() as u16).to_le_bytes());
        out.extend_from_slice(comment);
        out
    }

    fn sample() -> Vec<u8> {
        (0..200_000u32)
            .flat_map(|i| (i % 251).to_le_bytes())
            .collect()
    }

    #[test]
    fn stored_and_deflated_entries() {
        let big = sample();
        let zip = build_zip(
            &[
                ("a.txt", b"hello", false),
                ("dir/b.bin", &big, true),
                ("empty", b"", true),
                ("dir/", b"", false),
            ],
            b"a comment",
        );
        let mut archive = Archive::open(zip.as_slice()).unwrap();
        let names: Vec<&str> = archive.entries().iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["a.txt", "dir/b.bin", "empty", "dir/"]);
        assert_eq!(archive.read(0).unwrap(), b"hello");
        assert_eq!(archive.read(1).unwrap(), big);
        assert!(archive.read(2).unwrap().is_empty());
        assert_eq!(archive.find("DIR/B.BIN"), Some(1));
        assert!(archive.entries()[3].is_dir());
    }

    #[test]
    fn directory_outside_the_tail() {
        // An archive longer than the 2 MB tail, so its directory is asked for on its own.
        let filler: Vec<u8> = (0..3_000_000u32).map(|i| (i * 7 % 256) as u8).collect();
        let zip = build_zip(
            &[("filler", &filler, false), ("x", b"x", false)],
            &vec![b'c'; 60_000],
        );
        let mut archive = Archive::open(zip.as_slice()).unwrap();
        assert_eq!(archive.read(1).unwrap(), b"x");
        assert_eq!(archive.read(0).unwrap(), filler);
    }

    #[test]
    fn damage_is_caught() {
        let zip = build_zip(&[("a.txt", b"hello world", false)], b"");
        // A byte of the data changed: the CRC-32 no longer matches.
        let mut bad = zip.clone();
        bad[30 + 5] ^= 1;
        let err = Archive::open(bad.as_slice())
            .unwrap()
            .read(0)
            .unwrap_err()
            .to_string();
        assert!(err.contains("CRC-32"), "{err}");
        // Deflated data cut short, or longer than its directory says.
        let data = sample();
        let zip = build_zip(&[("b", &data, true)], b"");
        let packed = &zip[31..31 + u32_at(&zip, 18) as usize];
        assert_eq!(inflate(packed, data.len() as u64, "b").unwrap(), data);
        let err = inflate(&packed[..packed.len() / 2], data.len() as u64, "b")
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("ends early") || err.contains("damaged"),
            "{err}"
        );
        let err = inflate(packed, data.len() as u64 - 1, "b")
            .unwrap_err()
            .to_string();
        assert!(err.contains("longer"), "{err}");
        // No end record at all.
        assert!(Archive::open(&b"not a zip at all, just text"[..]).is_err());
    }

    #[test]
    fn crc32_is_the_zip_one() {
        assert_eq!(zlib_rs::crc32::crc32(0, b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn unsafe_names_are_refused() {
        for bad in [
            "../evil.txt",
            "..\\evil.txt",
            "a/../../evil.txt",
            "a\\..\\..\\evil.txt",
            "/etc/passwd",
            "\\Windows\\evil.dll",
            "C:/evil.txt",
            "C:evil.txt",
            "file.txt:stream",
            ".. /evil.txt",
            "... /evil.txt",
            "a/../b",
            "NUL",
            "aux.txt",
            "dir/com1.dll",
            "a\u{1}b",
            "what?.txt",
            "",
            "/",
        ] {
            assert!(safe_path(bad).is_err(), "{bad:?} was taken");
        }
        assert_eq!(
            safe_path("bin/x64/sl.common.dll").unwrap(),
            Path::new("bin\\x64\\sl.common.dll")
        );
        assert_eq!(
            safe_path("bin\\x64\\./a.txt").unwrap(),
            Path::new("bin\\x64\\a.txt")
        );
        assert_eq!(safe_path("console.txt").unwrap(), Path::new("console.txt"));
    }

    #[test]
    fn extract_all_writes_files() {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("t.zip");
        let big = sample();
        std::fs::write(
            &zip,
            build_zip(
                &[
                    ("top/a.txt", b"stored", false),
                    ("top/sub/b.bin", &big, true),
                ],
                b"",
            ),
        )
        .unwrap();
        let into = dir.path().join("out");
        let written = extract_all(&zip, &into).unwrap();
        assert_eq!(written.len(), 2);
        assert_eq!(std::fs::read(into.join("top\\a.txt")).unwrap(), b"stored");
        assert_eq!(std::fs::read(into.join("top\\sub\\b.bin")).unwrap(), big);
    }

    #[test]
    fn extract_all_refuses_traversal_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let into = dir.path().join("out");
        for bad in [
            "../evil.txt",
            "..\\evil.txt",
            "ok/../../evil.txt",
            "C:/evil.txt",
        ] {
            let zip = dir.path().join("bad.zip");
            std::fs::write(
                &zip,
                build_zip(&[("good.txt", b"good", false), (bad, b"evil", false)], b""),
            )
            .unwrap();
            let err = extract_all(&zip, &into).unwrap_err().to_string();
            assert!(err.contains("refused"), "{bad}: {err}");
            assert!(
                !into.join("good.txt").exists(),
                "{bad}: a file was written before the refusal"
            );
            assert!(!dir.path().join("evil.txt").exists());
        }
    }

    /// Runs PowerShell with `script`; false where there is no PowerShell to run.
    fn powershell(script: &str) -> bool {
        match std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                script,
            ])
            .output()
        {
            Ok(out) => {
                assert!(
                    out.status.success(),
                    "PowerShell: {}",
                    String::from_utf8_lossy(&out.stderr)
                );
                true
            }
            Err(_) => false,
        }
    }

    #[test]
    fn compress_archive_zip() {
        // A zip as Windows PowerShell's Compress-Archive makes it (deflated, and in Windows PowerShell 5.1 with
        // '\' between folders), with an entry added by .NET's ZipFile at NoCompression beside it (.NET Framework
        // writes that as deflate's stored blocks, method 8; the hand-made zips above have method 0 entries).
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        std::fs::create_dir_all(src.join("sub")).unwrap();
        let big: Vec<u8> = (0..300_000u32).map(|i| (i % 97) as u8).collect();
        std::fs::write(src.join("a.txt"), b"plain text").unwrap();
        std::fs::write(src.join("sub").join("big.bin"), &big).unwrap();
        let zip = dir.path().join("made.zip");
        let script = format!(
            "Compress-Archive -Path '{}\\*' -DestinationPath '{}'; \
             Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem; \
             $z = [IO.Compression.ZipFile]::Open('{}', 'Update'); \
             [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($z, '{}', 'stored/a.txt', [IO.Compression.CompressionLevel]::NoCompression); \
             $z.Dispose()",
            src.display(),
            zip.display(),
            zip.display(),
            src.join("a.txt").display()
        );
        if !powershell(&script) {
            eprintln!("no PowerShell here: skipped");
            return;
        }
        let into = dir.path().join("out");
        let written = extract_all(&zip, &into).unwrap();
        assert_eq!(written.len(), 3, "{written:?}");
        assert_eq!(std::fs::read(into.join("a.txt")).unwrap(), b"plain text");
        assert_eq!(
            std::fs::read(into.join("sub").join("big.bin")).unwrap(),
            big
        );
        assert_eq!(
            std::fs::read(into.join("stored").join("a.txt")).unwrap(),
            b"plain text"
        );
        let mut archive = Archive::open(FileSource::open(&zip).unwrap()).unwrap();
        let stored = archive.find("stored/a.txt").unwrap();
        assert_eq!(archive.read(stored).unwrap(), b"plain text");
        // Compress-Archive's own names, whichever separator this PowerShell wrote.
        let big_entry = archive
            .entries()
            .iter()
            .position(|e| e.name.replace('\\', "/") == "sub/big.bin")
            .unwrap();
        assert_eq!(archive.entries()[big_entry].method, 8);
        assert_eq!(archive.read(big_entry).unwrap(), big);
    }
}
