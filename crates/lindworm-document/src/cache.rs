use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use std::{fs, io};

use crate::file::{Content, naming, read_text};

/// A file that was written this shortly ago could be written again without its time
/// showing it. Some file systems only count two seconds.
const SETTLED_AFTER: Duration = Duration::from_secs(3);

/// When a file was written, and how long it is.
type Stamp = (SystemTime, u64);

/// What was read, so that only files that changed are read again. A large project has many.
#[derive(Default)]
pub(crate) struct Cache(HashMap<PathBuf, (Stamp, Arc<Content>)>);

impl Cache {
    pub fn read(&mut self, path: &Path) -> io::Result<Arc<Content>> {
        let data = fs::metadata(path).map_err(|error| naming(path, &error))?;
        let stamp = data.modified().ok().map(|time| (time, data.len()));
        if let Some((known, content)) = self.0.get(path)
            && stamp == Some(*known)
        {
            return Ok(content.clone());
        }
        let is_settled = |(time, _): &Stamp| time.elapsed().is_ok_and(|age| age > SETTLED_AFTER);
        let stamp = stamp.filter(is_settled);
        let content = Arc::new(read_text(path)?);
        match stamp {
            Some(stamp) => _ = self.0.insert(path.to_owned(), (stamp, content.clone())),
            None => _ = self.0.remove(path),
        }
        Ok(content)
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;

    use super::*;

    #[test]
    fn only_what_may_have_changed_is_read_again() {
        let path = std::env::temp_dir().join(format!("lindworm-cache-{}", std::process::id()));
        let long_ago = SystemTime::now() - Duration::from_secs(60);
        let write = |text: &str, time: Option<SystemTime>| {
            fs::write(&path, text).unwrap();
            if let Some(time) = time {
                File::options().write(true).open(&path).unwrap().set_modified(time).unwrap();
            }
        };
        let mut cache = Cache::default();
        let mut read = || (*cache.read(&path).unwrap()).clone().unwrap();
        // One that was just written is read again, whatever its time says.
        write("one", None);
        let time = fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(read(), "one");
        write("two", Some(time));
        assert_eq!(read(), "two");
        write("old", Some(long_ago));
        assert_eq!(read(), "old");
        // Nothing tells this apart from the one before, which is why it is not read.
        write("new", Some(long_ago));
        assert_eq!(read(), "old");
        write("longer", Some(long_ago));
        assert_eq!(read(), "longer");
        fs::remove_file(&path).unwrap();
    }
}
