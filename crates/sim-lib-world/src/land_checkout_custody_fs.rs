// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! In-memory filesystem for one checkout session.
//!
//! Directory entries and file bytes live in the serving process. A file
//! open asks the kernel to bypass its page cache, so a byte replacement
//! made under the session lock is what the next read returns.

use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rustix::io::Errno;

const LOOKUP: u32 = 1;
const FORGET: u32 = 2;
const GETATTR: u32 = 3;
const SETATTR: u32 = 4;
const MKDIR: u32 = 9;
const UNLINK: u32 = 10;
const RMDIR: u32 = 11;
const RENAME: u32 = 12;
const OPEN: u32 = 14;
const READ: u32 = 15;
const WRITE: u32 = 16;
const STATFS: u32 = 17;
const RELEASE: u32 = 18;
const FSYNC: u32 = 20;
const GETXATTR: u32 = 22;
const FLUSH: u32 = 25;
const INIT: u32 = 26;
const OPENDIR: u32 = 27;
const READDIR: u32 = 28;
const RELEASEDIR: u32 = 29;
const FSYNCDIR: u32 = 30;
const ACCESS: u32 = 34;
const CREATE: u32 = 35;
const INTERRUPT: u32 = 36;
const DESTROY: u32 = 38;
const BATCH_FORGET: u32 = 42;
const RENAME2: u32 = 45;
const DIRECT_IO: u32 = 1;
const O_TRUNC: u32 = 0o1000;
const O_APPEND: u32 = 0o2000;
const S_IFDIR: u32 = 0o040000;
const S_IFREG: u32 = 0o100000;
const DT_DIR: u32 = 4;
const DT_REG: u32 = 8;
const FATTR_MODE: u32 = 1;
const FATTR_SIZE: u32 = 1 << 3;

enum Kind {
    Dir,
    File { data: Vec<u8> },
}

struct Node {
    kind: Kind,
    mode: u32,
    uid: u32,
    gid: u32,
    parent: u64,
    names: u32,
    atime: (u64, u32),
    mtime: (u64, u32),
    ctime: (u64, u32),
}

pub(super) struct Tree {
    nodes: Vec<Node>,
    kids: Vec<Vec<(Vec<u8>, u64)>>,
    uid: u32,
    gid: u32,
}

impl Tree {
    pub(super) fn new(uid: u32, gid: u32) -> Self {
        let stamp = now();
        let root = Node {
            kind: Kind::Dir,
            mode: 0o755,
            uid,
            gid,
            parent: 1,
            names: 1,
            atime: stamp,
            mtime: stamp,
            ctime: stamp,
        };
        Self {
            nodes: vec![Node::blank(), root],
            kids: vec![Vec::new(), Vec::new()],
            uid,
            gid,
        }
    }

    pub(super) fn read_file(&self, path: &[u8]) -> Result<Vec<u8>, ()> {
        let ino = self.walk(path)?;
        match &self.nodes.get(ino as usize).ok_or(())?.kind {
            Kind::File { data } => Ok(data.clone()),
            Kind::Dir => Err(()),
        }
    }

    pub(super) fn write_file(&mut self, path: &[u8], next: &[u8]) -> Result<(), ()> {
        let ino = self.walk(path)?;
        let node = self.nodes.get_mut(ino as usize).ok_or(())?;
        let Kind::File { data } = &mut node.kind else {
            return Err(());
        };
        *data = next.to_vec();
        node.mtime = now();
        node.ctime = node.mtime;
        Ok(())
    }

    fn walk(&self, path: &[u8]) -> Result<u64, ()> {
        let mut ino = 1u64;
        if path.is_empty() {
            return Err(());
        }
        for part in path.split(|byte| *byte == b'/') {
            if part.is_empty() || part == b"." || part == b".." {
                return Err(());
            }
            ino = self.find(ino, part).ok_or(())?;
        }
        Ok(ino)
    }

    fn find(&self, parent: u64, name: &[u8]) -> Option<u64> {
        self.kids
            .get(parent as usize)?
            .iter()
            .find(|(item, _)| item == name)
            .map(|(_, ino)| *ino)
    }

    fn add(&mut self, parent: u64, name: Vec<u8>, kind: Kind, mode: u32) -> u64 {
        let ino = self.nodes.len() as u64;
        let stamp = now();
        self.nodes.push(Node {
            kind,
            mode,
            uid: self.uid,
            gid: self.gid,
            parent,
            names: 1,
            atime: stamp,
            mtime: stamp,
            ctime: stamp,
        });
        self.kids.push(Vec::new());
        self.kids[parent as usize].push((name, ino));
        if matches!(self.nodes[ino as usize].kind, Kind::Dir) {
            self.nodes[parent as usize].mtime = stamp;
        }
        ino
    }
}

impl Node {
    fn blank() -> Self {
        Self {
            kind: Kind::Dir,
            mode: 0,
            uid: 0,
            gid: 0,
            parent: 0,
            names: 0,
            atime: (0, 0),
            mtime: (0, 0),
            ctime: (0, 0),
        }
    }
}

pub(super) fn dispatch(tree: &Mutex<Tree>, request: &[u8]) -> Option<Vec<u8>> {
    if request.len() < 40 {
        return None;
    }
    let len = u32_at(request, 0) as usize;
    let opcode = u32_at(request, 4);
    let unique = u64_at(request, 8);
    let nodeid = u64_at(request, 16);
    let ext = u16_at(request, 36) as usize;
    if len > request.len() || len < 40 {
        return Some(fail(unique, Errno::IO));
    }
    let body = &request[40 + ext * 8..len];
    if matches!(opcode, FORGET | BATCH_FORGET | INTERRUPT) {
        return None;
    }
    let mut tree = tree.lock().ok()?;
    Some(match operate(&mut tree, opcode, nodeid, body) {
        Answer::Bytes(body) => ok(unique, &body),
        Answer::Code(err) => fail(unique, err),
    })
}

enum Answer {
    Bytes(Vec<u8>),
    Code(Errno),
}

fn operate(tree: &mut Tree, opcode: u32, nodeid: u64, body: &[u8]) -> Answer {
    if opcode == INIT {
        return Answer::Bytes(init_out(body));
    }
    if opcode == STATFS {
        return Answer::Bytes(statfs_out());
    }
    if opcode == GETXATTR || opcode == DESTROY {
        return if opcode == GETXATTR {
            Answer::Code(Errno::NOSYS)
        } else {
            Answer::Bytes(Vec::new())
        };
    }
    if nodeid as usize >= tree.nodes.len() || nodeid == 0 {
        return Answer::Code(Errno::NOENT);
    }
    match opcode {
        LOOKUP => lookup(tree, nodeid, body),
        GETATTR => Answer::Bytes(attr_out(tree, nodeid)),
        SETATTR => setattr(tree, nodeid, body),
        OPEN | OPENDIR => open_node(tree, nodeid, body, opcode == OPEN),
        READ => read_file(tree, nodeid, body),
        WRITE => write_file(tree, nodeid, body),
        READDIR => readdir(tree, nodeid, body),
        MKDIR => make(tree, nodeid, body, true),
        CREATE => make(tree, nodeid, body, false),
        UNLINK | RMDIR => remove(tree, nodeid, body, opcode == RMDIR),
        RENAME | RENAME2 => rename(tree, nodeid, body, opcode == RENAME2),
        FLUSH | RELEASE | RELEASEDIR | FSYNC | FSYNCDIR | ACCESS => Answer::Bytes(Vec::new()),
        _ => Answer::Code(Errno::NOSYS),
    }
}

fn lookup(tree: &Tree, parent: u64, body: &[u8]) -> Answer {
    let Some(name) = cstr(body, 0).0 else {
        return Answer::Code(Errno::INVAL);
    };
    let ino = if name == b"." {
        parent
    } else if name == b".." {
        tree.nodes[parent as usize].parent
    } else {
        match tree.find(parent, name) {
            Some(ino) => ino,
            None => return Answer::Code(Errno::NOENT),
        }
    };
    Answer::Bytes(entry(tree, ino))
}

fn setattr(tree: &mut Tree, nodeid: u64, body: &[u8]) -> Answer {
    if body.len() < 88 {
        return Answer::Code(Errno::INVAL);
    }
    let valid = u32_at(body, 0);
    let node = &mut tree.nodes[nodeid as usize];
    if valid & FATTR_SIZE != 0
        && let Kind::File { data } = &mut node.kind
    {
        let size = u64_at(body, 16) as usize;
        if size < data.len() {
            data.truncate(size);
        } else {
            data.resize(size, 0);
        }
    }
    if valid & FATTR_MODE != 0 {
        node.mode = u32_at(body, 68) & 0o777;
    }
    let stamp = now();
    node.mtime = stamp;
    node.ctime = stamp;
    Answer::Bytes(attr_out(tree, nodeid))
}

fn open_node(tree: &mut Tree, nodeid: u64, body: &[u8], file: bool) -> Answer {
    if body.len() < 4 {
        return Answer::Code(Errno::INVAL);
    }
    let flags = u32_at(body, 0);
    if file
        && flags & O_TRUNC != 0
        && flags & 3 != 0
        && let Kind::File { data } = &mut tree.nodes[nodeid as usize].kind
    {
        data.clear();
    }
    let mut out = Vec::new();
    put_u64(&mut out, nodeid);
    put_u32(&mut out, DIRECT_IO);
    put_i32(&mut out, 0);
    Answer::Bytes(out)
}

fn read_file(tree: &Tree, nodeid: u64, body: &[u8]) -> Answer {
    if body.len() < 20 {
        return Answer::Code(Errno::INVAL);
    }
    let offset = u64_at(body, 8) as usize;
    let size = u32_at(body, 16) as usize;
    let Kind::File { data } = &tree.nodes[nodeid as usize].kind else {
        return Answer::Code(Errno::ISDIR);
    };
    let chunk = if offset >= data.len() {
        &[][..]
    } else {
        let end = (offset + size).min(data.len());
        &data[offset..end]
    };
    Answer::Bytes(chunk.to_vec())
}

fn write_file(tree: &mut Tree, nodeid: u64, body: &[u8]) -> Answer {
    if body.len() < 40 {
        return Answer::Code(Errno::INVAL);
    }
    let mut offset = u64_at(body, 8) as usize;
    let size = u32_at(body, 16) as usize;
    let flags = if body.len() >= 36 {
        u32_at(body, 32)
    } else {
        0
    };
    let data = if body.len() >= 40 + size {
        &body[40..40 + size]
    } else {
        return Answer::Code(Errno::INVAL);
    };
    let node = &mut tree.nodes[nodeid as usize];
    let Kind::File { data: file } = &mut node.kind else {
        return Answer::Code(Errno::ISDIR);
    };
    if flags & O_APPEND != 0 {
        offset = file.len();
    }
    if offset > file.len() {
        file.resize(offset, 0);
    }
    let end = offset + data.len();
    if end > file.len() {
        file.resize(end, 0);
    }
    file[offset..end].copy_from_slice(data);
    node.mtime = now();
    Answer::Bytes(u32_pair(data.len() as u32, 0))
}

fn readdir(tree: &Tree, nodeid: u64, body: &[u8]) -> Answer {
    if body.len() < 20 {
        return Answer::Code(Errno::INVAL);
    }
    let offset = u64_at(body, 8);
    let size = u32_at(body, 16) as usize;
    let mut items = vec![
        (b".".to_vec(), nodeid),
        (b"..".to_vec(), tree.nodes[nodeid as usize].parent),
    ];
    if let Some(kids) = tree.kids.get(nodeid as usize) {
        items.extend(kids.iter().cloned());
    }
    let mut out = Vec::new();
    for (index, (name, ino)) in items.into_iter().enumerate() {
        let cookie = (index as u64) + 1;
        if cookie <= offset {
            continue;
        }
        let kind = if matches!(tree.nodes[ino as usize].kind, Kind::Dir) {
            DT_DIR
        } else {
            DT_REG
        };
        let mut raw = Vec::new();
        put_u64(&mut raw, ino);
        put_u64(&mut raw, cookie);
        put_u32(&mut raw, name.len() as u32);
        put_u32(&mut raw, kind);
        raw.extend_from_slice(&name);
        while raw.len() % 8 != 0 {
            raw.push(0);
        }
        if out.len() + raw.len() > size {
            break;
        }
        out.extend_from_slice(&raw);
    }
    Answer::Bytes(out)
}

fn make(tree: &mut Tree, parent: u64, body: &[u8], directory: bool) -> Answer {
    let (mode, umask, name_at) = if directory {
        if body.len() < 8 {
            return Answer::Code(Errno::INVAL);
        }
        (u32_at(body, 0), u32_at(body, 4), 8)
    } else {
        if body.len() < 16 {
            return Answer::Code(Errno::INVAL);
        }
        (u32_at(body, 4), u32_at(body, 8), 16)
    };
    let Some(name) = cstr(body, name_at).0 else {
        return Answer::Code(Errno::INVAL);
    };
    if name.is_empty() || name == b"." || name == b".." || name.contains(&b'/') {
        return Answer::Code(Errno::INVAL);
    }
    if tree.find(parent, name).is_some() {
        return Answer::Code(Errno::EXIST);
    }
    let default = if directory { 0o755 } else { 0o644 };
    let mut bits = (mode & !umask) & 0o777;
    if bits == 0 {
        bits = default;
    }
    let kind = if directory {
        Kind::Dir
    } else {
        Kind::File { data: Vec::new() }
    };
    let ino = tree.add(parent, name.to_vec(), kind, bits);
    let mut out = entry(tree, ino);
    if !directory {
        put_u64(&mut out, ino);
        put_u32(&mut out, DIRECT_IO);
        put_i32(&mut out, 0);
    }
    Answer::Bytes(out)
}

fn remove(tree: &mut Tree, parent: u64, body: &[u8], directory: bool) -> Answer {
    let Some(name) = cstr(body, 0).0 else {
        return Answer::Code(Errno::INVAL);
    };
    let Some(ino) = tree.find(parent, name) else {
        return Answer::Code(Errno::NOENT);
    };
    let is_dir = matches!(tree.nodes[ino as usize].kind, Kind::Dir);
    if directory && !is_dir {
        return Answer::Code(Errno::NOTDIR);
    }
    if !directory && is_dir {
        return Answer::Code(Errno::ISDIR);
    }
    if directory && !tree.kids[ino as usize].is_empty() {
        return Answer::Code(Errno::NOTEMPTY);
    }
    tree.kids[parent as usize].retain(|(_, child)| *child != ino);
    tree.nodes[ino as usize].names = tree.nodes[ino as usize].names.saturating_sub(1);
    Answer::Bytes(Vec::new())
}

fn rename(tree: &mut Tree, parent: u64, body: &[u8], rename2: bool) -> Answer {
    let (newdir, flags, at) = if rename2 {
        if body.len() < 16 {
            return Answer::Code(Errno::INVAL);
        }
        (u64_at(body, 0), u32_at(body, 8), 16)
    } else {
        if body.len() < 8 {
            return Answer::Code(Errno::INVAL);
        }
        (u64_at(body, 0), 0, 8)
    };
    let (Some(old), next) = cstr(body, at) else {
        return Answer::Code(Errno::INVAL);
    };
    let Some(new) = cstr(body, next).0 else {
        return Answer::Code(Errno::INVAL);
    };
    let Some(src) = tree.find(parent, old) else {
        return Answer::Code(Errno::NOENT);
    };
    if newdir as usize >= tree.nodes.len() {
        return Answer::Code(Errno::NOENT);
    }
    if let Some(dst) = tree.find(newdir, new) {
        if flags & 1 != 0 {
            return Answer::Code(Errno::EXIST);
        }
        if matches!(tree.nodes[dst as usize].kind, Kind::Dir) {
            return Answer::Code(Errno::ISDIR);
        }
        tree.kids[newdir as usize].retain(|(_, child)| *child != dst);
        tree.nodes[dst as usize].names = tree.nodes[dst as usize].names.saturating_sub(1);
    }
    tree.kids[parent as usize].retain(|(_, child)| *child != src);
    tree.kids[newdir as usize].push((new.to_vec(), src));
    tree.nodes[src as usize].parent = newdir;
    Answer::Bytes(Vec::new())
}

fn init_out(body: &[u8]) -> Vec<u8> {
    let minor = if body.len() >= 8 {
        u32_at(body, 4).min(45)
    } else {
        45
    };
    let mut out = vec![0u8; 64];
    put_at(&mut out, 0, 7u32);
    put_at(&mut out, 4, minor);
    put_at(&mut out, 8, 131_072u32);
    put_at(&mut out, 12, (1u32 << 3) | (1 << 5) | (1 << 6));
    out[16..18].copy_from_slice(&16u16.to_le_bytes());
    out[18..20].copy_from_slice(&12u16.to_le_bytes());
    put_at(&mut out, 20, 131_072u32);
    put_at(&mut out, 24, 1u32);
    out[28..30].copy_from_slice(&32u16.to_le_bytes());
    out
}

fn statfs_out() -> Vec<u8> {
    let mut out = vec![0u8; 80];
    for index in 0..5 {
        put_at(&mut out, index * 8, 1u64 << 20);
    }
    put_at(&mut out, 40, 4096u32);
    put_at(&mut out, 44, 255u32);
    put_at(&mut out, 48, 4096u32);
    out
}

fn attr_out(tree: &Tree, ino: u64) -> Vec<u8> {
    let mut out = Vec::new();
    put_u64(&mut out, 0);
    put_u32(&mut out, 0);
    put_u32(&mut out, 0);
    out.extend_from_slice(&attr(tree, ino));
    out
}

fn entry(tree: &Tree, ino: u64) -> Vec<u8> {
    let mut out = Vec::new();
    put_u64(&mut out, ino);
    put_u64(&mut out, 0);
    put_u64(&mut out, 0);
    put_u64(&mut out, 0);
    put_u32(&mut out, 0);
    put_u32(&mut out, 0);
    out.extend_from_slice(&attr(tree, ino));
    out
}

fn attr(tree: &Tree, ino: u64) -> Vec<u8> {
    let node = &tree.nodes[ino as usize];
    let (size, nlink, mode) = match &node.kind {
        Kind::Dir => {
            let subs = tree.kids[ino as usize]
                .iter()
                .filter(|(_, child)| matches!(tree.nodes[*child as usize].kind, Kind::Dir))
                .count() as u32;
            (0u64, 2 + subs, S_IFDIR | node.mode)
        }
        Kind::File { data } => (data.len() as u64, node.names.max(1), S_IFREG | node.mode),
    };
    let mut out = Vec::with_capacity(88);
    put_u64(&mut out, ino);
    put_u64(&mut out, size);
    put_u64(&mut out, size.div_ceil(512));
    put_u64(&mut out, node.atime.0);
    put_u64(&mut out, node.mtime.0);
    put_u64(&mut out, node.ctime.0);
    put_u32(&mut out, node.atime.1);
    put_u32(&mut out, node.mtime.1);
    put_u32(&mut out, node.ctime.1);
    put_u32(&mut out, mode);
    put_u32(&mut out, nlink);
    put_u32(&mut out, node.uid);
    put_u32(&mut out, node.gid);
    put_u32(&mut out, 0);
    put_u32(&mut out, 4096);
    put_u32(&mut out, 0);
    out
}

fn ok(unique: u64, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + body.len());
    put_u32(&mut out, (16 + body.len()) as u32);
    put_i32(&mut out, 0);
    put_u64(&mut out, unique);
    out.extend_from_slice(body);
    out
}

fn fail(unique: u64, err: Errno) -> Vec<u8> {
    let mut out = Vec::with_capacity(16);
    put_u32(&mut out, 16);
    put_i32(&mut out, -err.raw_os_error());
    put_u64(&mut out, unique);
    out
}

fn u32_pair(left: u32, right: u32) -> Vec<u8> {
    let mut out = Vec::new();
    put_u32(&mut out, left);
    put_u32(&mut out, right);
    out
}

fn cstr(buf: &[u8], at: usize) -> (Option<&[u8]>, usize) {
    let Some(end) = buf[at..].iter().position(|byte| *byte == 0) else {
        return (None, at);
    };
    (Some(&buf[at..at + end]), at + end + 1)
}

fn now() -> (u64, u32) {
    let Ok(elapsed) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return (0, 0);
    };
    (elapsed.as_secs(), elapsed.subsec_nanos())
}

fn u16_at(buf: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(buf[at..at + 2].try_into().unwrap_or([0, 0]))
}

fn u32_at(buf: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(buf[at..at + 4].try_into().unwrap_or([0, 0, 0, 0]))
}

fn u64_at(buf: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(buf[at..at + 8].try_into().unwrap_or([0; 8]))
}

fn put_u32(buf: &mut Vec<u8>, value: u32) {
    buf.extend_from_slice(&value.to_le_bytes());
}

fn put_u64(buf: &mut Vec<u8>, value: u64) {
    buf.extend_from_slice(&value.to_le_bytes());
}

fn put_i32(buf: &mut Vec<u8>, value: i32) {
    buf.extend_from_slice(&value.to_le_bytes());
}

fn put_at(buf: &mut [u8], at: usize, value: impl Le) {
    value.write(buf, at);
}

trait Le {
    fn write(self, buf: &mut [u8], at: usize);
}

impl Le for u32 {
    fn write(self, buf: &mut [u8], at: usize) {
        buf[at..at + 4].copy_from_slice(&self.to_le_bytes());
    }
}

impl Le for u64 {
    fn write(self, buf: &mut [u8], at: usize) {
        buf[at..at + 8].copy_from_slice(&self.to_le_bytes());
    }
}
