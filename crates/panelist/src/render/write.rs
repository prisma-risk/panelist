//
//  ░█▀█░█▀█░█▀█░█▀▀░█░░░▀█▀░█▀▀░▀█▀
//  ░█▀▀░█▀█░█░█░█▀▀░█░░░░█░░▀▀█░░█░
//  ░▀░░░▀░▀░▀░▀░▀▀▀░▀▀▀░▀▀▀░▀▀▀░░▀░
//
//  Panelist — Strongly Typed Grafana Dashboards
//  https://github.com/prisma-risk/panelist
//
//  Copyright (c) 2026 PrismaRisk Inc.
//
//  Licensed under the Apache License, Version 2.0 (the "License");
//  you may not use this file except in compliance with the License.
//  You may obtain a copy of the License at
//
//      https://www.apache.org/licenses/LICENSE-2.0
//
//  Unless required by applicable law or agreed to in writing, software
//  distributed under the License is distributed on an "AS IS" BASIS,
//  WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
//  See the License for the specific language governing permissions and
//  limitations under the License.
//

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use super::{
    DashboardSet, RenderError, WriteReport, invalid_destination, io_error, read_existing, scan_dir,
};

pub(super) struct Prepared<'a> {
    dir: &'a Path,
    files: BTreeMap<String, String>,
    unchanged: Vec<PathBuf>,
    aliases: BTreeMap<PathBuf, PathBuf>,
    pub(super) changes: BTreeMap<PathBuf, Option<Vec<u8>>>,
    pub(super) obsolete: Vec<PathBuf>,
}

pub(super) fn prepare<'a>(set: &DashboardSet, dir: &'a Path) -> Result<Prepared<'a>, RenderError> {
    let files = set.render()?;
    let listing = scan_dir(dir, &files)?;
    let obsolete = listing.obsolete;
    let mut changes = BTreeMap::new();
    let mut aliases = BTreeMap::new();
    let mut unchanged = Vec::new();
    for (name, contents) in &files {
        let path = dir.join(name);
        let existing = if listing.present.contains(name.as_str()) {
            read_existing(&path)?
        } else {
            // On case-insensitive volumes a differently spelled path can still
            // resolve to an existing entry. Check only missing exact names.
            match fs::symlink_metadata(&path) {
                Ok(meta) if !meta.is_file() => return Err(invalid_destination(&path)),
                Ok(_) => {
                    let old = obsolete
                        .iter()
                        .find(|p| {
                            p.file_name()
                                .and_then(|n| n.to_str())
                                .is_some_and(|n| n.eq_ignore_ascii_case(name))
                        })
                        .ok_or_else(|| {
                            io_error(
                                &path,
                                io::Error::new(
                                    io::ErrorKind::AlreadyExists,
                                    "destination aliases another file",
                                ),
                            )
                        })?;
                    aliases.insert(old.clone(), path.clone());
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(io_error(&path, e)),
            }
            None
        };
        if existing.as_deref() == Some(contents.as_bytes()) {
            unchanged.push(path);
        } else {
            changes.insert(path, existing);
        }
    }
    Ok(Prepared {
        dir,
        files,
        unchanged,
        aliases,
        changes,
        obsolete,
    })
}

impl Prepared<'_> {
    pub(super) fn contents(&self, path: &Path) -> &str {
        // Only called with paths constructed from the keys in files.
        &self.files[&path.file_name().unwrap_or_default().to_string_lossy()[..]]
    }

    pub(super) fn apply(self, prune: bool) -> Result<WriteReport, RenderError> {
        let dir = self.dir;
        fs::create_dir_all(dir).map_err(|e| io_error(dir, e))?;
        let mut staged = Vec::with_capacity(self.changes.len());
        for path in self.changes.keys() {
            staged.push((path, Staged::new(dir, self.contents(path))?));
        }
        let mut report = WriteReport {
            unchanged: self.unchanged,
            ..Default::default()
        };
        for (path, file) in staged {
            file.commit(path)?;
            report.written.push(path.clone());
        }
        // APFS may preserve the old spelling when a temporary file replaces
        // an existing entry. An explicit case-only rename updates that entry.
        // Never unlink the alias, even if a filesystem retains its spelling.
        for (old, new) in &self.aliases {
            fs::rename(old, new).map_err(|e| io_error(new, e))?;
        }
        if prune {
            for orphan in self.obsolete {
                if !self.aliases.contains_key(&orphan) {
                    fs::remove_file(&orphan).map_err(|e| io_error(&orphan, e))?;
                }
                report.removed.push(orphan);
            }
        }
        Ok(report)
    }
}

struct Staged(Option<PathBuf>);

impl Staged {
    fn new(dir: &Path, contents: &str) -> Result<Self, RenderError> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = dir.join(format!(".panelist-{}-{n}.tmp", std::process::id()));
            let mut file = match File::create_new(&path) {
                Ok(f) => f,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(io_error(&path, e)),
            };
            let staged = Self(Some(path.clone()));
            let result = file
                .write_all(contents.as_bytes())
                .and_then(|()| file.flush());
            drop(file);
            result.map_err(|e| io_error(&path, e))?;
            return Ok(staged);
        }
    }

    fn commit(mut self, dest: &Path) -> Result<(), RenderError> {
        if let Some(path) = self.0.as_ref() {
            fs::rename(path, dest).map_err(|e| io_error(dest, e))?;
            self.0 = None;
        }
        Ok(())
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_commit_cleans_staged_files() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let file = Staged::new(dir.path(), "new")?;
        assert!(file.commit(dir.path()).is_err());
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
        Ok(())
    }
}
