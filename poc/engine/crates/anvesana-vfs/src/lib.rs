//! Anvesana in-memory Virtual Filesystem (T05).
//!
//! The VFS is the only filesystem available to the execution engine. It has no
//! host filesystem imports, no process or network access, deterministic
//! modification times, quotas, and byte-identical snapshot/restore.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;

pub const BASE_MTIME: u64 = 1_767_225_600; // 2026-01-01T00:00:00Z

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VfsError {
    NotFound(String),
    AlreadyExists(String),
    NotDirectory(String),
    IsDirectory(String),
    NotEmpty(String),
    Quota(&'static str),
    InvalidPath(String),
    PermissionDenied(String),
    Io(String),
}

impl fmt::Display for VfsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VfsError::NotFound(p) => write!(f, "No such file or directory: {p}"),
            VfsError::AlreadyExists(p) => write!(f, "File exists: {p}"),
            VfsError::NotDirectory(p) => write!(f, "Not a directory: {p}"),
            VfsError::IsDirectory(p) => write!(f, "Is a directory: {p}"),
            VfsError::NotEmpty(p) => write!(f, "Directory not empty: {p}"),
            VfsError::Quota(q) => write!(f, "quota exceeded: {q}"),
            VfsError::InvalidPath(p) => write!(f, "Invalid path: {p}"),
            VfsError::PermissionDenied(p) => write!(f, "Permission denied: {p}"),
            VfsError::Io(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for VfsError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quotas {
    pub max_files: usize,
    pub max_total_bytes: usize,
    pub max_file_bytes: usize,
    pub max_path_len: usize,
    pub max_dirs: usize,
}

impl Default for Quotas {
    fn default() -> Self {
        Self {
            max_files: 10_000,
            max_total_bytes: 128 * 1024 * 1024,
            max_file_bytes: 64 * 1024 * 1024,
            max_path_len: 1024,
            max_dirs: 2_000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Node {
    File {
        data: Vec<u8>,
        mtime: u64,
        mode: u32,
    },
    Dir {
        mtime: u64,
        mode: u32,
    },
    Symlink {
        target: String,
        mtime: u64,
        mode: u32,
    },
}

impl Node {
    pub fn kind(&self) -> &'static str {
        match self {
            Node::File { .. } => "file",
            Node::Dir { .. } => "dir",
            Node::Symlink { .. } => "symlink",
        }
    }
    pub fn mtime(&self) -> u64 {
        match self {
            Node::File { mtime, .. } | Node::Dir { mtime, .. } | Node::Symlink { mtime, .. } => {
                *mtime
            }
        }
    }
    pub fn mode(&self) -> u32 {
        match self {
            Node::File { mode, .. } | Node::Dir { mode, .. } | Node::Symlink { mode, .. } => *mode,
        }
    }
    pub fn size(&self) -> usize {
        match self {
            Node::File { data, .. } => data.len(),
            Node::Dir { .. } => 0,
            Node::Symlink { target, .. } => target.len(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Metadata {
    pub path: String,
    pub kind: &'static str,
    pub size: usize,
    pub mtime: u64,
    pub mode: u32,
}

#[derive(Debug, Clone)]
pub struct DirEntry {
    pub name: String,
    pub kind: &'static str,
    pub size: usize,
    pub mtime: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vfs {
    nodes: BTreeMap<String, Node>,
    cwd: String,
    clock: u64,
    quotas: Quotas,
}

impl Default for Vfs {
    fn default() -> Self {
        Self::new(Quotas::default())
    }
}

impl Vfs {
    pub fn new(quotas: Quotas) -> Self {
        let mut nodes = BTreeMap::new();
        nodes.insert(
            "/".to_string(),
            Node::Dir {
                mtime: BASE_MTIME,
                mode: 0o755,
            },
        );
        Self {
            nodes,
            cwd: "/work".to_string(),
            clock: BASE_MTIME,
            quotas,
        }
    }

    pub fn quotas(&self) -> &Quotas {
        &self.quotas
    }

    pub fn cwd(&self) -> &str {
        &self.cwd
    }

    pub fn set_cwd(&mut self, path: &str) -> Result<(), VfsError> {
        let resolved = self.resolve(path)?;
        match self.nodes.get(&resolved) {
            Some(Node::Dir { .. }) => {
                self.cwd = resolved;
                Ok(())
            }
            Some(_) => Err(VfsError::NotDirectory(path.to_string())),
            None => Err(VfsError::NotFound(path.to_string())),
        }
    }

    fn tick(&mut self) -> u64 {
        // Deterministic monotonic timestamp. It never reads the wall clock.
        self.clock = self.clock.saturating_add(1);
        self.clock
    }

    /// Normalize a path against the current working directory. The VFS has a
    /// single root; `..` above `/` stays at `/`.
    pub fn normalize(&self, path: &str) -> Result<String, VfsError> {
        self.normalize_from(&self.cwd, path)
    }

    pub fn normalize_from(&self, cwd: &str, path: &str) -> Result<String, VfsError> {
        if path.is_empty() {
            return Err(VfsError::InvalidPath("empty path".to_string()));
        }
        if path.contains('\0') {
            return Err(VfsError::InvalidPath("NUL in path".to_string()));
        }
        if path.len() > self.quotas.max_path_len {
            return Err(VfsError::Quota("path length"));
        }
        let raw = if path.starts_with('/') {
            path.to_string()
        } else if cwd == "/" {
            format!("/{path}")
        } else {
            format!("{cwd}/{path}")
        };
        let mut parts: Vec<&str> = Vec::new();
        for comp in raw.split('/') {
            match comp {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                other => parts.push(other),
            }
        }
        if parts.is_empty() {
            Ok("/".to_string())
        } else {
            Ok(format!("/{}", parts.join("/")))
        }
    }

    fn parent_of(path: &str) -> &str {
        if path == "/" {
            return "/";
        }
        match path.rfind('/') {
            Some(0) => "/",
            Some(i) => &path[..i],
            None => "/",
        }
    }

    fn base_of(path: &str) -> &str {
        if path == "/" {
            return "";
        }
        match path.rfind('/') {
            Some(i) => &path[i + 1..],
            None => path,
        }
    }

    /// Resolve symlinks in a path. If `follow_final` is false, the final
    /// component is not dereferenced (used by lstat/unlink).
    fn resolve_impl(&self, path: &str, follow_final: bool) -> Result<String, VfsError> {
        let mut current = self.normalize(path)?;
        for _ in 0..32 {
            let comps: Vec<&str> = current
                .trim_start_matches('/')
                .split('/')
                .filter(|c| !c.is_empty())
                .collect();
            let mut rebuilt = String::new();
            let mut changed = false;
            for (idx, comp) in comps.iter().enumerate() {
                rebuilt.push('/');
                rebuilt.push_str(comp);
                let last = idx + 1 == comps.len();
                if !last || follow_final {
                    if let Some(Node::Symlink { target, .. }) = self.nodes.get(&rebuilt) {
                        let target_abs = if target.starts_with('/') {
                            target.clone()
                        } else {
                            let parent = Self::parent_of(&rebuilt);
                            if parent == "/" {
                                format!("/{target}")
                            } else {
                                format!("{parent}/{target}")
                            }
                        };
                        let rest: String = if last {
                            String::new()
                        } else {
                            format!("/{}", comps[idx + 1..].join("/"))
                        };
                        current = self.normalize_from("/", &format!("{target_abs}{rest}"))?;
                        changed = true;
                        break;
                    }
                }
            }
            if !changed {
                return Ok(current);
            }
        }
        Err(VfsError::Io("too many symbolic links".to_string()))
    }

    pub fn resolve(&self, path: &str) -> Result<String, VfsError> {
        self.resolve_impl(path, true)
    }

    pub fn resolve_nofollow(&self, path: &str) -> Result<String, VfsError> {
        self.resolve_impl(path, false)
    }

    fn require_parent_dir(&self, path: &str) -> Result<(), VfsError> {
        let parent = Self::parent_of(path);
        match self.nodes.get(parent) {
            Some(Node::Dir { .. }) => Ok(()),
            Some(_) => Err(VfsError::NotDirectory(parent.to_string())),
            None => Err(VfsError::NotFound(parent.to_string())),
        }
    }

    fn usage(&self) -> (usize, usize, usize) {
        let mut files = 0;
        let mut bytes = 0;
        let mut dirs = 0;
        for node in self.nodes.values() {
            match node {
                Node::File { data, .. } => {
                    files += 1;
                    bytes += data.len();
                }
                Node::Dir { .. } => dirs += 1,
                Node::Symlink { .. } => {}
            }
        }
        (files, bytes, dirs)
    }

    pub fn exists(&self, path: &str) -> bool {
        self.resolve(path).map(|p| self.nodes.contains_key(&p)).unwrap_or(false)
    }

    pub fn lexists(&self, path: &str) -> bool {
        self.resolve_nofollow(path).map(|p| self.nodes.contains_key(&p)).unwrap_or(false)
    }

    pub fn metadata(&self, path: &str) -> Result<Metadata, VfsError> {
        if path == "/dev/null" {
            return Ok(Metadata {
                path: path.to_string(),
                kind: "char",
                size: 0,
                mtime: BASE_MTIME,
                mode: 0o666,
            });
        }
        let p = self.resolve(path)?;
        let node = self.nodes.get(&p).ok_or_else(|| VfsError::NotFound(path.to_string()))?;
        if path.len() > 1 && path.ends_with('/') && !matches!(node, Node::Dir { .. }) {
            return Err(VfsError::NotDirectory(path.to_string()));
        }
        Ok(Metadata {
            path: p,
            kind: node.kind(),
            size: node.size(),
            mtime: node.mtime(),
            mode: node.mode(),
        })
    }

    pub fn lstat(&self, path: &str) -> Result<Metadata, VfsError> {
        let p = self.resolve_nofollow(path)?;
        let node = self.nodes.get(&p).ok_or_else(|| VfsError::NotFound(path.to_string()))?;
        Ok(Metadata {
            path: p,
            kind: node.kind(),
            size: node.size(),
            mtime: node.mtime(),
            mode: node.mode(),
        })
    }

    pub fn read_file(&self, path: &str) -> Result<Vec<u8>, VfsError> {
        if path == "/dev/null" {
            return Ok(Vec::new());
        }
        let p = self.resolve(path)?;
        if path.len() > 1 && path.ends_with('/') {
            if let Some(Node::Dir { .. }) = self.nodes.get(&p) { return Err(VfsError::IsDirectory(path.to_string())); }
            return Err(VfsError::NotDirectory(path.to_string()));
        }
        match self.nodes.get(&p) {
            Some(Node::File { data, .. }) => Ok(data.clone()),
            Some(Node::Dir { .. }) => Err(VfsError::IsDirectory(path.to_string())),
            Some(Node::Symlink { .. }) => Err(VfsError::NotFound(path.to_string())),
            None => Err(VfsError::NotFound(path.to_string())),
        }
    }

    pub fn write_file(&mut self, path: &str, data: &[u8], append: bool) -> Result<(), VfsError> {
        if path == "/dev/null" {
            return Ok(());
        }
        let p = self.resolve(path)?;
        if p == "/" {
            return Err(VfsError::IsDirectory(path.to_string()));
        }
        if let Some(Node::Dir { .. }) = self.nodes.get(&p) {
            return Err(VfsError::IsDirectory(path.to_string()));
        }
        if let Some(Node::Symlink { .. }) = self.nodes.get(&p) {
            // resolve() follows final symlinks, so this only happens on a
            // dangling symlink target; write through the target path.
        }
        self.require_parent_dir(&p)?;
        let existing_len = match self.nodes.get(&p) {
            Some(Node::File { data, .. }) => data.len(),
            _ => 0,
        };
        let new_len = if append { existing_len + data.len() } else { data.len() };
        if new_len > self.quotas.max_file_bytes {
            return Err(VfsError::Quota("file size"));
        }
        let (files, bytes, _) = self.usage();
        let delta = new_len.saturating_sub(existing_len);
        if bytes + delta > self.quotas.max_total_bytes {
            return Err(VfsError::Quota("total bytes"));
        }
        if !matches!(self.nodes.get(&p), Some(Node::File { .. })) && files + 1 > self.quotas.max_files {
            return Err(VfsError::Quota("file count"));
        }
        let mtime = self.tick();
        match self.nodes.get_mut(&p) {
            Some(Node::File { data: d, mtime: m, .. }) => {
                if append {
                    d.extend_from_slice(data);
                } else {
                    *d = data.to_vec();
                }
                *m = mtime;
            }
            _ => {
                self.nodes.insert(
                    p,
                    Node::File {
                        data: data.to_vec(),
                        mtime,
                        mode: 0o644,
                    },
                );
            }
        }
        Ok(())
    }

    pub fn truncate(&mut self, path: &str, len: usize) -> Result<(), VfsError> {
        if path == "/dev/null" {
            return Ok(());
        }
        let p = self.resolve(path)?;
        let mtime = self.tick();
        match self.nodes.get_mut(&p) {
            Some(Node::File { data, mtime: m, .. }) => {
                data.resize(len, 0);
                *m = mtime;
                Ok(())
            }
            Some(_) => Err(VfsError::IsDirectory(path.to_string())),
            None => Err(VfsError::NotFound(path.to_string())),
        }
    }

    pub fn touch(&mut self, path: &str) -> Result<(), VfsError> {
        if path == "/dev/null" {
            return Ok(());
        }
        let p = self.resolve(path)?;
        if self.nodes.contains_key(&p) {
            let mtime = self.tick();
            if let Some(node) = self.nodes.get_mut(&p) {
                match node {
                    Node::File { mtime: m, .. } | Node::Dir { mtime: m, .. } | Node::Symlink { mtime: m, .. } => *m = mtime,
                }
            }
            return Ok(());
        }
        self.write_file(path, b"", false)
    }

    pub fn mkdir(&mut self, path: &str, parents: bool) -> Result<(), VfsError> {
        let p = self.normalize(path)?;
        if self.nodes.contains_key(&p) {
            if parents {
                return match self.nodes.get(&p) {
                    Some(Node::Dir { .. }) => Ok(()),
                    _ => Err(VfsError::AlreadyExists(path.to_string())),
                };
            }
            return Err(VfsError::AlreadyExists(path.to_string()));
        }
        if !parents {
            self.require_parent_dir(&p)?;
        } else {
            let comps: Vec<&str> = p.trim_start_matches('/').split('/').filter(|c| !c.is_empty()).collect();
            let mut cur = String::new();
            for comp in comps {
                cur.push('/');
                cur.push_str(comp);
                if self.nodes.contains_key(&cur) {
                    if !matches!(self.nodes.get(&cur), Some(Node::Dir { .. })) {
                        return Err(VfsError::NotDirectory(cur));
                    }
                } else {
                    let (_, _, dirs) = self.usage();
                    if dirs + 1 > self.quotas.max_dirs {
                        return Err(VfsError::Quota("directory count"));
                    }
                    let mtime = self.tick();
                    self.nodes.insert(cur.clone(), Node::Dir { mtime, mode: 0o755 });
                }
            }
            return Ok(());
        }
        let (_, _, dirs) = self.usage();
        if dirs + 1 > self.quotas.max_dirs {
            return Err(VfsError::Quota("directory count"));
        }
        let mtime = self.tick();
        self.nodes.insert(p, Node::Dir { mtime, mode: 0o755 });
        Ok(())
    }

    pub fn readdir(&self, path: &str) -> Result<Vec<DirEntry>, VfsError> {
        let p = self.resolve(path)?;
        match self.nodes.get(&p) {
            Some(Node::Dir { .. }) => {}
            Some(_) => return Err(VfsError::NotDirectory(path.to_string())),
            None => return Err(VfsError::NotFound(path.to_string())),
        }
        let prefix = if p == "/" { "/".to_string() } else { format!("{p}/") };
        let mut out = Vec::new();
        for (k, node) in self.nodes.range(prefix.clone()..) {
            if !k.starts_with(&prefix) {
                break;
            }
            let rest = &k[prefix.len()..];
            if rest.is_empty() || rest.contains('/') {
                continue;
            }
            out.push(DirEntry {
                name: rest.to_string(),
                kind: node.kind(),
                size: node.size(),
                mtime: node.mtime(),
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    pub fn remove(&mut self, path: &str, recursive: bool) -> Result<(), VfsError> {
        let p = self.resolve_nofollow(path)?;
        if p == "/" {
            return Err(VfsError::PermissionDenied("cannot remove root".to_string()));
        }
        let node = self.nodes.get(&p).ok_or_else(|| VfsError::NotFound(path.to_string()))?;
        match node {
            Node::Dir { .. } => {
                let prefix = format!("{p}/");
                let has_children = self.nodes.range(prefix.clone()..).next().map(|(k, _)| k.starts_with(&prefix)).unwrap_or(false);
                if has_children {
                    if !recursive {
                        return Err(VfsError::NotEmpty(path.to_string()));
                    }
                    let keys: Vec<String> = self.nodes.range(prefix.clone()..).take_while(|(k, _)| k.starts_with(&prefix)).map(|(k, _)| k.clone()).collect();
                    for k in keys {
                        self.nodes.remove(&k);
                    }
                }
                self.nodes.remove(&p);
                Ok(())
            }
            _ => {
                self.nodes.remove(&p);
                Ok(())
            }
        }
    }

    pub fn rename(&mut self, from: &str, to: &str) -> Result<(), VfsError> {
        let src = self.resolve_nofollow(from)?;
        let dst = self.resolve_nofollow(to)?;
        if src == "/" {
            return Err(VfsError::PermissionDenied("cannot rename root".to_string()));
        }
        if !self.nodes.contains_key(&src) {
            return Err(VfsError::NotFound(from.to_string()));
        }
        if src == dst {
            return Ok(());
        }
        let src_is_dir = matches!(self.nodes.get(&src), Some(Node::Dir { .. }));
        if src_is_dir && (dst == src || dst.starts_with(&format!("{src}/"))) {
            return Err(VfsError::Io("Invalid argument".to_string()));
        }
        self.require_parent_dir(&dst)?;
        if let Some(existing) = self.nodes.get(&dst) {
            let dst_is_dir = matches!(existing, Node::Dir { .. });
            match (src_is_dir, dst_is_dir) {
                (true, true) => {
                    let prefix = format!("{dst}/");
                    if self.nodes.keys().any(|k| k.starts_with(&prefix)) {
                        return Err(VfsError::NotEmpty(to.to_string()));
                    }
                    self.nodes.remove(&dst);
                }
                (false, false) => { self.nodes.remove(&dst); }
                (true, false) => return Err(VfsError::NotDirectory(to.to_string())),
                (false, true) => return Err(VfsError::IsDirectory(to.to_string())),
            }
        }
        let src_prefix = format!("{src}/");
        let moved: Vec<(String, Node)> = self
            .nodes
            .range(src_prefix.clone()..)
            .take_while(|(k, _)| k.starts_with(&src_prefix))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let node = self.nodes.remove(&src).unwrap();
        self.nodes.insert(dst.clone(), node);
        for (k, v) in moved {
            let suffix = &k[src.len()..];
            self.nodes.remove(&k);
            self.nodes.insert(format!("{dst}{suffix}"), v);
        }
        Ok(())
    }

    pub fn copy(&mut self, from: &str, to: &str) -> Result<(), VfsError> {
        let src = self.resolve(from)?;
        let data = self.read_file(&src)?;
        self.write_file(to, &data, false)
    }

    pub fn symlink(&mut self, target: &str, link: &str) -> Result<(), VfsError> {
        let p = self.resolve_nofollow(link)?;
        if self.nodes.contains_key(&p) {
            return Err(VfsError::AlreadyExists(link.to_string()));
        }
        self.require_parent_dir(&p)?;
        let mtime = self.tick();
        self.nodes.insert(
            p,
            Node::Symlink {
                target: target.to_string(),
                mtime,
                mode: 0o777,
            },
        );
        Ok(())
    }

    pub fn set_mode(&mut self, path: &str, mode: u32) -> Result<(), VfsError> {
        let p = self.resolve(path)?;
        let mtime = self.tick();
        match self.nodes.get_mut(&p) {
            Some(Node::File { mode: m, mtime: t, .. })
            | Some(Node::Dir { mode: m, mtime: t, .. })
            | Some(Node::Symlink { mode: m, mtime: t, .. }) => {
                *m = mode;
                *t = mtime;
                Ok(())
            }
            None => Err(VfsError::NotFound(path.to_string())),
        }
    }

    /// Load a fixture file, creating parent directories as needed.
    pub fn load_fixture(&mut self, path: &str, data: &[u8]) -> Result<(), VfsError> {
        let p = self.normalize(path)?;
        let parent = Self::parent_of(&p).to_string();
        if !self.nodes.contains_key(&parent) {
            self.mkdir(&parent, true)?;
        }
        self.write_file(&p, data, false)
    }

    /// Deterministic canonical snapshot representation.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"ANVESANAVFS1\n");
        out.extend_from_slice(self.cwd.as_bytes());
        out.push(b'\n');
        for (path, node) in &self.nodes {
            out.extend_from_slice(path.as_bytes());
            out.push(0);
            match node {
                Node::File { data, mtime, mode } => {
                    out.extend_from_slice(b"F");
                    out.extend_from_slice(&mtime.to_le_bytes());
                    out.extend_from_slice(&mode.to_le_bytes());
                    out.extend_from_slice(&(data.len() as u64).to_le_bytes());
                    out.extend_from_slice(data);
                }
                Node::Dir { mtime, mode } => {
                    out.extend_from_slice(b"D");
                    out.extend_from_slice(&mtime.to_le_bytes());
                    out.extend_from_slice(&mode.to_le_bytes());
                }
                Node::Symlink { target, mtime, mode } => {
                    out.extend_from_slice(b"L");
                    out.extend_from_slice(&mtime.to_le_bytes());
                    out.extend_from_slice(&mode.to_le_bytes());
                    out.extend_from_slice(&(target.len() as u64).to_le_bytes());
                    out.extend_from_slice(target.as_bytes());
                }
            }
            out.push(b'\n');
        }
        out
    }

    pub fn snapshot_hash(&self) -> String {
        let digest = Sha256::digest(self.canonical_bytes());
        let mut s = String::with_capacity(64);
        for b in digest {
            use std::fmt::Write as _;
            let _ = write!(&mut s, "{b:02x}");
        }
        s
    }

    /// Snapshot is a deep clone of the complete VFS state (tree, cwd, clock).
    pub fn snapshot(&self) -> Vfs {
        self.clone()
    }

    pub fn restore(&mut self, snapshot: &Vfs) {
        self.nodes = snapshot.nodes.clone();
        self.cwd = snapshot.cwd.clone();
        self.clock = snapshot.clock;
        self.quotas = snapshot.quotas.clone();
    }

    pub fn file_count(&self) -> usize {
        self.nodes.values().filter(|n| matches!(n, Node::File { .. })).count()
    }

    pub fn all_paths(&self) -> Vec<String> {
        self.nodes.keys().cloned().collect()
    }
}
