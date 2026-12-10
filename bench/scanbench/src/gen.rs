//! Deterministic synthetic datasets for the scanning benchmarks and correctness tests.
//!
//! Every dataset is derived from a seed and an entry budget, so the same command always builds the
//! same tree (names, shapes, sizes). File contents are a few repeated bytes, which keeps the disk
//! footprint near the logical sizes requested and makes nothing in the tree resemble user data.
//! The generator refuses to write into a directory that already exists and stops before the disk
//! or inode budget it was given would be exceeded.

use serde::Serialize;
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};

/// xorshift64*: small, deterministic, good enough for shapes and sizes.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            0
        } else {
            self.next() % n
        }
    }
}

#[derive(Default, Serialize, Clone, Debug)]
pub struct Manifest {
    pub seed: u64,
    pub entries_requested: u64,
    /// Every name below the root, the root itself not included.
    pub entries: u64,
    pub files: u64,
    pub dirs: u64,
    pub symlinks: u64,
    pub fifos: u64,
    pub sockets: u64,
    /// Extra names that point to an inode already counted in `files`.
    pub hardlinks: u64,
    /// Sum of file lengths, each inode once.
    pub logical_bytes: u64,
    /// Sum of file lengths, every name (hard links counted again).
    pub logical_bytes_all_names: u64,
    pub sparse_files: u64,
    pub unreadable_dirs: u64,
    pub non_utf8_names: u64,
    pub sections: Vec<(String, u64)>,
}

pub struct Limits {
    pub max_bytes: u64,
    /// Only directories and regular files (FAT, exFAT and NTFS have no symlinks, FIFOs, sockets
    /// or Unix permissions; non-UTF-8 names are refused there too).
    pub plain: bool,
}

struct Gen<'a> {
    rng: Rng,
    m: Manifest,
    budget: u64,
    limits: &'a Limits,
    /// Files eligible for extra hard links.
    linkable: Vec<PathBuf>,
}

impl Gen<'_> {
    fn left(&self) -> u64 {
        self.budget.saturating_sub(self.m.entries)
    }

    fn dir(&mut self, path: &Path) -> std::io::Result<()> {
        fs::create_dir(path)?;
        self.m.entries += 1;
        self.m.dirs += 1;
        Ok(())
    }

    fn file(&mut self, path: &Path, len: u64) -> std::io::Result<()> {
        if self.m.logical_bytes + len > self.limits.max_bytes {
            return Err(std::io::Error::other(format!(
                "disk budget of {} bytes reached",
                self.limits.max_bytes
            )));
        }
        let mut f = fs::File::create_new(path)?;
        if len > 0 {
            let chunk = [b'x'; 4096];
            let mut left = len;
            while left > 0 {
                let n = left.min(chunk.len() as u64) as usize;
                f.write_all(&chunk[..n])?;
                left -= n as u64;
            }
        }
        self.m.entries += 1;
        self.m.files += 1;
        self.m.logical_bytes += len;
        self.m.logical_bytes_all_names += len;
        if self.linkable.len() < 4096 && self.rng.below(64) == 0 {
            self.linkable.push(path.to_path_buf());
        }
        Ok(())
    }

    fn small_size(&mut self) -> u64 {
        // Mostly tiny files, a tail of a few KiB: the shape of caches and source trees.
        match self.rng.below(100) {
            0..=59 => self.rng.below(512),
            60..=94 => 512 + self.rng.below(4096),
            _ => 4096 + self.rng.below(28 * 1024),
        }
    }

    fn name(&mut self, prefix: &str) -> String {
        format!("{prefix}{:x}", self.rng.next() & 0xff_ffff)
    }

    /// A subtree of `entries` names: `fanout` entries per directory, `dir_share` percent of them
    /// directories, down to `max_depth`.
    fn tree(
        &mut self,
        root: &Path,
        entries: u64,
        fanout: u64,
        dir_share: u64,
        max_depth: u32,
        prefix: &str,
    ) -> std::io::Result<()> {
        let stop = self.m.entries + entries.min(self.left());
        let mut frontier = vec![(root.to_path_buf(), 0u32)];
        let mut cursor = 0;
        while self.m.entries < stop {
            if cursor >= frontier.len() {
                // Every directory is full: open a new top-level one.
                let d = root.join(self.name(prefix));
                if fs::symlink_metadata(&d).is_ok() {
                    continue;
                }
                self.dir(&d)?;
                frontier.push((d, 1));
                continue;
            }
            let (dir, depth) = frontier[cursor].clone();
            cursor += 1;
            let n = 1 + self.rng.below(fanout * 2);
            for _ in 0..n {
                if self.m.entries >= stop {
                    break;
                }
                let make_dir = depth < max_depth && self.rng.below(100) < dir_share;
                let path = dir.join(self.name(prefix));
                if fs::symlink_metadata(&path).is_ok() {
                    continue;
                }
                if make_dir {
                    self.dir(&path)?;
                    frontier.push((path, depth + 1));
                } else {
                    let len = self.small_size();
                    self.file(&path, len)?;
                }
            }
        }
        Ok(())
    }

    fn deep_chain(&mut self, root: &Path, depth: u32) -> std::io::Result<()> {
        let mut dir = root.to_path_buf();
        for level in 0..depth {
            if self.left() < 3 {
                break;
            }
            dir = dir.join(format!("level-{level:03}"));
            self.dir(&dir)?;
            let len = self.small_size();
            self.file(&dir.join("leaf.txt"), len)?;
        }
        Ok(())
    }

    fn special(&mut self, root: &Path) -> std::io::Result<()> {
        let dir = root.join("special");
        self.dir(&dir)?;
        // Names that are not UTF-8, or carry whitespace, newlines and combining characters.
        let odd: [&[u8]; 6] = [
            b"latin1-\xe9t\xe9.txt",
            b"bad-\xff\xfe-bytes",
            b"new\nline",
            b"tab\tand space ",
            "nfc-\u{e9}.txt".as_bytes(),
            "nfd-e\u{301}.txt".as_bytes(),
        ];
        for name in odd {
            let path = dir.join(OsStr::from_bytes(name));
            let len = self.small_size();
            self.file(&path, len)?;
            if std::str::from_utf8(name).is_err() {
                self.m.non_utf8_names += 1;
            }
        }
        let hidden = dir.join(".hidden-dir");
        self.dir(&hidden)?;
        self.file(&hidden.join(".hidden-file"), 100)?;
        // Symbolic links: to a file, to a directory, dangling, and a loop. None is followed.
        for (name, target) in [
            ("link-file", "nfc-\u{e9}.txt"),
            ("link-dir", ".hidden-dir"),
            ("link-broken", "does-not-exist"),
            ("link-loop-a", "link-loop-b"),
            ("link-loop-b", "link-loop-a"),
            ("link-up", ".."),
        ] {
            symlink(target, dir.join(name))?;
            self.m.entries += 1;
            self.m.symlinks += 1;
        }
        // A FIFO and a socket.
        let fifo = std::ffi::CString::new(dir.join("fifo").as_os_str().as_bytes()).unwrap();
        if unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) } == 0 {
            self.m.entries += 1;
            self.m.fifos += 1;
        }
        if std::os::unix::net::UnixListener::bind(dir.join("socket")).is_ok() {
            self.m.entries += 1;
            self.m.sockets += 1;
        }
        // Sparse files: a large length with almost nothing allocated.
        for i in 0..2 {
            let path = dir.join(format!("sparse-{i}.img"));
            let f = fs::File::create_new(&path)?;
            let len = 64 * 1024 * 1024;
            f.set_len(len)?;
            let mut f = f;
            f.write_all(b"head")?;
            self.m.entries += 1;
            self.m.files += 1;
            self.m.sparse_files += 1;
            self.m.logical_bytes += len;
            self.m.logical_bytes_all_names += len;
        }
        // A directory the scanning user cannot read (as root this is readable anyway).
        let locked = dir.join("no-access");
        self.dir(&locked)?;
        self.file(&locked.join("hidden-inside.txt"), 10)?;
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000))?;
        self.m.unreadable_dirs += 1;
        Ok(())
    }

    fn hardlinks(&mut self, root: &Path) -> std::io::Result<()> {
        let dir = root.join("hardlinks");
        self.dir(&dir)?;
        let targets = std::mem::take(&mut self.linkable);
        for (i, target) in targets.iter().enumerate().take(256) {
            let link = dir.join(format!("link-{i:04}"));
            fs::hard_link(target, &link)?;
            let len = fs::symlink_metadata(&link)?.len();
            self.m.entries += 1;
            self.m.hardlinks += 1;
            self.m.logical_bytes_all_names += len;
        }
        Ok(())
    }
}

/// Build the dataset `seed`/`entries` below `out`, which must not exist yet.
pub fn generate(out: &Path, seed: u64, entries: u64, limits: &Limits) -> std::io::Result<Manifest> {
    if fs::symlink_metadata(out).is_ok() {
        return Err(std::io::Error::other(format!(
            "{} already exists; the generator never writes into an existing directory",
            out.display()
        )));
    }
    let mut g = Gen {
        rng: Rng::new(seed),
        m: Manifest {
            seed,
            entries_requested: entries,
            ..Manifest::default()
        },
        budget: entries,
        limits,
        linkable: Vec::new(),
    };
    fs::create_dir_all(out)?;
    let record = |g: &mut Gen, name: &str, before: u64| {
        g.m.sections.push((name.to_string(), g.m.entries - before));
    };

    let before = g.m.entries;
    if !limits.plain {
        g.special(out)?;
    }
    record(&mut g, "special", before);

    // Shares of the remaining budget for each shape; the deep chain, the hard links and the large
    // files keep a fixed part of it.
    let total = g.left().saturating_sub(460);
    let shapes: [(&str, u64, u64, u64, u32); 6] = [
        // name, share percent, fanout, dir percent, max depth
        ("cache", 25, 24, 12, 6),
        ("node_modules", 20, 8, 35, 12),
        ("target", 15, 32, 8, 7),
        ("wide", 15, 400, 2, 2),
        ("unbalanced", 15, 6, 45, 20),
        (".hidden-tree", 10, 16, 20, 8),
    ];
    for (name, share, fanout, dir_share, depth) in shapes {
        let before = g.m.entries;
        let root = out.join(name);
        g.dir(&root)?;
        let n = total * share / 100;
        g.tree(&root, n, fanout, dir_share, depth, &name[..1])?;
        record(&mut g, name, before);
    }
    let before = g.m.entries;
    let deep = out.join("deep");
    g.dir(&deep)?;
    g.deep_chain(&deep, 90)?;
    record(&mut g, "deep", before);

    let before = g.m.entries;
    if !limits.plain {
        g.hardlinks(out)?;
    }
    record(&mut g, "hardlinks", before);

    // Whatever is left of the budget: a few large files.
    let before = g.m.entries;
    let large = out.join("large");
    g.dir(&large)?;
    for i in 0..4 {
        let len = (8 + g.rng.below(24)) * 1024 * 1024;
        if g.file(&large.join(format!("blob-{i}.bin")), len).is_err() {
            break;
        }
    }
    record(&mut g, "large", before);

    let manifest = g.m;
    fs::write(
        out.with_extension("manifest.json"),
        serde_json::to_vec_pretty(&manifest).expect("manifest"),
    )?;
    Ok(manifest)
}
