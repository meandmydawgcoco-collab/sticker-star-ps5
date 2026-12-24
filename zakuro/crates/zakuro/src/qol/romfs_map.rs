//! names the files a game reads from its RomFS: many games open their RomFS once and read it as one archive,
//! so all Zakuro sees is offsets, this maps them back to paths, a battle's map, a world's level, a sound bank

use zakuro_fs::Title;

pub struct RomfsMap {
    /// each file's data, where it starts in the RomFS archive, its size, and its path, sorted by start
    files: Vec<(u64, u64, String)>,
    /// the same w/ a mod laid over the game, its layered image's own layout
    layered: Vec<(u64, u64, String)>,
}

/// a RomFS's files, by where their data starts
fn list(fs: &zakuro_fs::romfs::RomFs) -> Vec<(u64, u64, String)> {
    let mut files = Vec::new();
    if let Ok(root) = fs.root() {
        let start = fs.header.file_data_offset as u64;
        let mut stack = vec![(root, String::new())];
        while let Some((dir, path)) = stack.pop() {
            for (_, file) in fs.files(&dir) {
                files.push((start + file.data_offset, file.data_size, format!("{path}/{}", file.name)));
            }
            for (_, sub) in fs.subdirs(&dir) {
                let name = format!("{path}/{}", sub.name);
                stack.push((sub, name));
            }
        }
    }
    files.sort_by_key(|file| file.0);
    files
}

fn find(files: &[(u64, u64, String)], offset: u64) -> Option<&str> {
    let at = files.partition_point(|file| file.0 <= offset).checked_sub(1)?;
    let (start, size, path) = &files[at];
    (offset < start + (*size).max(1)).then_some(path.as_str())
}

impl RomfsMap {
    pub fn new(title: &Title) -> RomfsMap {
        let files = title.romfs.as_ref().map(list).unwrap_or_default();
        let layered = title.layered.as_ref().and_then(|layered| zakuro_fs::romfs::RomFs::parse_level3(layered.meta(), 0).ok()).map(|fs| list(&fs)).unwrap_or_default();
        RomfsMap { files, layered }
    }

    pub fn empty() -> RomfsMap {
        RomfsMap { files: Vec::new(), layered: Vec::new() }
    }

    pub fn len(&self) -> usize {
        self.layered.len().max(self.files.len())
    }

    /// the file an offset into the RomFS archive falls in, the game's own or a mod's layered one
    pub fn name_of(&self, offset: u64, layered: bool) -> Option<&str> {
        find(if layered { &self.layered } else { &self.files }, offset)
    }

    /// the files read since last time, each once, in the order first read
    pub fn take(&self, reads: &mut std::collections::VecDeque<(u64, bool)>) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for (offset, layered) in reads.drain(..) {
            if let Some(name) = self.name_of(offset, layered) {
                if !names.iter().any(|seen| seen == name) {
                    names.push(name.to_owned());
                }
            }
        }
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_find_their_file() {
        let map = RomfsMap { files: vec![(0, 10, "/a".into()), (16, 4, "/b".into()), (32, 0, "/empty".into())], layered: vec![(0, 40, "/modded".into())] };
        assert_eq!(map.name_of(20, true), Some("/modded"), "a read thru the mod's image");
        assert_eq!(map.name_of(0, false), Some("/a"));
        assert_eq!(map.name_of(9, false), Some("/a"));
        assert_eq!(map.name_of(12, false), None, "between files");
        assert_eq!(map.name_of(17, false), Some("/b"));
        assert_eq!(map.name_of(32, false), Some("/empty"));
        assert_eq!(map.name_of(40, false), None);
    }
}
