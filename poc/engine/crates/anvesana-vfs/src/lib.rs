//! Anvesana in-memory Virtual Filesystem (T05).
//!
//! The VFS is the only filesystem available to the execution engine. It has no
//! host filesystem imports, no process or network access, deterministic
//! modification times, quotas, and byte-identical snapshot/restore.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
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
struct VfsState {
    nodes: BTreeMap<String, Node>,
    clock: u64,
    quotas: Quotas,
}

#[derive(Debug)]
pub struct Vfs {
    state: Rc<RefCell<VfsState>>,
    cwd: String,
}

impl Clone for Vfs {
    /// Deep copy, preserving snapshot/restore semantics. Use `fork` for a
    /// subshell view that shares filesystem contents but isolates its cwd.
    fn clone(&self) -> Self {
        Vfs {
            state: Rc::new(RefCell::new(self.state.borrow().clone())),
            cwd: self.cwd.clone(),
        }
    }
}

impl Serialize for Vfs {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        #[derive(Serialize)]
        struct VfsRepr<'a> {
            nodes: &'a BTreeMap<String, Node>,
            cwd: &'a str,
            clock: u64,
            quotas: &'a Quotas,
        }
        let state = self.state.borrow();
        VfsRepr {
            nodes: &state.nodes,
            cwd: &self.cwd,
            clock: state.clock,
            quotas: &state.quotas,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Vfs {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct VfsRepr {
            nodes: BTreeMap<String, Node>,
            cwd: String,
            clock: u64,
            quotas: Quotas,
        }
        let repr = VfsRepr::deserialize(deserializer)?;
        Ok(Vfs {
            state: Rc::new(RefCell::new(VfsState {
                nodes: repr.nodes,
                clock: repr.clock,
                quotas: repr.quotas,
            })),
            cwd: repr.cwd,
        })
    }
}

impl Default for Vfs {
    fn default() -> Self {
        Self::new(Quotas::default())
    }
}

impl VfsState {
    fn tick(&mut self) -> u64 {
        // Deterministic monotonic timestamp. It never reads the wall clock.
        self.clock = self.clock.saturating_add(1);
        self.clock
    }

    fn require_parent_dir(&self, path: &str) -> Result<(), VfsError> {
        let parent = Vfs::parent_of(path);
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
            state: Rc::new(RefCell::new(VfsState {
                nodes,
                clock: BASE_MTIME,
                quotas,
            })),
            cwd: "/work".to_string(),
        }
    }

    /// Create a view sharing filesystem contents/clock/quotas with this VFS
    /// while keeping the working directory independent (subshell semantics).
    pub fn fork(&self) -> Vfs {
        Vfs {
            state: self.state.clone(),
            cwd: self.cwd.clone(),
        }
    }

    pub fn quotas(&self) -> Quotas {
        self.state.borrow().quotas.clone()
    }

    pub fn cwd(&self) -> &str {
        &self.cwd
    }

    /// Current deterministic VFS timestamp.
    pub fn now(&self) -> u64 {
        self.state.borrow().clock
    }

    pub fn set_cwd(&mut self, path: &str) -> Result<(), VfsError> {
        let resolved = self.resolve(path)?;
        let kind = {
            let state = self.state.borrow();
            match state.nodes.get(&resolved) {
                Some(Node::Dir { .. }) => Some(true),
                Some(_) => Some(false),
                None => None,
            }
        };
        match kind {
            Some(true) => {
                self.cwd = resolved;
                Ok(())
            }
            Some(false) => Err(VfsError::NotDirectory(path.to_string())),
            None => Err(VfsError::NotFound(path.to_string())),
        }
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
        if path.len() > self.state.borrow().quotas.max_path_len {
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
            let comps: Vec<String> = current
                .trim_start_matches('/')
                .split('/')
                .filter(|c| !c.is_empty())
                .map(|c| c.to_string())
                .collect();
            let mut rebuilt = String::new();
            let mut changed = false;
            let mut replacement: Option<String> = None;
            for (idx, comp) in comps.iter().enumerate() {
                rebuilt.push('/');
                rebuilt.push_str(comp);
                let last = idx + 1 == comps.len();
                if !last || follow_final {
                    let target = {
                        let state = self.state.borrow();
                        match state.nodes.get(&rebuilt) {
                            Some(Node::Symlink { target, .. }) => Some(target.clone()),
                            _ => None,
                        }
                    };
                    if let Some(target) = target {
                        let target_abs = if target.starts_with('/') {
                            target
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
                        replacement = Some(self.normalize_from("/", &format!("{target_abs}{rest}"))?);
                        changed = true;
                        break;
                    }
                }
            }
            if let Some(next) = replacement {
                current = next;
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

    pub fn exists(&self, path: &str) -> bool {
        self.resolve(path)
            .map(|p| self.state.borrow().nodes.contains_key(&p))
            .unwrap_or(false)
    }

    pub fn lexists(&self, path: &str) -> bool {
        self.resolve_nofollow(path)
            .map(|p| self.state.borrow().nodes.contains_key(&p))
            .unwrap_or(false)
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
        let state = self.state.borrow();
        let node = state.nodes.get(&p).ok_or_else(|| VfsError::NotFound(path.to_string()))?;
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
        let state = self.state.borrow();
        let node = state.nodes.get(&p).ok_or_else(|| VfsError::NotFound(path.to_string()))?;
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
            let state = self.state.borrow();
            if let Some(Node::Dir { .. }) = state.nodes.get(&p) {
                return Err(VfsError::IsDirectory(path.to_string()));
            }
            return Err(VfsError::NotDirectory(path.to_string()));
        }
        let state = self.state.borrow();
        match state.nodes.get(&p) {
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
        let (existing_len, quotas, usage) = {
            let state = self.state.borrow();
            if let Some(Node::Dir { .. }) = state.nodes.get(&p) {
                return Err(VfsError::IsDirectory(path.to_string()));
            }
            state.require_parent_dir(&p)?;
            let existing_len = match state.nodes.get(&p) {
                Some(Node::File { data, .. }) => data.len(),
                _ => 0,
            };
            (existing_len, state.quotas.clone(), state.usage())
        };
        let new_len = if append { existing_len + data.len() } else { data.len() };
        if new_len > quotas.max_file_bytes {
            return Err(VfsError::Quota("file size"));
        }
        let (files, bytes, _) = usage;
        let delta = new_len.saturating_sub(existing_len);
        if bytes + delta > quotas.max_total_bytes {
            return Err(VfsError::Quota("total bytes"));
        }
        let mut state = self.state.borrow_mut();
        if !matches!(state.nodes.get(&p), Some(Node::File { .. })) && files + 1 > quotas.max_files {
            return Err(VfsError::Quota("file count"));
        }
        let mtime = state.tick();
        match state.nodes.get_mut(&p) {
            Some(Node::File { data: d, mtime: m, .. }) => {
                if append {
                    d.extend_from_slice(data);
                } else {
                    *d = data.to_vec();
                }
                *m = mtime;
            }
            _ => {
                state.nodes.insert(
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
        let mut state = self.state.borrow_mut();
        let mtime = state.tick();
        match state.nodes.get_mut(&p) {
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
        let exists = self.state.borrow().nodes.contains_key(&p);
        if exists {
            let mut state = self.state.borrow_mut();
            let mtime = state.tick();
            if let Some(node) = state.nodes.get_mut(&p) {
                match node {
                    Node::File { mtime: m, .. }
                    | Node::Dir { mtime: m, .. }
                    | Node::Symlink { mtime: m, .. } => *m = mtime,
                }
            }
            return Ok(());
        }
        self.write_file(path, b"", false)
    }

    pub fn mkdir(&mut self, path: &str, parents: bool) -> Result<(), VfsError> {
        let p = self.normalize(path)?;
        let mut state = self.state.borrow_mut();
        if state.nodes.contains_key(&p) {
            if parents {
                return match state.nodes.get(&p) {
                    Some(Node::Dir { .. }) => Ok(()),
                    _ => Err(VfsError::AlreadyExists(path.to_string())),
                };
            }
            return Err(VfsError::AlreadyExists(path.to_string()));
        }
        if !parents {
            state.require_parent_dir(&p)?;
        } else {
            let comps: Vec<String> = p
                .trim_start_matches('/')
                .split('/')
                .filter(|c| !c.is_empty())
                .map(|c| c.to_string())
                .collect();
            let mut cur = String::new();
            for comp in comps {
                cur.push('/');
                cur.push_str(&comp);
                if state.nodes.contains_key(&cur) {
                    if !matches!(state.nodes.get(&cur), Some(Node::Dir { .. })) {
                        return Err(VfsError::NotDirectory(cur));
                    }
                } else {
                    let (_, _, dirs) = state.usage();
                    if dirs + 1 > state.quotas.max_dirs {
                        return Err(VfsError::Quota("directory count"));
                    }
                    let mtime = state.tick();
                    state.nodes.insert(cur.clone(), Node::Dir { mtime, mode: 0o755 });
                }
            }
            return Ok(());
        }
        let (_, _, dirs) = state.usage();
        if dirs + 1 > state.quotas.max_dirs {
            return Err(VfsError::Quota("directory count"));
        }
        let mtime = state.tick();
        state.nodes.insert(p, Node::Dir { mtime, mode: 0o755 });
        Ok(())
    }

    pub fn readdir(&self, path: &str) -> Result<Vec<DirEntry>, VfsError> {
        let p = self.resolve(path)?;
        let state = self.state.borrow();
        match state.nodes.get(&p) {
            Some(Node::Dir { .. }) => {}
            Some(_) => return Err(VfsError::NotDirectory(path.to_string())),
            None => return Err(VfsError::NotFound(path.to_string())),
        }
        let prefix = if p == "/" { "/".to_string() } else { format!("{p}/") };
        let mut out = Vec::new();
        for (k, node) in state.nodes.range(prefix.clone()..) {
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
        let mut state = self.state.borrow_mut();
        let node = state.nodes.get(&p).ok_or_else(|| VfsError::NotFound(path.to_string()))?;
        match node {
            Node::Dir { .. } => {
                let prefix = format!("{p}/");
                let has_children = state
                    .nodes
                    .range(prefix.clone()..)
                    .next()
                    .map(|(k, _)| k.starts_with(&prefix))
                    .unwrap_or(false);
                if has_children {
                    if !recursive {
                        return Err(VfsError::NotEmpty(path.to_string()));
                    }
                    let keys: Vec<String> = state
                        .nodes
                        .range(prefix.clone()..)
                        .take_while(|(k, _)| k.starts_with(&prefix))
                        .map(|(k, _)| k.clone())
                        .collect();
                    for k in keys {
                        state.nodes.remove(&k);
                    }
                }
                state.nodes.remove(&p);
                Ok(())
            }
            _ => {
                state.nodes.remove(&p);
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
        if src == dst {
            let exists = self.state.borrow().nodes.contains_key(&src);
            if !exists {
                return Err(VfsError::NotFound(from.to_string()));
            }
            return Ok(());
        }
        let mut state = self.state.borrow_mut();
        if !state.nodes.contains_key(&src) {
            return Err(VfsError::NotFound(from.to_string()));
        }
        let src_is_dir = matches!(state.nodes.get(&src), Some(Node::Dir { .. }));
        if src_is_dir && (dst == src || dst.starts_with(&format!("{src}/"))) {
            return Err(VfsError::Io("Invalid argument".to_string()));
        }
        state.require_parent_dir(&dst)?;
        if let Some(existing) = state.nodes.get(&dst) {
            let dst_is_dir = matches!(existing, Node::Dir { .. });
            match (src_is_dir, dst_is_dir) {
                (true, true) => {
                    let prefix = format!("{dst}/");
                    if state.nodes.keys().any(|k| k.starts_with(&prefix)) {
                        return Err(VfsError::NotEmpty(to.to_string()));
                    }
                    state.nodes.remove(&dst);
                }
                (false, false) => {
                    state.nodes.remove(&dst);
                }
                (true, false) => return Err(VfsError::NotDirectory(to.to_string())),
                (false, true) => return Err(VfsError::IsDirectory(to.to_string())),
            }
        }
        let src_prefix = format!("{src}/");
        let moved: Vec<(String, Node)> = state
            .nodes
            .range(src_prefix.clone()..)
            .take_while(|(k, _)| k.starts_with(&src_prefix))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let node = state.nodes.remove(&src).unwrap();
        state.nodes.insert(dst.clone(), node);
        for (k, v) in moved {
            let suffix = &k[src.len()..];
            state.nodes.remove(&k);
            state.nodes.insert(format!("{dst}{suffix}"), v);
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
        let mut state = self.state.borrow_mut();
        if state.nodes.contains_key(&p) {
            return Err(VfsError::AlreadyExists(link.to_string()));
        }
        state.require_parent_dir(&p)?;
        let mtime = state.tick();
        state.nodes.insert(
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
        let mut state = self.state.borrow_mut();
        let mtime = state.tick();
        match state.nodes.get_mut(&p) {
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
        let parent_exists = self.state.borrow().nodes.contains_key(&parent);
        if !parent_exists {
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
        let state = self.state.borrow();
        for (path, node) in &state.nodes {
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
        let (nodes, cwd, clock, quotas) = {
            let state = snapshot.state.borrow();
            (state.nodes.clone(), snapshot.cwd.clone(), state.clock, state.quotas.clone())
        };
        let mut state = self.state.borrow_mut();
        state.nodes = nodes;
        state.clock = clock;
        state.quotas = quotas;
        drop(state);
        self.cwd = cwd;
    }

    pub fn file_count(&self) -> usize {
        self.state
            .borrow()
            .nodes
            .values()
            .filter(|n| matches!(n, Node::File { .. }))
            .count()
    }

    pub fn all_paths(&self) -> Vec<String> {
        self.state.borrow().nodes.keys().cloned().collect()
    }
}
