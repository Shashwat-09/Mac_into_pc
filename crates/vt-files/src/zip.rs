//! Writes ZIPs. No program of Windows is started for it: one that does not answer would keep us waiting for ever, and its tar
//! breaks names outside of ASCII. Every name goes in as it is, in UTF-8.
use crate::folder::verb;
use flate2::{write::DeflateEncoder, Compression, Crc};
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

/// From here on a number needs the long fields of a ZIP.
const FULL: u64 = 0xFFFF_FFFF;
const MANY: u64 = 0xFFFF;
/// So much is read at once.
const PART: usize = 256 * 1024;

struct Entry { name: String, is_dir: bool, time: u32, sum: u32, size: u64, packed: u64, at: u64, big: bool }

/// Numbers with their width in bytes, the lowest byte first.
fn le(fields: &[(u64, usize)]) -> Vec<u8> { fields.iter().flat_map(|(v, n)| v.to_le_bytes().into_iter().take(*n)).collect() }

impl Entry {
    /// What both headers say, from the version to the length of the name.
    fn facts(&self) -> [(u64, usize); 8] {
        let (packed, size) = if self.big { (FULL, FULL) } else { (self.packed, self.size) };
        [(if self.big { 45 } else { 20 }, 2), (0x800, 2), (if self.size > 0 { 8 } else { 0 }, 2), (self.time.into(), 4), (self.sum.into(), 4), (packed, 4), (size, 4), (self.name.len() as u64, 2)]
    }
    fn local(&self) -> Vec<u8> {
        let more = if self.big { le(&[(1, 2), (16, 2), (self.size, 8), (self.packed, 8)]) } else { Vec::new() };
        [le(&[(0x0403_4B50, 4)]), le(&self.facts()), le(&[(more.len() as u64, 2)]), self.name.clone().into_bytes(), more].concat()
    }
    fn central(&self) -> Vec<u8> {
        let far = self.at >= FULL;
        let mut long = if self.big { le(&[(self.size, 8), (self.packed, 8)]) } else { Vec::new() };
        if far { long.extend(le(&[(self.at, 8)])); }
        let more = if long.is_empty() { long } else { [le(&[(1, 2), (long.len() as u64, 2)]), long].concat() };
        let kind = if self.is_dir { 0x10 } else { 0x20 };
        [le(&[(0x0201_4B50, 4), (45, 2)]), le(&self.facts()), le(&[(more.len() as u64, 2), (0, 6), (kind, 4), (if far { FULL } else { self.at }, 4)]), self.name.clone().into_bytes(), more].concat()
    }
}

/// The last words of a ZIP: how many entries there are and where their list stands.
fn end(count: u64, len: u64, start: u64) -> Vec<u8> {
    let mut all = Vec::new();
    if count >= MANY || len >= FULL || start >= FULL {
        all = le(&[(0x0606_4B50, 4), (44, 8), (45, 2), (45, 2), (0, 8), (count, 8), (count, 8), (len, 8), (start, 8), (0x0706_4B50, 4), (0, 4), (start + len, 8), (1, 4)]);
    }
    all.extend(le(&[(0x0605_4B50, 4), (0, 4), (count.min(MANY), 2), (count.min(MANY), 2), (len.min(FULL), 4), (start.min(FULL), 4), (0, 2)]));
    all
}

/// Local time as DOS wrote it: from 1980 on, in steps of two seconds.
fn dos_time(time: u64) -> u32 {
    let (time, mut utc, mut t) = (FILETIME { dwLowDateTime: time as u32, dwHighDateTime: (time >> 32) as u32 }, SYSTEMTIME::default(), SYSTEMTIME::default());
    let known = unsafe { FileTimeToSystemTime(&time, &mut utc).and_then(|()| SystemTimeToTzSpecificLocalTime(None, &utc, &mut t)) }.is_ok();
    if !known || !(1980..=2107).contains(&t.wYear) { return (1 << 21) | (1 << 16); }
    // each with its width in bits
    [(t.wYear - 1980, 7), (t.wMonth, 4), (t.wDay, 5), (t.wHour, 5), (t.wMinute, 6), (t.wSecond / 2, 5)].into_iter().fold(0, |all, (v, n)| (all << n) | u32::from(v))
}

/// Counts what goes through it.
struct Counted<'a, W> { to: &'a mut W, n: u64 }
impl<W: Write> Write for Counted<'_, W> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> { let n = self.to.write(b)?; self.n += n as u64; Ok(n) }
    fn flush(&mut self) -> io::Result<()> { self.to.flush() }
}

/// Writes these into a new file: the name in the ZIP, the path, and whether it is a folder. After an error a part may be left there.
pub(crate) fn write(zip: &Path, all: &[(String, PathBuf, bool)]) -> io::Result<()> {
    let mut to = BufWriter::new(File::create_new(verb(zip))?);
    let (mut at, mut list) = (0, Vec::new());
    for (name, path, is_dir) in all {
        let file = if *is_dir { None } else { Some(File::open(verb(path))?) };
        let m = file.as_ref().map_or_else(|| fs::metadata(verb(path)), File::metadata)?;
        let whole = if *is_dir { 0 } else { m.len() };
        // A little below the limit: what cannot be packed grows by a few bytes.
        let mut e = Entry { name: if *is_dir { format!("{name}/") } else { name.clone() }, is_dir: *is_dir, time: dos_time(m.last_write_time()), sum: 0, size: 0, packed: 0, at, big: whole >= 0xFFF0_0000 };
        if e.name.len() as u64 > MANY { return Err(io::Error::other("a name is too long")); }
        let head = e.local();
        to.write_all(&head)?;
        // What is added to the file from now on is left out, so this ends also for a file that grows and grows.
        if let Some(file) = file.filter(|_| whole > 0) {
            let (mut file, mut part, mut sum) = (file.take(whole), vec![0; PART], Crc::new());
            let mut packer = DeflateEncoder::new(Counted { to: &mut to, n: 0 }, Compression::default());
            loop {
                let n = match file.read(&mut part) { Err(e) if e.kind() == io::ErrorKind::Interrupted => continue, n => n? };
                if n == 0 { break; }
                sum.update(&part[..n]);
                e.size += n as u64;
                packer.write_all(&part[..n])?;
            }
            // One that has become empty since says "not packed", and nothing follows its name.
            if e.size > 0 { e.packed = packer.finish()?.n; }
            e.sum = sum.sum();
        }
        to.seek(SeekFrom::Start(at))?;
        to.write_all(&e.local())?;
        at += head.len() as u64 + e.packed;
        to.seek(SeekFrom::Start(at))?;
        list.push(e);
    }
    let mut len = 0;
    for e in &list { let c = e.central(); to.write_all(&c)?; len += c.len() as u64; }
    to.write_all(&end(list.len() as u64, len, at))?;
    to.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::Temp;

    fn unpacked(packed: &[u8]) -> Vec<u8> {
        let mut all = Vec::new();
        let mut d = flate2::read::DeflateDecoder::new(packed);
        d.read_to_end(&mut all).unwrap();
        assert_eq!(d.total_in(), packed.len() as u64, "nothing after its end");
        all
    }
    fn sum(b: &[u8]) -> u32 { let mut c = Crc::new(); c.update(b); c.sum() }
    fn number(b: &[u8], at: usize, n: usize) -> usize { b[at..at + n].iter().rev().fold(0, |v, b| v << 8 | usize::from(*b)) }

    #[test]
    fn a_zip_holds_what_was_there() {
        let t = Temp::new();
        let (text, zip) = ((0..700_000).map(|i| b"plain words "[i % 12]).collect::<Vec<u8>>(), t.0.join("a.zip"));
        let long = t.0.join("Zahnr\u{E4}der \u{65E5}\u{672C}.txt");
        fs::write(&long, &text).unwrap();
        fs::write(t.0.join("empty"), "").unwrap();
        let all = [("Room".to_string(), t.0.clone(), true), ("Room/Zahnr\u{E4}der \u{65E5}\u{672C}.txt".into(), long, false), ("-@[ab]|".into(), t.0.join("empty"), false)];
        write(&zip, &all).unwrap();
        let b = fs::read(&zip).unwrap();
        let tail = b.len() - 22;
        assert_eq!((number(&b, tail, 4), number(&b, tail + 10, 2)), (0x0605_4B50, 3));
        let mut at = number(&b, tail + 16, 4);
        assert_eq!(at + number(&b, tail + 12, 4), tail);
        for (name, size) in [("Room/", 0), ("Room/Zahnr\u{E4}der \u{65E5}\u{672C}.txt", text.len()), ("-@[ab]|", 0)] {
            let (n, start, packed) = (number(&b, at + 28, 2), number(&b, at + 42, 4), number(&b, at + 20, 4));
            assert_eq!((number(&b, at, 4), &b[at + 46..at + 46 + n], number(&b, at + 24, 4)), (0x0201_4B50, name.as_bytes(), size));
            // Both headers say the same, and between the names lies the content.
            assert_eq!((number(&b, start, 4), &b[start + 4..start + 28], &b[start + 30..start + 30 + n]), (0x0403_4B50, &b[at + 6..at + 30], name.as_bytes()));
            if size > 0 { assert!(unpacked(&b[start + 30 + n..start + 30 + n + packed]) == text && packed < size / 50 && number(&b, at + 16, 4) == sum(&text) as usize); }
            assert!((1980..2108).contains(&(1980 + number(&b, at + 14, 2) / 512)));
            at += 46 + n;
        }
        assert_eq!(at, tail);
        assert!(write(&zip, &all).is_err() && fs::read(&zip).unwrap() == b); // never over another file
        assert!(write(&t.0.join("b.zip"), &[("x".into(), t.0.join("gone"), false)]).is_err());
    }

    #[test]
    fn more_than_the_short_fields_can_say() {
        let e = |size, at| Entry { name: "a".into(), is_dir: false, time: 0, sum: 1, size, packed: size, at, big: size >= 0xFFF0_0000 };
        let c = e(5 << 30, 6 << 30).central();
        assert_eq!((number(&c, 20, 4), number(&c, 24, 4), number(&c, 30, 2), number(&c, 42, 4)), (FULL as usize, FULL as usize, 28, FULL as usize));
        assert_eq!((number(&c, 47, 2), number(&c, 49, 2), number(&c, 51, 8), number(&c, 59, 8), number(&c, 67, 8)), (1, 24, 5 << 30, 5 << 30, 6 << 30));
        assert_eq!((e(7, 6 << 30).central().len(), e(7, 7).central().len(), e(7, 7).local().len(), e(5 << 30, 0).local().len()), (47 + 12, 47, 31, 31 + 20));
        assert_eq!((end(3, 9, 9).len(), end(65_535, 9, 9).len(), end(3, 9, FULL).len()), (22, 98, 98));
    }
}
